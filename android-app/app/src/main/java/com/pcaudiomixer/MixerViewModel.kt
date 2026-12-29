package com.pcaudiomixer

import android.app.Application
import android.net.ConnectivityManager
import android.net.Network
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.pcaudiomixer.data.App
import com.pcaudiomixer.data.Command
import com.pcaudiomixer.data.Device
import com.pcaudiomixer.data.MediaAction
import com.pcaudiomixer.data.Mixer
import com.pcaudiomixer.data.Player
import com.pcaudiomixer.data.Settings
import com.pcaudiomixer.data.Target
import com.pcaudiomixer.data.shown
import com.pcaudiomixer.net.FaderSender
import com.pcaudiomixer.net.Outcome
import com.pcaudiomixer.net.PairLink
import com.pcaudiomixer.net.PairResult
import com.pcaudiomixer.net.PairedPc
import com.pcaudiomixer.net.Status
import com.pcaudiomixer.net.discoverPcs
import com.pcaudiomixer.net.pair
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

/** What was saved on the tablet. Null in the flow means not read yet. */
data class Saved(val settings: Settings, val pc: PairedPc?)

class MixerViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as MixerApplication
    private val store = app.store
    private val client = app.client

    val saved: StateFlow<Saved?> =
        combine(store.settings, store.pairedPc, ::Saved)
            .stateIn(viewModelScope, SharingStarted.Eagerly, null)
    val status: StateFlow<Status> = client.status
    val peaks = client.peaks

    // Collected here, not in the screen, so a released fader never shows an
    // older value for a moment.
    var mixer by mutableStateOf<Mixer?>(null)
        private set

    var players by mutableStateOf(emptyList<Player>())
        private set
    private var pickedPlayer by mutableStateOf<String?>(null)

    /** The one the media bar controls. */
    val player: Player? get() = players.shown(pickedPlayer)

    /** Faders being moved, or waiting for the PC to confirm their position. */
    private val held = mutableStateMapOf<Target, Float>()
    private val moves = mutableMapOf<Target, Int>()
    private val sender = FaderSender(viewModelScope) { target, volume ->
        client.send(Command.SetLevel(target, volume = volume))
    }

    private val _messages = Channel<String>(Channel.CONFLATED)
    val messages = _messages.receiveAsFlow()

    /** Set after scanning the QR code, or to pair with another PC. */
    var pairRequest by mutableStateOf<PairRequest?>(null)
        private set

    data class PairRequest(val link: PairLink?)

    init {
        viewModelScope.launch { client.mixer.collect { mixer = it } }
        viewModelScope.launch { client.players.collect { players = it } }
    }

    /** Runs while the app is on screen. */
    suspend fun stayConnected(): Unit = coroutineScope {
        val networks = app.getSystemService(ConnectivityManager::class.java)
        val onNetwork = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) = client.retryNow()
        }
        networks.registerDefaultNetworkCallback(onNetwork)
        launch { followAddress() }
        try {
            store.pairedPc.collect { pc -> if (pc != null) client.connect(pc) else client.disconnect() }
        } finally {
            networks.unregisterNetworkCallback(onNetwork)
            client.disconnect()
        }
    }

    /** Finds the paired PC again after the router gave it a new address. */
    private suspend fun followAddress(): Unit = client.status.collectLatest { status ->
        if (status != Status.Connecting) return@collectLatest
        delay(3.seconds)
        app.discoverPcs().collect { found ->
            val pc = store.pairedPc.first() ?: return@collect
            val now = found.find { it.serverId == pc.serverId } ?: return@collect
            if (now.host != pc.host || now.port != pc.port) store.savePc(pc.copy(host = now.host, port = now.port))
        }
    }

    /** Where to draw the fader. Call while drawing, so moving it stays cheap. */
    fun volume(target: Target, reported: Float): Float = held[target] ?: reported

    fun moveFader(target: Target, volume: Float) {
        moves[target] = moves.getOrDefault(target, 0) + 1
        held[target] = volume
        sender.move(target, volume)
    }

    fun setVolume(target: Target, volume: Float) {
        val move = moves.getOrDefault(target, 0) + 1
        moves[target] = move
        held[target] = volume
        sender.finish(target)
        viewModelScope.launch {
            val outcome = client.request(Command.SetLevel(target, volume = volume))
            // The finger may be back on the fader already.
            if (moves[target] == move) held -= target
            report(outcome)
        }
    }

    fun setMuted(target: Target, muted: Boolean) = request(Command.SetLevel(target, muted = muted))
    fun route(app: App, device: Device?) = request(Command.RouteApp(app.id, device?.id))
    fun setDefault(device: Device) = request(Command.SetDefaultDevice(device))
    fun setSpatial(device: Device, format: String?) = request(Command.SetSpatialSound(device.id, format))
    fun showOnPc(app: App) = request(Command.ShowApp(app.id))
    fun media(player: Player, action: MediaAction) = request(Command.Media(player.id, action))

    fun choosePlayer(player: Player) {
        pickedPlayer = player.id
    }

    fun setMeters(enabled: Boolean) = client.setMeters(enabled)

    private fun request(command: Command) {
        viewModelScope.launch { report(client.request(command)) }
    }

    // A lost connection is already visible on the screen.
    private fun report(outcome: Outcome) {
        if (outcome is Outcome.Failed) _messages.trySend(outcome.message)
    }

    fun save(settings: Settings) {
        viewModelScope.launch { store.save(settings) }
    }

    fun forgetPc() {
        viewModelScope.launch { store.forgetPc() }
    }

    fun openPairing(link: PairLink?) {
        pairRequest = PairRequest(link)
    }

    fun closePairing() {
        pairRequest = null
    }

    fun findPcs() = app.discoverPcs()

    suspend fun pair(host: String, port: Int, code: String): PairResult {
        val result = app.http.pair(host, port, code, app.deviceName)
        if (result is PairResult.Paired) {
            store.savePc(result.pc)
            saved.map { it?.pc }.first { it == result.pc }
            pairRequest = null
        }
        return result
    }
}
