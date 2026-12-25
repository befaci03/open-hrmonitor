package io.github.befaci03.hrmonitor.core

import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject

data class Sample(val timeMs: Long, val bpm: Int)

enum class ConnectionState {
    CONNECTING,
    ONLINE,
    OFFLINE,

    /** The server does not know this device anymore. Only pairing again helps. */
    UNPAIRED,
}

sealed interface PairingResult {
    data class Paired(val credentials: Credentials) : PairingResult
    data object WrongCode : PairingResult
    data object Unreachable : PairingResult
}

private val http: OkHttpClient by lazy {
    OkHttpClient.Builder()
        .connectTimeout(8, TimeUnit.SECONDS)
        .pingInterval(15, TimeUnit.SECONDS)
        .build()
}

private sealed interface SocketEvent {
    data class Message(val json: JSONObject) : SocketEvent
    data object Closed : SocketEvent
}

/** An open socket whose events arrive on a channel instead of on OkHttp's threads. */
private class Socket(server: ServerAddress, hello: JSONObject) {
    val events = Channel<SocketEvent>(Channel.UNLIMITED)
    private val socket = http.newWebSocket(
        Request.Builder().url(server.webSocketUrl).build(),
        object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                webSocket.send(hello.toString())
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                runCatching { JSONObject(text) }.onSuccess { events.trySend(SocketEvent.Message(it)) }
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                webSocket.close(1000, null)
                events.trySend(SocketEvent.Closed)
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                events.trySend(SocketEvent.Closed)
            }
        },
    )

    fun send(message: JSONObject) = socket.send(message.toString())

    fun close() {
        if (!socket.close(1000, null)) socket.cancel()
    }

    /** Give up at once, without the goodbyes that a dead network would swallow. */
    fun abandon() {
        events.trySend(SocketEvent.Closed)
        socket.cancel()
    }
}

private fun message(type: String) = JSONObject().put("type", type)

/** Trade the code shown on the dashboard for a permanent token. */
suspend fun pair(server: ServerAddress, code: String, name: String, kind: String, model: String): PairingResult {
    val hello = message("pair").put("code", code).put("name", name).put("kind", kind).put("model", model)
    val socket = runCatching { Socket(server, hello) }.getOrNull() ?: return PairingResult.Unreachable
    try {
        val answer = withTimeoutOrNull(12_000) { socket.events.receive() }
        val json = (answer as? SocketEvent.Message)?.json ?: return PairingResult.Unreachable
        return when (json.optString("type")) {
            "paired" -> PairingResult.Paired(Credentials(server, json.getString("token"), json.optLong("device_id")))
            "error" -> PairingResult.WrongCode
            else -> PairingResult.Unreachable
        }
    } finally {
        socket.close()
    }
}

/**
 * Keeps a paired device connected and reconnects when the network comes and goes.
 *
 * [findServers] looks for servers on the network. It is only asked when the known address stays silent,
 * because routers like to give computers new ones.
 */
class ServerConnection(
    private var credentials: Credentials,
    private val findServers: suspend () -> List<ServerAddress> = { emptyList() },
    private val onLearned: (Credentials) -> Unit = {},
) {
    private val mutableState = MutableStateFlow(ConnectionState.CONNECTING)
    val state: StateFlow<ConnectionState> = mutableState.asStateFlow()

    /** One item for every `history` message the server has safely stored. */
    val acknowledgements = Channel<Unit>(Channel.UNLIMITED)

    /** Readings that could not be sent live, oldest first. They fill the gap in the history later. */
    private val missed = ArrayDeque<Sample>()

    /** How many of them are on their way. */
    @Volatile
    private var catchingUp = 0

    @Volatile
    private var socket: Socket? = null

    /** Whatever is open right now, also before the server let us in. */
    @Volatile
    private var attempt: Socket? = null
    private val hurry = Channel<Unit>(Channel.CONFLATED)

    fun start(scope: CoroutineScope): Job = scope.launch {
        var failures = 0
        while (isActive) {
            mutableState.value = ConnectionState.CONNECTING
            val wasOnline = runCatching { runOnce() }.getOrElse { error ->
                if (error is kotlinx.coroutines.CancellationException) throw error
                false
            }
            if (mutableState.value == ConnectionState.UNPAIRED) return@launch
            mutableState.value = ConnectionState.OFFLINE
            failures = if (wasOnline) 0 else failures + 1
            // Every now and then, because the search keeps the radio busy for a few seconds.
            if (failures == 3 || (failures > 3 && failures % 10 == 0)) lookElsewhere()
            withTimeoutOrNull(pauseAfter(failures)) { hurry.receive() }
        }
    }

    /**
     * The device joined another network. Connections of the old one are dead without knowing it, so do
     * not wait until they find out.
     */
    fun onNetworkChanged() {
        hurry.trySend(Unit)
        attempt?.abandon()
    }

    /** Live for one connection. Returns whether the server had let us in. */
    private suspend fun runOnce(): Boolean {
        // Whoever hurried us along up to now got what they wanted.
        hurry.tryReceive()
        val current = Socket(credentials.server, message("auth").put("token", credentials.token))
        attempt = current
        var online = false
        try {
            while (true) {
                val event = if (online) {
                    current.events.receive()
                } else {
                    withTimeoutOrNull(HANDSHAKE_MS) { current.events.receive() } ?: return false
                }
                val json = when (event) {
                    is SocketEvent.Message -> event.json
                    SocketEvent.Closed -> return online
                }
                when (json.optString("type")) {
                    "ready" -> {
                        online = true
                        learn(credentials.copy(deviceId = json.optLong("device_id")))
                        catchingUp = 0
                        socket = current
                        catchUp(current)
                        mutableState.value = ConnectionState.ONLINE
                    }
                    "ack" -> if (catchingUp > 0) {
                        synchronized(missed) { repeat(catchingUp) { missed.removeFirstOrNull() } }
                        catchingUp = 0
                        catchUp(current)
                    } else {
                        acknowledgements.trySend(Unit)
                    }
                    "error" -> if (json.optString("code") == "unauthorized") {
                        mutableState.value = ConnectionState.UNPAIRED
                        return online
                    }
                }
            }
        } finally {
            socket = null
            attempt = null
            current.close()
        }
    }

    private fun learn(better: Credentials) {
        if (better == credentials) return
        credentials = better
        onLearned(better)
    }

    /** See whether our server moved to another address, and only follow it if it can prove who it is. */
    private suspend fun lookElsewhere() {
        val id = credentials.deviceId ?: return
        val found = findServers().filter { it != credentials.server }
        val moved = found.firstOrNull { it.knows(id, credentials.token) } ?: return
        learn(credentials.copy(server = moved))
        hurry.trySend(Unit)
    }

    private fun catchUp(socket: Socket) {
        val batch = synchronized(missed) { missed.take(MAX_BATCH) }
        if (batch.isNotEmpty() && socket.send(history(batch))) catchingUp = batch.size
    }

    /** Send a live reading. While offline it is kept for the history: a late "live" reading would be a lie. */
    fun sendHeartRate(bpm: Int, beats: List<Int> = emptyList()): Boolean {
        val reading = message("hr").put("bpm", bpm)
        if (beats.isNotEmpty()) reading.put("rr", JSONArray(beats))
        if (socket?.send(reading) == true) return true
        synchronized(missed) {
            missed.addLast(Sample(System.currentTimeMillis(), bpm))
            // The batch on its way is counted from the front, so leave that alone.
            while (missed.size > MAX_MISSED && catchingUp == 0) missed.removeFirst()
        }
        return false
    }

    /** Send past readings, at most [MAX_BATCH] of them. */
    fun sendHistory(samples: List<Sample>): Boolean = socket?.send(history(samples)) ?: false

    /** Tell the server that measuring stopped, so widgets hide right away. */
    fun sendIdle(): Boolean = socket?.send(message("idle")) ?: false

    fun sendBattery(percent: Int, charging: Boolean): Boolean =
        socket?.send(message("status").put("battery", percent).put("charging", charging)) ?: false

    private fun history(samples: List<Sample>): JSONObject {
        val array = JSONArray()
        for (sample in samples) array.put(JSONObject().put("ts", sample.timeMs).put("bpm", sample.bpm))
        return message("history").put("samples", array)
    }

    companion object {
        const val MAX_BATCH = 1000

        /** Three hours at one reading per second. */
        private const val MAX_MISSED = 10_800
        private const val HANDSHAKE_MS = 10_000L

        /** Quick at first, since most interruptions are short. Later, mind the battery. */
        internal fun pauseAfter(failures: Int): Long = when {
            failures <= 1 -> 500L
            failures <= 3 -> 2_000L
            failures <= 30 -> 5_000L
            else -> 20_000L
        }
    }
}

/** Whether the server at this address knows the token. The token itself never leaves the device. */
internal suspend fun ServerAddress.knows(deviceId: Long, token: String): Boolean = withContext(Dispatchers.IO) {
    val nonce = ByteArray(16).also(SecureRandom()::nextBytes).hex()
    val url = webSocketUrl.replaceFirst("ws", "http").removeSuffix("/ws/device") + "/api/prove?device=$deviceId&nonce=$nonce"
    val answer = runCatching {
        http.newBuilder().callTimeout(4, TimeUnit.SECONDS).build().newCall(Request.Builder().url(url).build())
            .execute().use { JSONObject(it.body!!.string()).getString("proof") }
    }.getOrNull() ?: return@withContext false
    val sha = MessageDigest.getInstance("SHA-256")
    val expected = sha.digest(sha.digest(token.toByteArray()) + nonce.toByteArray()).hex()
    MessageDigest.isEqual(expected.toByteArray(), answer.toByteArray())
}

private fun ByteArray.hex() = joinToString("") { "%02x".format(it) }
