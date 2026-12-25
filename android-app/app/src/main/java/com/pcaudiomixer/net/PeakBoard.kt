package com.pcaudiomixer.net

import androidx.compose.runtime.FloatState
import androidx.compose.runtime.MutableFloatState
import androidx.compose.runtime.mutableFloatStateOf
import com.pcaudiomixer.data.Peaks
import com.pcaudiomixer.data.Target
import java.util.concurrent.ConcurrentHashMap

/**
 * The newest meter values. Each strip watches only its own number, and reads it
 * while drawing, so 30 updates a second never rebuild the screen.
 */
class PeakBoard {
    private val levels = ConcurrentHashMap<Target, MutableFloatState>()

    fun level(target: Target): FloatState = state(target)

    fun update(peaks: Peaks) {
        state(Target.Master).floatValue = peaks.master
        state(Target.Mic).floatValue = peaks.mic
        peaks.apps.forEach { (id, peak) -> state(Target.AppStrip(id)).floatValue = peak }
        // An app the server leaves out is silent.
        levels.forEach { (target, level) ->
            if (target is Target.AppStrip && target.id !in peaks.apps) level.floatValue = 0f
        }
    }

    fun clear() = levels.values.forEach { it.floatValue = 0f }

    private fun state(target: Target) = levels.getOrPut(target) { mutableFloatStateOf(0f) }
}
