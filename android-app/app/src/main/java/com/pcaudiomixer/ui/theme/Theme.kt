package com.pcaudiomixer.ui.theme

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.text.TextStyle
import com.pcaudiomixer.data.ThemeName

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

@Immutable
class Look(val scheme: ColorScheme, val mixer: MixerColors, val isLight: Boolean = false)

private val Text = Color(0xFFE4E5E7)

private val Dark = Look(
    darkColorScheme(
        primary = Color(0xFFFFB454),
        onPrimary = Color(0xFF2B1A00),
        secondaryContainer = Color(0xFF3A2E1C),
        onSecondaryContainer = Color(0xFFFFDDB0),
        error = Color(0xFFFF8A7A),
        onError = Color(0xFF3A0A04),
        background = Color(0xFF131518),
        onBackground = Text,
        surface = Color(0xFF1B1E22),
        onSurface = Text,
        onSurfaceVariant = Color(0xFFA9AEB6),
        surfaceContainerLow = Color(0xFF1B1E22),
        surfaceContainer = Color(0xFF22262B),
        surfaceContainerHigh = Color(0xFF282C32),
        surfaceContainerHighest = Color(0xFF30353C),
        outline = Color(0xFF6A717B),
        outlineVariant = Color(0xFF2E333A),
    ),
    MixerColors(groove = Color(0xFF0B0C0E), cap = Text, capMuted = Color(0xFF7B828C), stripBorder = Color(0xFF2E333A)),
)

// Every large area is #000000, which switches OLED pixels off.
private val TrueBlack = Look(
    Dark.scheme.copy(
        background = Color.Black,
        surface = Color.Black,
        surfaceContainerLow = Color.Black,
        surfaceContainer = Color(0xFF0C0C0C),
        surfaceContainerHigh = Color(0xFF121212),
        surfaceContainerHighest = Color(0xFF1C1C1C),
        outlineVariant = Color(0xFF333333),
    ),
    Dark.mixer.copy(groove = Color(0xFF1C1C1C), cap = Color(0xFFC9CACC), stripBorder = Color(0xFF121212)),
)

/** Builds every other shade from three, so a new theme is one line. */
private fun dark(background: Long, surface: Long, accent: Long): Look {
    val (back, strip, main) = listOf(Color(background), Color(surface), Color(accent))
    fun raised(by: Float) = lerp(strip, Text, by)
    return Look(
        Dark.scheme.copy(
            primary = main,
            onPrimary = lerp(Color.Black, main, 0.12f),
            secondaryContainer = lerp(strip, main, 0.2f),
            onSecondaryContainer = lerp(main, Color.White, 0.55f),
            background = back,
            surface = strip,
            onSurfaceVariant = raised(0.7f),
            surfaceContainerLow = strip,
            surfaceContainer = raised(0.04f),
            surfaceContainerHigh = raised(0.07f),
            surfaceContainerHighest = raised(0.11f),
            outline = raised(0.42f),
            outlineVariant = raised(0.1f),
        ),
        Dark.mixer.copy(groove = lerp(back, Color.Black, 0.45f), capMuted = raised(0.5f), stripBorder = raised(0.09f)),
    )
}

private fun light(background: Long, surface: Long, accent: Long, text: Long): Look {
    val (back, strip, main) = listOf(Color(background), Color(surface), Color(accent))
    val ink = Color(text)
    fun sunk(by: Float) = lerp(strip, ink, by)
    return Look(
        lightColorScheme(
            primary = main,
            onPrimary = Color.White,
            secondaryContainer = lerp(strip, main, 0.16f),
            onSecondaryContainer = lerp(main, Color.Black, 0.45f),
            error = Color(0xFFC0362C),
            onError = Color.White,
            background = back,
            onBackground = ink,
            surface = strip,
            onSurface = ink,
            onSurfaceVariant = sunk(0.7f),
            surfaceContainerLow = strip,
            surfaceContainer = sunk(0.05f),
            surfaceContainerHigh = sunk(0.07f),
            surfaceContainerHighest = sunk(0.1f),
            outline = sunk(0.5f),
            outlineVariant = sunk(0.25f),
        ),
        MixerColors(
            groove = sunk(0.14f),
            cap = sunk(0.85f),
            capMuted = sunk(0.45f),
            stripBorder = sunk(0.12f),
            meterLow = Color(0xFF1F9D63),
            meterMid = Color(0xFFD29A12),
            meterHigh = Color(0xFFD1402F),
        ),
        isLight = true,
    )
}

private fun Look.withMeters(low: Long, mid: Long, high: Long) =
    Look(scheme, mixer.copy(meterLow = Color(low), meterMid = Color(mid), meterHigh = Color(high)), isLight)

private val Looks = mapOf(
    ThemeName.TrueBlack to TrueBlack,
    ThemeName.Dark to Dark,
    ThemeName.Midnight to dark(0xFF0D1326, 0xFF151D36, 0xFF8AB4FF),
    ThemeName.Ocean to dark(0xFF08191D, 0xFF0F262C, 0xFF4DD7D0),
    ThemeName.Forest to dark(0xFF0E1711, 0xFF16231A, 0xFF8FD694),
    ThemeName.Violet to dark(0xFF17112A, 0xFF211938, 0xFFC4A2FF),
    ThemeName.Rose to dark(0xFF201118, 0xFF2D1A23, 0xFFFF9EBB),
    ThemeName.Coffee to dark(0xFF1B1512, 0xFF28201B, 0xFFE0B28A),
    ThemeName.Neon to dark(0xFF0B0B14, 0xFF151522, 0xFFFF6BDD).withMeters(0xFF2DE2E6, 0xFFA98BFF, 0xFFFF4FD8),
    ThemeName.Light to light(0xFFECEFF3, 0xFFFFFFFF, 0xFF2F5FD0, 0xFF1B1E22),
    ThemeName.Sand to light(0xFFEFE5D3, 0xFFFFFAF0, 0xFF96500C, 0xFF33291C),
    ThemeName.Mint to light(0xFFDDEEE5, 0xFFFAFFFC, 0xFF0B7252, 0xFF16261E),
)

val ThemeName.look: Look get() = Looks.getValue(this)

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
fun MixerTheme(theme: ThemeName, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalMixerColors provides theme.look.mixer) {
        MaterialTheme(theme.look.scheme, typography = MixerTypography, content = content)
    }
}
