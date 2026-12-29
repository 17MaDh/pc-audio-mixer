package com.pcaudiomixer

import android.content.Intent
import android.os.Bundle
import android.view.MotionEvent
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.pcaudiomixer.data.Settings
import com.pcaudiomixer.display.IdleDimmer
import com.pcaudiomixer.display.pixelShift
import com.pcaudiomixer.net.PairLink
import com.pcaudiomixer.net.PairedPc
import com.pcaudiomixer.net.Status
import com.pcaudiomixer.ui.connect.PairScreen
import com.pcaudiomixer.ui.mixer.LocalDevicesOnTop
import com.pcaudiomixer.ui.mixer.MixerScreen
import com.pcaudiomixer.ui.settings.SettingsScreen
import com.pcaudiomixer.ui.theme.MixerTheme
import com.pcaudiomixer.ui.theme.look
import kotlin.time.Duration.Companion.minutes
import kotlinx.coroutines.launch

/** Drawn over everything while dimmed, on top of the lowest backlight. */
private const val DIM_SHADE = 0.7f
private const val DIM_BRIGHTNESS = 0.01f

class MainActivity : ComponentActivity() {
    private val model: MixerViewModel by viewModels()
    private val dimmer = IdleDimmer()

    /** True while the touch that woke the screen is still down. */
    private var waking = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) openLink(intent)
        lifecycleScope.launch { repeatOnLifecycle(Lifecycle.State.STARTED) { model.stayConnected() } }
        setContent {
            val saved by model.saved.collectAsStateWithLifecycle()
            saved?.let { MixerTheme(it.settings.theme) { Main(it.settings, it.pc) } }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openLink(intent)
    }

    private fun openLink(intent: Intent) {
        intent.dataString?.let(PairLink::parse)?.let(model::openPairing)
    }

    // The first touch on a dimmed screen only wakes it.
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val woke = dimmer.touched()
        if (event.actionMasked == MotionEvent.ACTION_DOWN) waking = woke
        return waking || super.dispatchTouchEvent(event)
    }

    @Composable
    private fun Main(settings: Settings, pc: PairedPc?) {
        val status by model.status.collectAsStateWithLifecycle()
        val request = model.pairRequest
        var showSettings by rememberSaveable { mutableStateOf(false) }
        val pairing = pc == null || request != null || status == Status.Unpaired
        // Follows the theme, whatever the tablet itself is set to.
        LaunchedEffect(settings.theme) { setBarStyle(settings.theme.look.isLight) }

        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            if (pairing) {
                val cancel = if (pc != null && status != Status.Unpaired) model::closePairing else null
                BackHandler(cancel != null) { cancel?.invoke() }
                PairScreen(model, request?.link, status == Status.Unpaired, cancel)
            } else {
                BackHandler(showSettings) { showSettings = false }
                Dimmable(settings) {
                    if (showSettings) {
                        SettingsScreen(
                            settings, pc.name, "${pc.host}:${pc.port}", model::save,
                            onPairOther = { model.openPairing(null) },
                            onForget = {
                                showSettings = false
                                model.forgetPc()
                            },
                            onClose = { showSettings = false },
                        )
                    } else {
                        CompositionLocalProvider(LocalDevicesOnTop provides settings.devicesOnTop) {
                            MixerScreen(model, pc, status, dimmer.dimmed, onSettings = { showSettings = true })
                        }
                    }
                }
            }
        }
    }

    /** The mixer's full-screen surroundings: dimming, pixel shift, messages. */
    @Composable
    private fun Dimmable(settings: Settings, content: @Composable () -> Unit) {
        val dimmed = dimmer.dimmed
        val snackbars = remember { SnackbarHostState() }
        LaunchedEffect(Unit) { model.messages.collect { snackbars.showSnackbar(it) } }
        LaunchedEffect(settings.dimAfterMinutes) {
            if (settings.dimAfterMinutes > 0) dimmer.watch(settings.dimAfterMinutes.minutes.inWholeMilliseconds)
        }
        LaunchedEffect(dimmed) { model.setMeters(!dimmed) }
        DisposableEffect(settings.keepScreenOn) {
            if (settings.keepScreenOn) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            onDispose { window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) }
        }
        DisposableEffect(dimmed) {
            setBrightness(if (dimmed) DIM_BRIGHTNESS else WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE)
            onDispose { setBrightness(WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE) }
        }
        DisposableEffect(Unit) {
            setSystemBars(visible = false)
            onDispose { setSystemBars(visible = true) }
        }

        val shade by animateFloatAsState(if (dimmed) DIM_SHADE else 0f)
        Box(
            Modifier
                .fillMaxSize()
                .background(MaterialTheme.colorScheme.background)
                .drawWithContent {
                    drawContent()
                    if (shade > 0f) drawRect(Color.Black, alpha = shade)
                }
                .windowInsetsPadding(WindowInsets.displayCutout)
                .pixelShift(settings.pixelShift),
        ) {
            content()
            SnackbarHost(snackbars, Modifier.align(Alignment.BottomCenter))
        }
    }

    private fun setBarStyle(light: Boolean) {
        val clear = android.graphics.Color.TRANSPARENT
        val bars = if (light) SystemBarStyle.light(clear, clear) else SystemBarStyle.dark(clear)
        enableEdgeToEdge(bars, bars)
    }

    private fun setBrightness(value: Float) {
        window.attributes = window.attributes.apply { screenBrightness = value }
    }
}

private fun ComponentActivity.setSystemBars(visible: Boolean) {
    val bars = WindowCompat.getInsetsController(window, window.decorView)
    bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    if (visible) bars.show(WindowInsetsCompat.Type.systemBars()) else bars.hide(WindowInsetsCompat.Type.systemBars())
}
