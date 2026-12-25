package com.pcaudiomixer.net

import com.pcaudiomixer.data.Target
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Passes on fader moves at a steady pace, always the newest position. A finger
 * can produce 120 or more a second. Use from one thread only.
 */
class FaderSender(
    private val scope: CoroutineScope,
    private val period: Duration = 16.milliseconds,
    private val send: (Target, Float) -> Unit,
) {
    private val newest = mutableMapOf<Target, Float>()
    private val busy = mutableSetOf<Target>()

    fun move(target: Target, volume: Float) {
        newest[target] = volume
        if (!busy.add(target)) return
        scope.launch {
            try {
                while (true) {
                    send(target, newest.remove(target) ?: break)
                    delay(period)
                }
            } finally {
                busy -= target
            }
        }
    }

    /** Drops a waiting move, so it cannot arrive after a final position. */
    fun finish(target: Target) {
        newest -= target
    }
}
