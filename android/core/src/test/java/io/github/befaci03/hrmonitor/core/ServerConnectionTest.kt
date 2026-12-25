package io.github.befaci03.hrmonitor.core

import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ServerConnectionTest {
    private val server = MockWebServer()
    private val received = LinkedBlockingQueue<JSONObject>()

    /** Accept one connection and answer its first message. */
    private fun answerWith(reply: String) {
        server.enqueue(MockResponse().withWebSocketUpgrade(object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) = Unit
            override fun onMessage(webSocket: WebSocket, text: String) {
                val first = received.isEmpty()
                received.add(JSONObject(text))
                if (first) webSocket.send(reply)
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                webSocket.close(code, null)
            }
        }))
    }

    private fun address() = ServerAddress(false, server.hostName, server.port)
    private fun nextMessage() = received.poll(3, TimeUnit.SECONDS)!!

    @After
    fun tearDown() = server.shutdown()

    @Test
    fun `pairing returns the token`() = runBlocking {
        answerWith("""{"type":"paired","device_id":1,"token":"secret"}""")
        val result = pair(address(), "123456", "Watch", "wear_os", "SM-L310")
        assertEquals(PairingResult.Paired(Credentials(address(), "secret")), result)
        val hello = nextMessage()
        assertEquals("123456", hello.getString("code"))
        assertEquals("wear_os", hello.getString("kind"))
    }

    @Test
    fun `a wrong code is told apart from a missing server`() = runBlocking {
        answerWith("""{"type":"error","code":"bad_code","message":"no"}""")
        assertEquals(PairingResult.WrongCode, pair(address(), "000000", "Watch", "wear_os", ""))
        val nobody = ServerAddress(false, "127.0.0.1", 9)
        assertEquals(PairingResult.Unreachable, pair(nobody, "000000", "Watch", "wear_os", ""))
    }

    @Test
    fun `readings flow once the server is ready`() = runBlocking {
        answerWith("""{"type":"ready","device_id":1}""")
        val connection = ServerConnection(Credentials(address(), "secret"))
        val job = connection.start(this@runBlocking)
        withTimeout(3_000) { connection.state.first { it == ConnectionState.ONLINE } }
        assertEquals("secret", nextMessage().getString("token"))
        assertTrue(connection.sendHeartRate(72))
        assertEquals(72, nextMessage().getInt("bpm"))
        assertTrue(connection.sendHistory(listOf(Sample(5, 60))))
        assertEquals(5, nextMessage().getJSONArray("samples").getJSONObject(0).getLong("ts"))
        job.cancelAndJoin()
    }

    @Test
    fun `a revoked device stops trying`() = runBlocking(Dispatchers.Default) {
        answerWith("""{"type":"error","code":"unauthorized","message":"bye"}""")
        val connection = ServerConnection(Credentials(address(), "old"))
        withTimeout(3_000) { connection.start(this).join() }
        assertEquals(ConnectionState.UNPAIRED, connection.state.value)
        assertEquals(1, server.requestCount)
    }
}
