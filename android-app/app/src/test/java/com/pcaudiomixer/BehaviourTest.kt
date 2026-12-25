package com.pcaudiomixer

import androidx.compose.runtime.snapshots.Snapshot
import com.pcaudiomixer.data.Peaks
import com.pcaudiomixer.data.Target
import com.pcaudiomixer.display.IdleDimmer
import com.pcaudiomixer.display.MAX_SHIFT
import com.pcaudiomixer.display.SHIFTS
import com.pcaudiomixer.net.FaderSender
import com.pcaudiomixer.net.PeakBoard
import com.pcaudiomixer.ui.mixer.meterHeight
import com.pcaudiomixer.ui.mixer.nextMeterHeight
import kotlin.math.abs
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class BehaviourTest {
    @Test
    fun `a fast drag is slowed down and ends on the last position`() = runTest {
        val sent = mutableListOf<Pair<Long, Float>>()
        val sender = FaderSender(backgroundScope) { _, volume -> sent += currentTime to volume }
        repeat(240) {
            sender.move(Target.Master, it / 239f)
            delay(4)
        }
        delay(100)
        assertEquals(1f, sent.last().second)
        assertTrue(sent.zipWithNext().all { (a, b) -> b.first - a.first >= 16 })
        assertTrue("${sent.size} sent", sent.size in 55..61)
    }

    @Test
    fun `nothing is sent after the final position`() = runTest {
        val sent = mutableListOf<Float>()
        val sender = FaderSender(backgroundScope) { _, volume -> sent += volume }
        sender.move(Target.Master, 0.1f)
        runCurrent()
        sender.move(Target.Master, 0.2f)
        sender.finish(Target.Master)
        delay(100)
        assertEquals(listOf(0.1f), sent)
    }

    @Test
    fun `dims when idle, and the waking touch is reported once`() = runTest {
        val dimmer = IdleDimmer { currentTime }
        backgroundScope.launch { dimmer.watch(120_000) }
        advanceTimeBy(100_000)
        assertFalse(dimmer.touched())
        advanceTimeBy(119_000)
        assertFalse(dimmer.dimmed)
        advanceTimeBy(2_000)
        assertTrue(dimmer.dimmed)
        assertTrue(dimmer.touched())
        assertFalse(dimmer.touched())
        Snapshot.sendApplyNotifications()
        runCurrent()
        advanceTimeBy(121_000)
        assertTrue("dims again", dimmer.dimmed)
    }

    @Test
    fun `the picture moves one to three pixels at a time`() {
        (SHIFTS + SHIFTS.first()).zipWithNext { a, b ->
            assertTrue("$a to $b", maxOf(abs(a.x - b.x), abs(a.y - b.y)) in 1..MAX_SHIFT)
        }
        assertTrue(SHIFTS.all { abs(it.x) <= MAX_SHIFT && abs(it.y) <= MAX_SHIFT })
    }

    @Test
    fun `meters use decibels and fall smoothly`() {
        assertEquals(0f, meterHeight(0f))
        assertEquals(1f, meterHeight(1f))
        assertEquals(0.5f, meterHeight(0.0316f), 0.01f)
        assertEquals(0.9f, nextMeterHeight(0.2f, 0.9f, 0.016f))
        assertEquals(0.82f, nextMeterHeight(0.9f, 0f, 0.1f), 0.001f)
        assertEquals(0.5f, nextMeterHeight(0.51f, 0.5f, 1f))
    }

    @Test
    fun `an app missing from the peaks is silent`() {
        val board = PeakBoard()
        val level = board.level(Target.AppStrip("a"))
        board.update(Peaks(0.5f, 0f, mapOf("a" to 0.7f)))
        assertEquals(0.7f, level.floatValue)
        board.update(Peaks(0.5f, 0f, emptyMap()))
        assertEquals(0f, level.floatValue)
    }
}
