package io.github.befaci03.hrmonitor.core

import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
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
        .pingInterval(20, TimeUnit.SECONDS)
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
            "paired" -> PairingResult.Paired(Credentials(server, json.getString("token")))
            "error" -> PairingResult.WrongCode
            else -> PairingResult.Unreachable
        }
    } finally {
        socket.close()
    }
}

/** Keeps a paired device connected and reconnects when the network comes and goes. */
class ServerConnection(private val credentials: Credentials) {
    private val mutableState = MutableStateFlow(ConnectionState.CONNECTING)
    val state: StateFlow<ConnectionState> = mutableState.asStateFlow()

    /** One item for every `history` message the server has safely stored. */
    val acknowledgements = Channel<Unit>(Channel.UNLIMITED)

    @Volatile
    private var socket: Socket? = null

    fun start(scope: CoroutineScope): Job = scope.launch {
        var pause = 1_000L
        while (isActive) {
            mutableState.value = ConnectionState.CONNECTING
            val wasOnline = runCatching { runOnce() }.getOrElse { error ->
                if (error is kotlinx.coroutines.CancellationException) throw error
                false
            }
            if (mutableState.value == ConnectionState.UNPAIRED) return@launch
            mutableState.value = ConnectionState.OFFLINE
            if (wasOnline) pause = 1_000L
            delay(pause)
            pause = (pause * 2).coerceAtMost(15_000L)
        }
    }

    /** Live for one connection. Returns whether the server had let us in. */
    private suspend fun runOnce(): Boolean {
        val current = Socket(credentials.server, message("auth").put("token", credentials.token))
        var online = false
        try {
            while (true) {
                val json = when (val event = current.events.receive()) {
                    is SocketEvent.Message -> event.json
                    SocketEvent.Closed -> return online
                }
                when (json.optString("type")) {
                    "ready" -> {
                        online = true
                        socket = current
                        mutableState.value = ConnectionState.ONLINE
                    }
                    "ack" -> acknowledgements.trySend(Unit)
                    "error" -> if (json.optString("code") == "unauthorized") {
                        mutableState.value = ConnectionState.UNPAIRED
                        return online
                    }
                }
            }
        } finally {
            socket = null
            current.close()
        }
    }

    /** Send a live reading. Dropped while offline: a late "live" reading would be a lie. */
    fun sendHeartRate(bpm: Int): Boolean = socket?.send(message("hr").put("bpm", bpm)) ?: false

    /** Send past readings, at most [MAX_BATCH] of them. */
    fun sendHistory(samples: List<Sample>): Boolean {
        val array = JSONArray()
        for (sample in samples) array.put(JSONObject().put("ts", sample.timeMs).put("bpm", sample.bpm))
        return socket?.send(message("history").put("samples", array)) ?: false
    }

    /** Tell the server that measuring stopped, so widgets hide right away. */
    fun sendIdle(): Boolean = socket?.send(message("idle")) ?: false

    companion object {
        const val MAX_BATCH = 1000
    }
}
