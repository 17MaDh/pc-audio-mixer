package com.pcaudiomixer.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle

/** Colours the mixer needs beyond the Material ones. */
@Immutable
data class MixerColors(
    val groove: Color,
    val cap: Color,
    val capMuted: Color,
    val stripBorder: Color,
    val meterLow: Color = Color(0xFF4CC38A),
    val meterMid: Color = Color(0xFFE5B84B),
    val meterHigh: Color = Color(0xFFE5604D),
)

val LocalMixerColors = staticCompositionLocalOf<MixerColors> { error("No MixerTheme") }

private val Amber = Color(0xFFFFB454)
private val Muted = Color(0xFFFF8A7A)

private val Dark = darkColorScheme(
    primary = Amber,
    onPrimary = Color(0xFF2B1A00),
    secondaryContainer = Color(0xFF3A2E1C),
    onSecondaryContainer = Color(0xFFFFDDB0),
    error = Muted,
    onError = Color(0xFF3A0A04),
    background = Color(0xFF131518),
    onBackground = Color(0xFFE4E5E7),
    surface = Color(0xFF1B1E22),
    onSurface = Color(0xFFE4E5E7),
    onSurfaceVariant = Color(0xFFA9AEB6),
    surfaceContainerLow = Color(0xFF1B1E22),
    surfaceContainer = Color(0xFF22262B),
    surfaceContainerHigh = Color(0xFF282C32),
    surfaceContainerHighest = Color(0xFF30353C),
    outline = Color(0xFF6A717B),
    outlineVariant = Color(0xFF2E333A),
)

// Every large area is #000000, which switches OLED pixels off.
private val TrueBlack = Dark.copy(
    background = Color.Black,
    surface = Color.Black,
    surfaceContainerLow = Color.Black,
    surfaceContainer = Color(0xFF0C0C0C),
    surfaceContainerHigh = Color(0xFF121212),
    surfaceContainerHighest = Color(0xFF1C1C1C),
    outlineVariant = Color(0xFF333333),
)

private val DarkMixer = MixerColors(groove = Color(0xFF0B0C0E), cap = Color(0xFFE4E5E7), capMuted = Color(0xFF7B828C), stripBorder = Color(0xFF2E333A))
private val TrueBlackMixer =
    DarkMixer.copy(groove = Color(0xFF1C1C1C), cap = Color(0xFFC9CACC), stripBorder = Color(0xFF121212))

// Digits of equal width, so changing numbers do not jitter.
private fun TextStyle.steadyDigits() = copy(fontFeatureSettings = "tnum")

private val MixerTypography = Typography().run {
    copy(
        titleMedium = titleMedium.steadyDigits(),
        titleLarge = titleLarge.steadyDigits(),
        headlineMedium = headlineMedium.steadyDigits(),
    )
}

@Composable
fun MixerTheme(trueBlack: Boolean, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalMixerColors provides if (trueBlack) TrueBlackMixer else DarkMixer) {
        MaterialTheme(if (trueBlack) TrueBlack else Dark, typography = MixerTypography, content = content)
    }
}
