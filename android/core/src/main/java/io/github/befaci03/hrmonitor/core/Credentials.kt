package io.github.befaci03.hrmonitor.core

import android.content.Context
import android.content.SharedPreferences

/** [deviceId] is what the server calls us. Unknown for devices that were paired with an early version. */
data class Credentials(val server: ServerAddress, val token: String, val deviceId: Long? = null)

/** Remembers which server this device is paired with. Backups are off, so the token stays here. */
class CredentialStore(context: Context) {
    private val preferences: SharedPreferences =
        context.applicationContext.getSharedPreferences("server", Context.MODE_PRIVATE)

    fun load(): Credentials? {
        val server = preferences.getString("address", null)?.let(ServerAddress::parse) ?: return null
        val token = preferences.getString("token", null) ?: return null
        return Credentials(server, token, preferences.getLong("device", 0).takeIf { it > 0 })
    }

    fun save(credentials: Credentials) {
        preferences.edit()
            .putString("address", credentials.server.toString())
            .putString("token", credentials.token)
            .putLong("device", credentials.deviceId ?: 0)
            .apply()
    }

    fun clear() = preferences.edit().clear().apply()
}
