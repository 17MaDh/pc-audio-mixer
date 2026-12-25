package com.pcaudiomixer.display

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.IntOffset
import kotlin.time.Duration.Companion.minutes
import kotlinx.coroutines.delay

/** How far the picture ever moves from its place, in pixels. */
const val MAX_SHIFT = 3

// Every position is one to three pixels from the one before it.
internal val SHIFTS = listOf(
    IntOffset(0, 0), IntOffset(2, 1), IntOffset(3, 3), IntOffset(1, 3), IntOffset(-1, 2), IntOffset(-3, 3),
    IntOffset(-3, 1), IntOffset(-2, -1), IntOffset(-3, -3), IntOffset(-1, -3), IntOffset(1, -2), IntOffset(3, -3),
    IntOffset(3, -1), IntOffset(1, 0),
)

/** Moves everything by a few pixels each minute, so no edge burns in. */
@Composable
fun Modifier.pixelShift(enabled: Boolean): Modifier {
    var step by remember { mutableIntStateOf(0) }
    LaunchedEffect(enabled) {
        step = 0
        while (enabled) {
            delay(1.minutes)
            step = (step + 1) % SHIFTS.size
        }
    }
    return layout { measurable, constraints ->
        val placeable = measurable.measure(constraints)
        layout(placeable.width, placeable.height) { placeable.place(SHIFTS[step]) }
    }
}
