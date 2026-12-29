package com.pcaudiomixer.net

import com.pcaudiomixer.data.ClientMessage
import com.pcaudiomixer.data.Command
import com.pcaudiomixer.data.Mixer
import com.pcaudiomixer.data.Player
import com.pcaudiomixer.data.ServerMessage
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlin.time.toJavaDuration
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener

enum class Status {
    /** Not trying: no PC is paired, or the app is in the background. */
    Idle,
    Connecting,
    Online,

    /** The PC no longer knows this tablet. Only pairing again helps. */
    Unpaired,

    /** The PC and the tablet speak different protocol versions. */
    Incompatible,
}

sealed interface Outcome {
    data object Done : Outcome
    data class Failed(val message: String) : Outcome

    /** The connection was lost before an answer came. */
    data object NoAnswer : Outcome
}

/**
 * Keeps one connection to the PC alive and holds the state it reports.
 * [scope] must run one thing at a time.
 */
class MixerClient(private val scope: CoroutineScope, http: OkHttpClient, private val clientName: String) {
    private val http = http.newBuilder()
        .connectTimeout(3.seconds.toJavaDuration())
        // Notices a PC that vanished without saying goodbye.
        .pingInterval(5.seconds.toJavaDuration())
        .build()

    private val _status = MutableStateFlow(Status.Idle)
    val status: StateFlow<Status> = _status.asStateFlow()

    /** Keeps its last value while offline, so the screen stays readable. */
    private val _mixer = MutableStateFlow<Mixer?>(null)
    val mixer: StateFlow<Mixer?> = _mixer.asStateFlow()

    /** Empty if nothing plays, or the PC runs an older version. */
    private val _players = MutableStateFlow(emptyList<Player>())
    val players: StateFlow<List<Player>> = _players.asStateFlow()

    val peaks = PeakBoard()

    private var job: Job? = null
    private var target: PairedPc? = null
    private var shownServer: String? = null
    private val retrySignal = Channel<Unit>(Channel.CONFLATED)

    @Volatile private var socket: WebSocket? = null

    @Volatile private var metersEnabled = true
    private val lastRequest = AtomicLong()
    private val waiting = ConcurrentHashMap<Long, CompletableDeferred<Outcome>>()

    /** Connects, and reconnects as often as needed, until [disconnect]. */
    fun connect(to: PairedPc) {
        if (to == target && job?.isActive == true) return retryNow()
        target = to
        replaceJob {
            if (to.serverId != shownServer) {
                _mixer.value = null
                _players.value = emptyList()
            }
            shownServer = to.serverId
            _status.value = Status.Connecting
            keepConnected(to)
        }
    }

    fun disconnect() {
        target = null
        replaceJob { _status.value = Status.Idle }
    }

    /** The old connection finishes completely before the new one starts. */
    private fun replaceJob(block: suspend () -> Unit) {
        val previous = job
        job = scope.launch {
            withContext(NonCancellable) { previous?.cancelAndJoin() }
            ensureActive()
            block()
        }
    }

    /** Skips the rest of the current wait. Does nothing while online. */
    fun retryNow() {
        if (_status.value != Status.Online) retrySignal.trySend(Unit)
    }

    fun setMeters(enabled: Boolean) {
        metersEnabled = enabled
        socket?.send(ClientMessage.setMeters(enabled))
        if (!enabled) peaks.clear()
    }

    /** Sends without waiting for the answer. For fader moves in progress. */
    fun send(command: Command) {
        socket?.send(command.toJson(lastRequest.incrementAndGet()))
    }

    suspend fun request(command: Command): Outcome {
        val req = lastRequest.incrementAndGet()
        val answer = CompletableDeferred<Outcome>()
        waiting[req] = answer
        try {
            if (socket?.send(command.toJson(req)) != true) return Outcome.NoAnswer
            return withTimeoutOrNull(REQUEST_TIMEOUT) { answer.await() } ?: Outcome.NoAnswer
        } finally {
            waiting -= req
        }
    }

    private suspend fun keepConnected(pc: PairedPc) {
        var wait = FIRST_WAIT
        while (true) {
            // A signal from before this attempt has done its job.
            retrySignal.tryReceive()
            val end = runConnection(pc)
            when (end) {
                End.LostAfterSuccess -> wait = FIRST_WAIT
                End.NeverConnected -> {}
                End.Unauthorized -> {
                    _status.value = Status.Unpaired
                    return
                }
                End.WrongProtocol -> {
                    _status.value = Status.Incompatible
                    return
                }
            }
            _status.value = Status.Connecting
            val signalled = withTimeoutOrNull(wait) { retrySignal.receive() } != null
            wait = if (signalled) FIRST_WAIT else (wait * 2).coerceAtMost(LONGEST_WAIT)
        }
    }

    private enum class End { LostAfterSuccess, NeverConnected, Unauthorized, WrongProtocol }

    private sealed interface Inbound {
        data object Opened : Inbound
        class Text(val text: String) : Inbound
        class Closed(val httpStatus: Int?) : Inbound
    }

    private suspend fun runConnection(pc: PairedPc): End {
        val inbox = Channel<Inbound>(Channel.UNLIMITED)
        val request = Request.Builder().url("${pc.url}/ws").header("Authorization", "Bearer ${pc.token}").build()
        val connection = http.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                inbox.trySend(Inbound.Opened)
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                inbox.trySend(Inbound.Text(text))
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                inbox.trySend(Inbound.Closed(null))
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                inbox.trySend(Inbound.Closed(response?.code))
            }
        })
        try {
            for (item in inbox) {
                when (item) {
                    Inbound.Opened -> connection.send(ClientMessage.hello(clientName))
                    is Inbound.Text -> if (!receive(item.text, connection)) return End.WrongProtocol
                    is Inbound.Closed -> return when {
                        socket != null -> End.LostAfterSuccess
                        item.httpStatus == 401 -> End.Unauthorized
                        else -> End.NeverConnected
                    }
                }
            }
            return End.NeverConnected
        } finally {
            socket = null
            connection.cancel()
            peaks.clear()
            waiting.values.forEach { it.complete(Outcome.NoAnswer) }
        }
    }

    /** False if the PC speaks another protocol version. */
    private fun receive(text: String, connection: WebSocket): Boolean {
        val message = try {
            ServerMessage.parse(text)
        } catch (_: IllegalArgumentException) {
            return true
        }
        when (message) {
            is ServerMessage.Snapshot -> {
                _mixer.value = message.mixer
                if (socket == null) {
                    socket = connection
                    // The server starts every connection with meters on.
                    if (!metersEnabled) connection.send(ClientMessage.setMeters(false))
                    _status.value = Status.Online
                }
            }
            is ServerMessage.Changed -> {
                val current = _mixer.value ?: return true
                val next = current.apply(message)
                if (next == null) connection.send(ClientMessage.RESYNC) else _mixer.value = next
            }
            is ServerMessage.Media -> _players.value = message.players
            is ServerMessage.PeakLevels -> if (metersEnabled) peaks.update(message.peaks)
            is ServerMessage.Ack -> waiting[message.req]?.complete(Outcome.Done)
            is ServerMessage.Error -> {
                if (message.code == "UNSUPPORTED_PROTOCOL") return false
                message.req?.let { waiting[it]?.complete(Outcome.Failed(message.message)) }
            }
        }
        return true
    }

    private companion object {
        val FIRST_WAIT: Duration = 500.milliseconds
        val LONGEST_WAIT: Duration = 5.seconds
        val REQUEST_TIMEOUT: Duration = 5.seconds
    }
}
