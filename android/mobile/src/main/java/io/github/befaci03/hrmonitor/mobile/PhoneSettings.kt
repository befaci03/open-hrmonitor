package io.github.befaci03.hrmonitor.mobile

import android.content.Context

class PhoneSettings(context: Context) {
    private val preferences = context.applicationContext.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var source: SourceKind
        get() = SourceKind.entries.find { it.name == preferences.getString("source", null) } ?: SourceKind.HEALTH_CONNECT
        set(value) = preferences.edit().putString("source", value.name).apply()
}
