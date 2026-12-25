package com.pcaudiomixer.ui.mixer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitVerticalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.verticalDrag
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.pcaudiomixer.ui.theme.LocalMixerColors
import com.pcaudiomixer.ui.theme.MixerColors

private val CapHeight = 40.dp
private val CapWidth = 52.dp
private val GrooveWidth = 6.dp
private val MeterWidth = 8.dp
private val MeterGap = 12.dp

/** On a very short fader, full travel still takes at least this much movement. */
private val ShortestTravel = 160.dp

/**
 * A vertical fader with its meter. It moves by as much as the finger does, so
 * touching it anywhere never makes the volume jump. Double-tap to type a value.
 *
 * [volume] and [meter] are read only while drawing. A drag or a meter update
 * therefore repaints this one fader and rebuilds nothing.
 */
@Composable
fun Fader(
    volume: () -> Float,
    meter: () -> Float,
    label: String,
    muted: Boolean,
    enabled: Boolean,
    onMove: (Float) -> Unit,
    onRelease: (Float) -> Unit,
    onEdit: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalMixerColors.current
    val haptics = LocalHapticFeedback.current
    val currentVolume by rememberUpdatedState(volume)
    val currentOnMove by rememberUpdatedState(onMove)
    val currentOnRelease by rememberUpdatedState(onRelease)
    val currentOnEdit by rememberUpdatedState(onEdit)

    Canvas(
        modifier
            .semantics {
                contentDescription = label
                progressBarRangeInfo = ProgressBarRangeInfo(volume(), 0f..1f)
                if (!enabled) {
                    disabled()
                } else {
                    setProgress { onRelease(it.coerceIn(0f, 1f)); true }
                    onClick { onEdit(); true }
                }
            }
            .pointerInput(enabled) {
                if (enabled) detectTapGestures(onDoubleTap = { currentOnEdit() })
            }
            .pointerInput(enabled) {
                if (!enabled) return@pointerInput
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    var value = currentVolume()
                    val travel = maxOf(size.height - CapHeight.toPx(), ShortestTravel.toPx())

                    fun moveBy(pixels: Float) {
                        val next = (value - pixels / travel).coerceIn(0f, 1f)
                        if (next == value) return
                        haptics.tickBetween(value, next)
                        value = next
                        currentOnMove(next)
                    }

                    val start = awaitVerticalTouchSlopOrCancellation(down.id) { change, over ->
                        change.consume()
                        haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
                        moveBy(over)
                    } ?: return@awaitEachGesture
                    try {
                        verticalDrag(start.id) { change ->
                            moveBy(change.positionChange().y)
                            change.consume()
                        }
                    } finally {
                        // Also runs if the connection drops mid-drag.
                        currentOnRelease(value)
                    }
                }
            },
    ) {
        drawFader(volume(), meter(), muted, colors)
    }
}

/** One tick per tenth, and a firmer one at each end. */
private fun HapticFeedback.tickBetween(from: Float, to: Float) {
    when {
        to == 0f || to == 1f -> performHapticFeedback(HapticFeedbackType.SegmentTick)
        (from * 10).toInt() != (to * 10).toInt() ->
            performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
    }
}

private fun DrawScope.drawFader(volume: Float, meter: Float, muted: Boolean, colors: MixerColors) {
    val cap = Size(CapWidth.toPx().coerceAtMost(size.width), CapHeight.toPx())
    val top = cap.height / 2
    val travel = size.height - cap.height
    if (travel <= 0f) return
    val capY = top + travel * (1 - volume)

    // Groove and meter sit side by side, centred as a pair.
    val grooveX = center.x - MeterGap.toPx() / 2
    val meterX = center.x + (CapWidth.toPx() + MeterGap.toPx()) / 2
    bar(grooveX, top, travel, GrooveWidth, colors)
    bar(meterX, top, travel, MeterWidth, colors)

    if (meter > 0f) {
        val fill = Brush.verticalGradient(
            0f to colors.meterHigh, 0.08f to colors.meterHigh, 0.2f to colors.meterMid, 0.4f to colors.meterLow,
            startY = top, endY = top + travel,
        )
        val width = MeterWidth.toPx()
        clipRect(top = top + travel * (1 - meter)) {
            drawRoundRect(fill, Offset(meterX - width / 2, top), Size(width, travel), CornerRadius(width / 2))
        }
    }

    drawRoundRect(
        if (muted) colors.capMuted else colors.cap,
        Offset(grooveX - cap.width / 2, capY - cap.height / 2),
        cap,
        CornerRadius(6.dp.toPx()),
    )
    drawRect(
        colors.groove,
        Offset(grooveX - cap.width / 2 + 6.dp.toPx(), capY - 1.dp.toPx()),
        Size(cap.width - 12.dp.toPx(), 2.dp.toPx()),
    )
}

private fun DrawScope.bar(x: Float, top: Float, height: Float, width: Dp, colors: MixerColors) {
    val w = width.toPx()
    drawRoundRect(colors.groove, Offset(x - w / 2, top), Size(w, height), CornerRadius(w / 2))
}
