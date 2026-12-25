package io.github.befaci03.hrmonitor.core

import android.content.Context
import android.content.SharedPreferences

data class Credentials(val server: ServerAddress, val token: String)

/** Remembers which server this device is paired with. Backups are off, so the token stays here. */
class CredentialStore(context: Context) {
    private val preferences: SharedPreferences =
        context.applicationContext.getSharedPreferences("server", Context.MODE_PRIVATE)

    fun load(): Credentials? {
        val server = preferences.getString("address", null)?.let(ServerAddress::parse) ?: return null
        val token = preferences.getString("token", null) ?: return null
        return Credentials(server, token)
    }

    fun save(credentials: Credentials) {
        preferences.edit()
            .putString("address", credentials.server.toString())
            .putString("token", credentials.token)
            .apply()
    }

    fun clear() = preferences.edit().clear().apply()
}
