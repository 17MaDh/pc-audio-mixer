package com.pcaudiomixer

import com.pcaudiomixer.data.Command
import com.pcaudiomixer.data.Target
import com.pcaudiomixer.net.MixerClient
import com.pcaudiomixer.net.Outcome
import com.pcaudiomixer.net.PairResult
import com.pcaudiomixer.net.PairedPc
import com.pcaudiomixer.net.Status
import com.pcaudiomixer.net.pair
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** Runs the real client against a pretend PC. */
class MixerClientTest {
    private val server = MockWebServer()
    private val scope = CoroutineScope(Dispatchers.Default.limitedParallelism(1))
    private val http = OkHttpClient()
    private val client = MixerClient(scope, http, "Tablet")
    private val received = LinkedBlockingQueue<String>()
    private val sockets = LinkedBlockingQueue<WebSocket>()

    @Before fun start() = server.start()

    @After
    fun stop() {
        scope.cancel()
        http.dispatcher.cancelAll()
        server.close()
    }

    private fun pc() = PairedPc("s", "DESK", server.hostName, server.port, "secret")

    private fun acceptConnection(snapshot: String = SNAPSHOT) = server.enqueue(
        MockResponse.Builder().webSocketUpgrade(object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                sockets += webSocket
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                received += text
                if ("hello" in text) webSocket.send(snapshot)
            }
        }).build(),
    )

    private fun nextMessage() = requireNotNull(received.poll(5, TimeUnit.SECONDS)) { "nothing was sent" }
    private fun socket() = requireNotNull(sockets.poll(5, TimeUnit.SECONDS)) { "no connection" }
    private fun run(block: suspend CoroutineScope.() -> Unit) = runBlocking { withTimeout(15.seconds) { block() } }
    private suspend fun awaitStatus(status: Status) = client.status.first { it == status }

    @Test
    fun `says hello with its token and shows the state`() = run {
        acceptConnection()
        client.connect(pc())
        awaitStatus(Status.Online)
        assertEquals("""{"type":"hello","protocol":1,"clientName":"Tablet"}""", nextMessage())
        assertEquals("Bearer secret", server.takeRequest().headers["Authorization"])
        assertEquals("DESK", client.mixer.value?.serverName)
    }

    @Test
    fun `comes back after the connection drops and keeps the state meanwhile`() = run {
        acceptConnection()
        client.connect(pc())
        awaitStatus(Status.Online)
        socket().close(1001, null)
        awaitStatus(Status.Connecting)
        assertNotNull(client.mixer.value)
        acceptConnection(SNAPSHOT.replace("0.62", "0.11"))
        client.mixer.first { it?.master?.volume == 0.11f }
        awaitStatus(Status.Online)
    }

    @Test
    fun `asks for everything again after a gap`() = run {
        acceptConnection()
        client.connect(pc())
        awaitStatus(Status.Online)
        nextMessage()
        val socket = socket()
        socket.send("""{"type":"masterChanged","seq":125,"volume":0.1}""")
        assertEquals("""{"type":"resync"}""", nextMessage())
        socket.send(SNAPSHOT.replace("120", "130").replace("0.62", "0.33"))
        assertEquals(0.33f, client.mixer.first { it?.seq == 130L }?.master?.volume)
    }

    @Test
    fun `stops trying when the PC no longer knows it`() = run {
        server.enqueue(MockResponse(code = 401))
        client.connect(pc())
        awaitStatus(Status.Unpaired)
        assertEquals(1, server.requestCount)
    }

    @Test
    fun `reports a different protocol version`() = run {
        acceptConnection("""{"type":"error","req":null,"code":"UNSUPPORTED_PROTOCOL","message":"no"}""")
        client.connect(pc())
        awaitStatus(Status.Incompatible)
    }

    @Test
    fun `requests get their own answers, and none when the connection drops`() = run {
        acceptConnection()
        client.connect(pc())
        awaitStatus(Status.Online)
        nextMessage()
        val socket = socket()
        fun ask() = async(Dispatchers.IO) { client.request(Command.SetLevel(Target.Master, muted = true)) }
        val good = ask()
        val req = { Regex("\"req\":(\\d+)").find(nextMessage())!!.groupValues[1] }
        socket.send("""{"type":"ack","req":${req()}}""")
        assertEquals(Outcome.Done, good.await())
        val bad = ask()
        socket.send("""{"type":"error","req":${req()},"code":"INTERNAL","message":"Broken."}""")
        assertEquals(Outcome.Failed("Broken."), bad.await())
        val lost = ask()
        nextMessage()
        socket.close(1001, null)
        assertEquals(Outcome.NoAnswer, lost.await())
    }

    @Test
    fun `meters stay off across a reconnect`() = run {
        client.setMeters(false)
        acceptConnection()
        client.connect(pc())
        nextMessage()
        assertEquals("""{"type":"setMeters","enabled":false}""", nextMessage())
    }

    @Test
    fun `disconnecting ends the connection and the retries`() = run {
        acceptConnection()
        client.connect(pc())
        awaitStatus(Status.Online)
        client.disconnect()
        awaitStatus(Status.Idle)
        assertEquals(1, server.requestCount)
    }

    @Test
    fun `pairing tells the reasons apart`() = run {
        suspend fun answer(code: Int, body: String): PairResult {
            server.enqueue(MockResponse(code = code, body = body))
            return http.pair(server.hostName, server.port, "123456", "Tablet")
        }
        val paired = answer(200, """{"token":"secret-token","serverId":"s","serverName":"DESK"}""") as PairResult.Paired
        assertEquals("secret-token", paired.pc.token)
        assertTrue("secret-token" !in paired.toString())
        assertEquals(PairResult.WrongCode, answer(403, """{"code":"WRONG_CODE","message":""}"""))
        assertEquals(PairResult.Closed, answer(403, """{"code":"PAIRING_CLOSED","message":""}"""))
        assertEquals(PairResult.Unreachable, answer(200, "<html>a router's page</html>"))
        assertEquals(PairResult.BadAddress, http.pair("not a host", 1, "123456", "Tablet"))
    }
}
