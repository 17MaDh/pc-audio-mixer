package com.pcaudiomixer

import com.pcaudiomixer.data.App
import com.pcaudiomixer.data.Change
import com.pcaudiomixer.data.Command
import com.pcaudiomixer.data.Defaults
import com.pcaudiomixer.data.Device
import com.pcaudiomixer.data.Level
import com.pcaudiomixer.data.MediaAction
import com.pcaudiomixer.data.Mixer
import com.pcaudiomixer.data.Player
import com.pcaudiomixer.data.ServerMessage
import com.pcaudiomixer.data.Spatial
import com.pcaudiomixer.data.SpatialFormat
import com.pcaudiomixer.data.Target
import com.pcaudiomixer.data.shown
import com.pcaudiomixer.net.PairLink
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

const val SNAPSHOT = """{"type":"snapshot","protocol":1,"seq":120,"serverId":"s","serverName":"DESK","clientId":"c7",
 "master":{"volume":0.62,"muted":false},"mic":null,"defaults":{"output":"d1","input":null},
 "devices":[{"id":"d1","name":"Speakers","flow":"output"}],
 "apps":[{"id":"a","name":"Spotify","volume":0.5,"muted":false,"active":true,"route":"d1","iconRev":null}]}"""

class ProtocolTest {
    private fun snapshot() = (ServerMessage.parse(SNAPSHOT) as ServerMessage.Snapshot).mixer
    private fun Mixer.after(json: String) = apply(ServerMessage.parse(json) as ServerMessage.Changed)

    @Test
    fun `reads a snapshot`() {
        val expected = Mixer(
            serverName = "DESK", clientId = "c7", seq = 120, master = Level(0.62f, false), mic = null,
            defaults = Defaults("d1", null), devices = listOf(Device("d1", "Speakers", "output")),
            apps = listOf(App("a", "Spotify", 0.5f, muted = false, active = true, route = "d1", iconRev = null)),
        )
        assertEquals(expected, snapshot())
    }

    @Test
    fun `a change touches only what it names`() {
        val app = snapshot().after("""{"type":"appChanged","seq":121,"id":"a","volume":0.1,"origin":null}""")!!.apps[0]
        assertEquals(0.1f, app.volume)
        assertEquals("d1", app.route)
    }

    @Test
    fun `a null route means the default device`() {
        val mixer = snapshot().after("""{"type":"appChanged","seq":121,"id":"a","route":null,"origin":null}""")!!
        assertNull(mixer.apps[0].route)
    }

    @Test
    fun `losing the default output leaves no master volume`() {
        val mixer = snapshot().after(
            """{"type":"devicesChanged","seq":121,"devices":[],"defaults":{"output":null,"input":null},"origin":null}""",
        )!!
        assertNull(mixer.master)
    }

    @Test
    fun `spatial sound comes with its device and may be missing`() {
        assertNull(snapshot().outputs[0].spatial)
        fun change(format: String) =
            """{"type":"devicesChanged","seq":121,"devices":[{"id":"d1","name":"Speakers","flow":"output",
                "spatial":{"format":$format,"formats":[{"id":"{a}","name":"Windows Sonic"}]}},
                {"id":"m","name":"Mic","flow":"input","spatial":null}],"defaults":{"output":"d1","input":"m"}}"""
        val formats = listOf(SpatialFormat("{a}", "Windows Sonic"))
        assertEquals(Spatial(null, formats), snapshot().after(change("null"))!!.outputs[0].spatial)
        val on = snapshot().after(change("\"{a}\""))!!
        assertEquals(Spatial("{a}", formats), on.outputs[0].spatial)
        assertNull(on.inputs[0].spatial)
    }

    @Test
    fun `apps come and go in the order the server uses`() {
        val app = """{"id":"b","name":"chrome","volume":1.0,"muted":false,"active":true,"route":null,"iconRev":"r"}"""
        val both = snapshot().after("""{"type":"appAdded","seq":121,"app":$app,"origin":null}""")!!
        assertEquals(listOf("chrome", "Spotify"), both.apps.map { it.name })
        val one = both.after("""{"type":"appRemoved","seq":122,"id":"a","origin":null}""")!!
        assertEquals(listOf("chrome"), one.apps.map { it.name })
    }

    @Test
    fun `a skipped number is noticed and an old one ignored`() {
        assertNull(snapshot().after("""{"type":"masterChanged","seq":122,"volume":0.1}"""))
        assertEquals(snapshot(), snapshot().after("""{"type":"masterChanged","seq":120,"volume":0.1}"""))
    }

    @Test
    fun `an unknown change still counts`() {
        val message = ServerMessage.parse("""{"type":"somethingNew","seq":121}""") as ServerMessage.Changed
        assertEquals(Change.Unknown, message.change)
        assertEquals(121L, snapshot().apply(message)!!.seq)
    }

    @Test
    fun `nonsense is refused cleanly`() {
        for (text in listOf("", "hello", "[]", "{}", """{"type":"ack"}""", """{"type":"snapshot","seq":"x"}""")) {
            assertThrows(text, IllegalArgumentException::class.java) { ServerMessage.parse(text) }
        }
    }

    @Test
    fun `commands match the protocol`() {
        fun check(expected: String, command: Command) =
            assertEquals(Json.parseToJsonElement(expected), Json.parseToJsonElement(command.toJson(7)))
        check("""{"req":7,"type":"setMaster","volume":0.5}""", Command.SetLevel(Target.Master, volume = 0.5f))
        check("""{"req":7,"type":"setMic","muted":true}""", Command.SetLevel(Target.Mic, muted = true))
        check("""{"req":7,"type":"setApp","id":"a","volume":0.25}""", Command.SetLevel(Target.AppStrip("a"), 0.25f))
        check("""{"req":7,"type":"routeApp","id":"a","deviceId":null}""", Command.RouteApp("a", null))
        check(
            """{"req":7,"type":"setDefaultDevice","flow":"output","deviceId":"d1"}""",
            Command.SetDefaultDevice(Device("d1", "Speakers", "output")),
        )
        check("""{"req":7,"type":"setSpatialSound","deviceId":"d1","format":"{a}"}""", Command.SetSpatialSound("d1", "{a}"))
        check("""{"req":7,"type":"setSpatialSound","deviceId":"d1","format":null}""", Command.SetSpatialSound("d1", null))
    }

    @Test
    fun `pairing links are checked`() {
        val good = "pcmixer://pair?v=1&host=192.168.1.5&port=47800&code=012345"
        assertEquals(PairLink("192.168.1.5", 47800, "012345"), PairLink.parse(good))
        val bad = listOf(
            "", "pcmixer://pair", good.replace("v=1", "v=2"), good.replace("47800", "99999"),
            good.replace("012345", "12345"), good.replace("pcmixer", "http"), good.replace("//pair", "//other"), "::",
        )
        bad.forEach { assertNull(it, PairLink.parse(it)) }
    }

    @Test
    fun `reads players and asks them to act`() {
        val media = ServerMessage.parse(
            """{"type":"media","players":[{"id":"p","name":"Spotify","title":"Song","artist":"","playing":true,
               "canPlayPause":true,"canNext":true,"canPrevious":false,"art":null,"new":1}]}""",
        ) as ServerMessage.Media
        val spotify = Player("p", "Spotify", "Song", playing = true, canPlayPause = true, canNext = true)
        assertEquals(listOf(spotify), media.players)
        assertEquals(
            Json.parseToJsonElement("""{"req":1,"type":"media","player":"p","action":"previous"}"""),
            Json.parseToJsonElement(Command.Media("p", MediaAction.Previous).toJson(1)),
        )
        assertEquals(
            Json.parseToJsonElement("""{"req":2,"type":"showApp","id":"a"}"""),
            Json.parseToJsonElement(Command.ShowApp("a").toJson(2)),
        )
    }

    @Test
    fun `shows the picked player, then a playing one, then the first`() {
        val quiet = Player("a", "A")
        val loud = Player("b", "B", playing = true)
        assertEquals(loud, listOf(quiet, loud).shown(null))
        assertEquals(quiet, listOf(quiet, loud).shown("a"))
        assertEquals(loud, listOf(quiet, loud).shown("gone"))
        assertEquals(quiet, listOf(quiet).shown(null))
        assertNull(emptyList<Player>().shown("a"))
    }

    @Test
    fun `an older PC cannot bring apps to the front`() {
        assertEquals(false, snapshot().showApps)
        val newer = SNAPSHOT.replace("\"seq\":120", "\"seq\":120,\"showApps\":true")
        assertEquals(true, (ServerMessage.parse(newer) as ServerMessage.Snapshot).mixer.showApps)
    }
}
