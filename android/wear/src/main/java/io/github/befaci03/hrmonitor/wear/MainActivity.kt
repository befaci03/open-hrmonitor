package io.github.befaci03.hrmonitor.wear

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.hardware.Sensor
import android.hardware.SensorManager
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import android.widget.Button
import android.widget.TextView
import io.github.befaci03.hrmonitor.core.ConnectionState
import io.github.befaci03.hrmonitor.core.CredentialStore
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

class MainActivity : Activity() {
    private val scope = MainScope()
    private val settings by lazy { WatchSettings(this) }
    private val hasSensor by lazy {
        getSystemService(SensorManager::class.java).getDefaultSensor(Sensor.TYPE_HEART_RATE) != null
    }
    private var permissionRefused = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)
        findViewById<Button>(R.id.toggle).setOnClickListener { toggle() }
        findViewById<Button>(R.id.settings).setOnClickListener {
            startActivity(Intent(this, SettingsActivity::class.java))
        }
        scope.launch { MonitorService.state.collect { show(it) } }
        if (savedInstanceState == null && settings.autoStart && isPaired() && !MonitorService.state.value.running) {
            startSharing()
        }
    }

    override fun onResume() {
        super.onResume()
        show(MonitorService.state.value)
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    private fun isPaired() = CredentialStore(this).load() != null

    private fun toggle() {
        when {
            MonitorService.state.value.running -> MonitorService.stop(this)
            !isPaired() -> startActivity(Intent(this, PairActivity::class.java))
            else -> startSharing()
        }
    }

    private fun startSharing() {
        if (checkSelfPermission(Manifest.permission.BODY_SENSORS) == PackageManager.PERMISSION_GRANTED) {
            MonitorService.start(this)
            return
        }
        val wanted = mutableListOf(Manifest.permission.BODY_SENSORS)
        if (Build.VERSION.SDK_INT >= 33) wanted += Manifest.permission.POST_NOTIFICATIONS
        requestPermissions(wanted.toTypedArray(), 1)
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        // An empty answer means the dialog was interrupted, not that the person said no.
        if (permissions.isEmpty()) return
        permissionRefused =
            checkSelfPermission(Manifest.permission.BODY_SENSORS) != PackageManager.PERMISSION_GRANTED
        if (permissionRefused) show(MonitorService.state.value) else MonitorService.start(this)
    }

    private fun show(state: MonitorState) {
        val paired = isPaired()
        findViewById<TextView>(R.id.bpm).text = state.bpm?.toString() ?: getString(R.string.no_reading)
        findViewById<TextView>(R.id.status).setText(
            when {
                !hasSensor -> R.string.status_no_sensor
                state.running && state.connection == ConnectionState.OFFLINE -> R.string.status_offline
                state.running && state.connection == ConnectionState.CONNECTING -> R.string.status_connecting
                state.running && !state.onWrist -> R.string.status_off_wrist
                state.running && state.bpm == null -> R.string.status_searching
                state.running -> R.string.status_live
                !paired && state.connection == ConnectionState.UNPAIRED -> R.string.status_unpaired
                !paired -> R.string.status_not_paired
                permissionRefused -> R.string.status_no_permission
                else -> R.string.status_ready
            },
        )
        findViewById<Button>(R.id.toggle).apply {
            isEnabled = hasSensor
            setText(if (state.running) R.string.stop else if (paired) R.string.start else R.string.pair)
        }
        if (state.running && settings.keepScreenOn) {
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }
}
