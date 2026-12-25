package io.github.befaci03.hrmonitor.wear

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.widget.Button
import android.widget.Switch
import android.widget.TextView
import io.github.befaci03.hrmonitor.core.CredentialStore

class SettingsActivity : Activity() {
    private val settings by lazy { WatchSettings(this) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_settings)

        val interval = findViewById<Button>(R.id.interval)
        fun showInterval() {
            interval.text = getString(R.string.setting_interval, settings.intervalSeconds)
        }
        interval.setOnClickListener {
            val options = WatchSettings.INTERVALS
            settings.intervalSeconds = options[(options.indexOf(settings.intervalSeconds) + 1) % options.size]
            showInterval()
        }
        showInterval()

        bind(R.id.auto_start, settings.autoStart) { settings.autoStart = it }
        bind(R.id.screen_on, settings.keepScreenOn) { settings.keepScreenOn = it }
        bind(R.id.off_wrist, settings.pauseOffWrist) { settings.pauseOffWrist = it }
        bind(R.id.wifi, settings.preferWifi) { settings.preferWifi = it }

        findViewById<Button>(R.id.pair).setOnClickListener {
            startActivity(Intent(this, PairActivity::class.java))
        }
    }

    override fun onResume() {
        super.onResume()
        val server = CredentialStore(this).load()?.server
        findViewById<TextView>(R.id.server).text =
            if (server == null) getString(R.string.status_not_paired) else getString(R.string.setting_paired_with, server)
        findViewById<Button>(R.id.pair).setText(if (server == null) R.string.pair else R.string.setting_pair_again)
    }

    private fun bind(id: Int, value: Boolean, save: (Boolean) -> Unit) {
        findViewById<Switch>(id).apply {
            isChecked = value
            setOnCheckedChangeListener { _, checked -> save(checked) }
        }
    }
}
