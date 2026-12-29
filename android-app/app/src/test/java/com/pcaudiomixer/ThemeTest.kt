package com.pcaudiomixer

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import com.pcaudiomixer.data.ThemeName
import com.pcaudiomixer.data.theme
import com.pcaudiomixer.ui.theme.look
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ThemeTest {
    private fun contrast(a: Color, b: Color): Float {
        val (dark, light) = listOf(a.luminance(), b.luminance()).sorted()
        return (light + 0.05f) / (dark + 0.05f)
    }

    /** 4.5 for text and 3 for shapes, as WCAG asks. */
    @Test
    fun `every theme can be read`() {
        val problems = ThemeName.entries.flatMap { theme ->
            val scheme = theme.look.scheme
            val mixer = theme.look.mixer
            listOf(
                Triple("text", contrast(scheme.onSurface, scheme.surface), 4.5f),
                Triple("text on background", contrast(scheme.onBackground, scheme.background), 4.5f),
                Triple("quiet text", contrast(scheme.onSurfaceVariant, scheme.background), 4.5f),
                Triple("quiet text on a picker", contrast(scheme.onSurfaceVariant, scheme.surfaceContainer), 4.5f),
                Triple("accent text", contrast(scheme.primary, scheme.background), 4.5f),
                Triple("text on accent", contrast(scheme.onPrimary, scheme.primary), 4.5f),
                Triple("chosen", contrast(scheme.onSecondaryContainer, scheme.secondaryContainer), 4.5f),
                Triple("mute", contrast(scheme.onError, scheme.error), 4.5f),
                Triple("cap", contrast(mixer.cap, scheme.surface), 3f),
                Triple("cap line", contrast(mixer.cap, mixer.groove), 3f),
            ).filter { it.second < it.third }.map { "$theme ${it.first}: ${it.second}" }
        }
        assertTrue(problems.joinToString("\n"), problems.isEmpty())
    }

    @Test
    fun `the theme from version 1_1 is kept`() {
        assertEquals(ThemeName.Dark, theme(null, false))
        assertEquals(ThemeName.TrueBlack, theme(null, true))
        assertEquals(ThemeName.TrueBlack, theme(null, null))
        assertEquals(ThemeName.Sand, theme("Sand", true))
        assertEquals(ThemeName.TrueBlack, theme("Gone", null))
    }
}
