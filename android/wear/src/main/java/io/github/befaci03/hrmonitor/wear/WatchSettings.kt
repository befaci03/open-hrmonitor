package io.github.befaci03.hrmonitor.wear

import android.content.Context

/** Options on the watch. Changes apply the next time sharing starts. */
class WatchSettings(context: Context) {
    private val preferences = context.applicationContext.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var intervalSeconds: Int
        get() = preferences.getInt("interval", 1)
        set(value) = preferences.edit().putInt("interval", value).apply()

    var autoStart by Flag("auto_start", false)
    var keepScreenOn by Flag("screen_on", false)
    var pauseOffWrist by Flag("off_wrist", true)
    var preferWifi by Flag("wifi", false)

    private inner class Flag(private val key: String, private val default: Boolean) {
        operator fun getValue(owner: Any, property: Any?) = preferences.getBoolean(key, default)
        operator fun setValue(owner: Any, property: Any?, value: Boolean) =
            preferences.edit().putBoolean(key, value).apply()
    }

    companion object {
        val INTERVALS = listOf(1, 2, 5, 10, 30)
    }
}
