package com.pcaudiomixer.display

import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first

/** Dims the screen when nobody has touched it for a while. */
class IdleDimmer(private val now: () -> Long = SystemClock::elapsedRealtime) {
    var dimmed by mutableStateOf(false)
        private set

    private var lastTouch = now()

    /** True if the screen was dimmed, so this touch should do nothing else. */
    fun touched(): Boolean {
        lastTouch = now()
        return dimmed.also { dimmed = false }
    }

    /** Runs until cancelled, then leaves the screen bright. */
    suspend fun watch(idleMillis: Long) {
        lastTouch = now()
        try {
            while (true) {
                val left = lastTouch + idleMillis - now()
                if (left > 0) {
                    delay(left)
                } else {
                    dimmed = true
                    snapshotFlow { dimmed }.first { !it }
                }
            }
        } finally {
            dimmed = false
        }
    }
}
