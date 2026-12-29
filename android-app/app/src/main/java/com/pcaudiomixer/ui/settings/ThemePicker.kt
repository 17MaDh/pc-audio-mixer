package com.pcaudiomixer.ui.settings

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.pcaudiomixer.R
import com.pcaudiomixer.data.ThemeName
import com.pcaudiomixer.ui.theme.Look
import com.pcaudiomixer.ui.theme.look

private val ThemeName.label
    get() = when (this) {
        ThemeName.TrueBlack -> R.string.theme_true_black
        ThemeName.Dark -> R.string.theme_dark
        ThemeName.Midnight -> R.string.theme_midnight
        ThemeName.Ocean -> R.string.theme_ocean
        ThemeName.Forest -> R.string.theme_forest
        ThemeName.Violet -> R.string.theme_violet
        ThemeName.Rose -> R.string.theme_rose
        ThemeName.Coffee -> R.string.theme_coffee
        ThemeName.Neon -> R.string.theme_neon
        ThemeName.Light -> R.string.theme_light
        ThemeName.Sand -> R.string.theme_sand
        ThemeName.Mint -> R.string.theme_mint
    }

/** Every theme as a small picture of the mixer in its own colours. */
@Composable
fun ThemePicker(current: ThemeName, onChoose: (ThemeName) -> Unit) {
    val colors = MaterialTheme.colorScheme
    FlowRow(
        Modifier.selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ThemeName.entries.forEach { theme ->
            val chosen = theme == current
            Column(
                Modifier
                    .clip(RoundedCornerShape(12.dp))
                    .selectable(chosen, role = Role.RadioButton, onClick = { onChoose(theme) }),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Surface(
                    Modifier.size(88.dp, 56.dp),
                    shape = RoundedCornerShape(12.dp),
                    color = theme.look.scheme.background,
                    border = if (chosen) BorderStroke(3.dp, colors.primary) else BorderStroke(1.dp, colors.outline),
                ) {
                    Canvas(Modifier) { drawPreview(theme.look) }
                }
                Text(
                    stringResource(theme.label),
                    style = MaterialTheme.typography.labelMedium,
                    color = if (chosen) colors.primary else colors.onSurfaceVariant,
                )
            }
        }
    }
}

/** Three strips: groove, meter and cap. The middle cap has the accent colour. */
private fun DrawScope.drawPreview(look: Look) {
    val strip = Size(18.dp.toPx(), 36.dp.toPx())
    val gap = 5.dp.toPx()
    val left = (size.width - strip.width * 3 - gap * 2) / 2
    val top = (size.height - strip.height) / 2
    fun box(color: Color, x: Float, y: Float, width: Float, height: Float, radius: Float) =
        drawRoundRect(color, Offset(x, y), Size(width, height), CornerRadius(radius))

    listOf(0.35f, 0.6f, 0.2f).forEachIndexed { index, position ->
        val x = left + index * (strip.width + gap)
        val dp = 1.dp.toPx()
        val travel = strip.height - 8 * dp
        box(look.mixer.stripBorder, x, top, strip.width, strip.height, 4 * dp)
        box(look.scheme.surface, x + dp, top + dp, strip.width - 2 * dp, strip.height - 2 * dp, 3 * dp)
        box(look.mixer.groove, x + 6 * dp, top + 4 * dp, 2 * dp, travel, dp)
        val level = travel * (1 - position)
        box(look.mixer.meterLow, x + 13 * dp, top + 4 * dp + travel - level, 2 * dp, level, dp)
        val cap = if (index == 1) look.scheme.primary else look.mixer.cap
        box(cap, x + 3 * dp, top + 2 * dp + travel * position, 8 * dp, 5 * dp, dp)
    }
}
