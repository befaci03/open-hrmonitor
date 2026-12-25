package io.github.befaci03.hrmonitor.wear

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import io.github.befaci03.hrmonitor.core.ConnectionState
import io.github.befaci03.hrmonitor.core.CredentialStore
import io.github.befaci03.hrmonitor.core.ServerConnection
import io.github.befaci03.hrmonitor.core.batteryLevel
import io.github.befaci03.hrmonitor.core.nearbyServers
import io.github.befaci03.hrmonitor.core.networkChanges
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class MonitorState(
    val running: Boolean = false,
    val bpm: Int? = null,
    val onWrist: Boolean = true,
    val connection: ConnectionState = ConnectionState.OFFLINE,
)

/**
 * Reads the heart rate sensor and streams it to the server, also while the screen is off.
 *
 * Uses the plain Android sensor instead of Health Services on purpose: it exists on every Wear OS
 * version and brand, and delivers about one reading per second.
 */
class MonitorService : Service(), SensorEventListener {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val sensors by lazy { getSystemService(SensorManager::class.java) }
    private val network by lazy { getSystemService(ConnectivityManager::class.java) }
    private lateinit var settings: WatchSettings
    private var connection: ServerConnection? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifi: ConnectivityManager.NetworkCallback? = null
    private var lastSent = 0L
    private var measured: Int? = null
    private var measuredAt = 0L

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (connection != null) return START_NOT_STICKY
        val credentials = CredentialStore(this).load()
        val sensor = sensors.getDefaultSensor(Sensor.TYPE_HEART_RATE)
        if (credentials == null || sensor == null || !goForeground()) {
            stopSelf()
            return START_NOT_STICKY
        }
        settings = WatchSettings(this)

        wakeLock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "hrmonitor:sharing")
            .apply { acquire() }
        if (settings.preferWifi) useWifi()

        val store = CredentialStore(this)
        val server = ServerConnection(credentials, { nearbyServers(this) }, store::save)
        connection = server
        mutableState.value = MonitorState(running = true, connection = ConnectionState.CONNECTING)
        server.start(scope)
        scope.launch {
            server.state.collect { state ->
                mutableState.update { it.copy(connection = state) }
                if (state == ConnectionState.UNPAIRED) {
                    CredentialStore(this@MonitorService).clear()
                    stopSelf()
                }
            }
        }

        scope.launch { networkChanges(this@MonitorService).collect { if (wifi == null) server.onNetworkChanged() } }
        scope.launch {
            batteryLevel(this@MonitorService)
                .combine(server.state) { battery, state -> battery.takeIf { state == ConnectionState.ONLINE } }
                .distinctUntilChanged()
                .collect { battery -> battery?.let { server.sendBattery(it.percent, it.charging) } }
        }

        // Android only reports a heart rate when it changes, and a calm heart can hold the same
        // number for a while. Repeat it, or the server would think that we are gone.
        scope.launch {
            while (true) {
                delay(settings.intervalSeconds * 1000L)
                sendIfDue()
            }
        }

        sensors.registerListener(this, sensor, SensorManager.SENSOR_DELAY_NORMAL)
        if (settings.pauseOffWrist) {
            sensors.getDefaultSensor(Sensor.TYPE_LOW_LATENCY_OFFBODY_DETECT)?.let {
                sensors.registerListener(this, it, SensorManager.SENSOR_DELAY_NORMAL)
            }
        }
        // Not sticky: Android would restart us in the background, where the sensor stays silent.
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        sensors.unregisterListener(this)
        connection?.sendIdle()
        scope.cancel()
        wifi?.let {
            network.unregisterNetworkCallback(it)
            network.bindProcessToNetwork(null)
        }
        wakeLock?.release()
        mutableState.update { MonitorState(connection = it.connection) }
        super.onDestroy()
    }

    override fun onSensorChanged(event: SensorEvent) {
        when (event.sensor.type) {
            Sensor.TYPE_LOW_LATENCY_OFFBODY_DETECT -> setOnWrist(event.values[0] != 0f)
            Sensor.TYPE_HEART_RATE -> onHeartRate(event.values[0].roundToInt(), event.accuracy)
        }
    }

    override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit

    private fun onHeartRate(bpm: Int, accuracy: Int) {
        if (accuracy == SensorManager.SENSOR_STATUS_NO_CONTACT && settings.pauseOffWrist) {
            setOnWrist(false)
            return
        }
        // Zero means that the sensor is still looking for a pulse.
        measured = bpm.takeIf { it > 0 } ?: return
        measuredAt = SystemClock.elapsedRealtime()
        mutableState.update { it.copy(bpm = bpm, onWrist = true) }
        sendIfDue()
    }

    private fun sendIfDue() {
        val bpm = measured ?: return
        val now = SystemClock.elapsedRealtime()
        // Readings do not arrive on the dot, so a little early still counts.
        val due = now - lastSent >= settings.intervalSeconds * 1000L - 300
        if (!due || now - measuredAt >= REPEAT_FOR_MS) return
        // Kept for later when there is no connection, so it counts either way.
        connection?.sendHeartRate(bpm)
        lastSent = now
    }

    private fun setOnWrist(onWrist: Boolean) {
        val before = mutableState.value
        if (!onWrist) measured = null
        if (before.onWrist == onWrist) return
        mutableState.update { it.copy(onWrist = onWrist, bpm = if (onWrist) it.bpm else null) }
        if (!onWrist) connection?.sendIdle()
    }

    /** Ask for a direct Wi-Fi connection instead of tunnelling through the phone. */
    private fun useWifi() {
        val request = NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build()
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(available: Network) {
                network.bindProcessToNetwork(available)
                connection?.onNetworkChanged()
            }

            override fun onLost(lost: Network) {
                network.bindProcessToNetwork(null)
                connection?.onNetworkChanged()
            }
        }
        network.requestNetwork(request, callback)
        wifi = callback
    }

    private fun goForeground(): Boolean {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val builder = if (Build.VERSION.SDK_INT >= 26) {
            getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(CHANNEL, getString(R.string.notification_channel), NotificationManager.IMPORTANCE_LOW),
            )
            Notification.Builder(this, CHANNEL)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }
        val notification = builder
            .setSmallIcon(R.drawable.ic_heart)
            .setContentTitle(getString(R.string.notification_title))
            .setContentIntent(open)
            .setOngoing(true)
            .build()
        return try {
            if (Build.VERSION.SDK_INT >= 34) {
                startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_HEALTH)
            } else {
                startForeground(1, notification)
            }
            true
        } catch (error: RuntimeException) {
            // Thrown when the sensor permission was taken away in the meantime.
            Log.w("MonitorService", "cannot run in the foreground", error)
            false
        }
    }

    companion object {
        private const val CHANNEL = "sharing"

        /** Past this, silence means that the sensor stopped working and not that the heart is calm. */
        private const val REPEAT_FOR_MS = 60_000L
        private val mutableState = MutableStateFlow(MonitorState())
        val state: StateFlow<MonitorState> = mutableState.asStateFlow()

        fun start(context: Context) {
            val intent = Intent(context, MonitorService::class.java)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(intent) else context.startService(intent)
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, MonitorService::class.java))
        }
    }
}
