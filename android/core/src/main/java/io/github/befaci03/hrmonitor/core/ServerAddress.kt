package io.github.befaci03.hrmonitor.core

import java.net.URI

/** Where the server lives. Accepts whatever people are likely to type. */
data class ServerAddress(val secure: Boolean, val host: String, val port: Int) {
    val webSocketUrl: String
        get() = "${if (secure) "wss" else "ws"}://$host:$port/ws/device"

    /** Short form for text fields and storage. `parse` reads it back. */
    override fun toString() = when {
        secure -> "https://$host:$port"
        isNearby(host) -> "$host:$port"
        else -> "http://$host:$port"
    }

    companion object {
        const val DEFAULT_PORT = 7373

        fun parse(text: String): ServerAddress? {
            val trimmed = text.trim()
            if ("://" !in trimmed) {
                // Without a scheme, only trust the own network with plain text. The token and the
                // heart rate should not cross the internet unencrypted because of a missing "https".
                val guess = parse("http://$trimmed") ?: return null
                return if (isNearby(guess.host)) guess else parse("https://$trimmed")
            }
            val uri = runCatching { URI(trimmed) }.getOrNull() ?: return null
            val host = uri.host?.takeIf { it.isNotEmpty() } ?: return null
            return when (uri.scheme?.lowercase()) {
                "http", "ws" -> ServerAddress(false, host, uri.port.takeIf { it > 0 } ?: DEFAULT_PORT)
                "https", "wss" -> ServerAddress(true, host, uri.port.takeIf { it > 0 } ?: 443)
                else -> null
            }
        }

        private val NEARBY_NAMES =
            Regex("""(.+\.)?(local|lan|home|internal|intranet|private|corp|localdomain|home\.arpa|box|ts\.net)""")

        /** Whether this name or address looks like it belongs to a home network or VPN. */
        private fun isNearby(host: String): Boolean {
            if ('.' !in host || host.startsWith("[")) return true
            val parts = host.split('.').map { it.toIntOrNull() }
            if (parts.size != 4 || null in parts) return NEARBY_NAMES.matches(host.lowercase())
            val (a, b) = parts.map { it ?: 0 }
            return a == 10 || a == 127 || (a == 172 && b in 16..31) || (a == 192 && b == 168) ||
                (a == 169 && b == 254) || (a == 100 && b in 64..127)
        }
    }
}
