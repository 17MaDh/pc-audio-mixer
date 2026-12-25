package com.pcaudiomixer.ui.mixer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.FloatState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import kotlin.math.log10
import kotlinx.coroutines.flow.first

private const val QUIETEST_DB = -60f

/** How far the meter falls in one second, as a share of its height. */
private const val FALL_PER_SECOND = 0.8f

/** Turns a peak into a meter height. Loudness is heard in steps of decibels. */
internal fun meterHeight(peak: Float): Float =
    if (peak <= 0f) 0f else (1f - 20f * log10(peak) / QUIETEST_DB).coerceIn(0f, 1f)

internal fun nextMeterHeight(shown: Float, target: Float, seconds: Float): Float =
    if (target >= shown) target else maxOf(target, shown - FALL_PER_SECOND * seconds)

/**
 * A meter height that jumps up and falls smoothly at the screen's own frame
 * rate. It asks for no frames while there is nothing to move.
 */
@Composable
fun rememberMeter(peak: () -> Float): FloatState {
    val currentPeak by rememberUpdatedState(peak)
    val shown = remember { mutableFloatStateOf(0f) }
    LaunchedEffect(shown) {
        while (true) {
            snapshotFlow { meterHeight(currentPeak()) != shown.floatValue }.first { it }
            var last = withFrameNanos { it }
            do {
                withFrameNanos { now ->
                    val target = meterHeight(currentPeak())
                    shown.floatValue = nextMeterHeight(shown.floatValue, target, (now - last) / 1e9f)
                    last = now
                }
            } while (shown.floatValue != meterHeight(currentPeak()))
        }
    }
    return shown
}
