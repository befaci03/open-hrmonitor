package io.github.befaci03.hrmonitor.core

import java.net.URI

/** Where the server lives. Accepts whatever people are likely to type. */
data class ServerAddress(val secure: Boolean, val host: String, val port: Int) {
    val webSocketUrl: String
        get() = "${if (secure) "wss" else "ws"}://$host:$port/ws/device"

    /** Short form for text fields and storage. `parse` reads it back. */
    override fun toString() = if (secure) "https://$host:$port" else "$host:$port"

    companion object {
        const val DEFAULT_PORT = 7373

        fun parse(text: String): ServerAddress? {
            val trimmed = text.trim()
            val withScheme = if ("://" in trimmed) trimmed else "http://$trimmed"
            val uri = runCatching { URI(withScheme) }.getOrNull() ?: return null
            val host = uri.host?.takeIf { it.isNotEmpty() } ?: return null
            return when (uri.scheme?.lowercase()) {
                "http", "ws" -> ServerAddress(false, host, uri.port.takeIf { it > 0 } ?: DEFAULT_PORT)
                "https", "wss" -> ServerAddress(true, host, uri.port.takeIf { it > 0 } ?: 443)
                else -> null
            }
        }
    }
}
