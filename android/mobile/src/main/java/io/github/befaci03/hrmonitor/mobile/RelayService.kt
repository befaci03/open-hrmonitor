package io.github.befaci03.hrmonitor.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import io.github.befaci03.hrmonitor.core.ConnectionState
import io.github.befaci03.hrmonitor.core.CredentialStore
import io.github.befaci03.hrmonitor.core.Sample
import io.github.befaci03.hrmonitor.core.ServerConnection
import io.github.befaci03.hrmonitor.core.nearbyServers
import io.github.befaci03.hrmonitor.core.networkChanges
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

data class RelayState(
    val running: Boolean = false,
    val latest: Sample? = null,
    val connection: ConnectionState = ConnectionState.OFFLINE,
)

/** Passes readings from the chosen source on to the server while the phone is in a pocket. */
class RelayService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var connection: ServerConnection? = null
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (connection != null) return START_NOT_STICKY
        val kind = PhoneSettings(this).source
        val credentials = CredentialStore(this).load()
        if (credentials == null || !goForeground(kind)) {
            stopSelf()
            return START_NOT_STICKY
        }
        wakeLock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "hrmonitor:relay")
            .apply { acquire() }

        val store = CredentialStore(this)
        val server = ServerConnection(credentials, { nearbyServers(this) }, store::save)
        connection = server
        mutableState.value = RelayState(running = true, connection = ConnectionState.CONNECTING)
        server.start(scope)
        scope.launch {
            server.state.collect { state ->
                mutableState.update { it.copy(connection = state) }
                if (state == ConnectionState.UNPAIRED) {
                    CredentialStore(this@RelayService).clear()
                    stopSelf()
                }
            }
        }
        scope.launch { networkChanges(this@RelayService).collect { server.onNetworkChanged() } }
        val source = when (kind) {
            SourceKind.HEALTH_CONNECT -> HealthConnectSource(this)
            SourceKind.BLUETOOTH -> BluetoothSource(this)
        }
        scope.launch {
            source.events().collect { event ->
                when (event) {
                    is SourceEvent.Live -> {
                        server.sendHeartRate(event.bpm, event.beats)
                        show(Sample(System.currentTimeMillis(), event.bpm))
                    }
                    is SourceEvent.Past -> {
                        deliver(server, event.samples)
                        event.onStored()
                        event.samples.lastOrNull()?.let(::show)
                    }
                    is SourceEvent.Charge -> server.sendBattery(event.percent, false)
                    SourceEvent.Lost -> server.sendIdle()
                }
            }
        }
        return START_NOT_STICKY
    }

    private fun show(sample: Sample) = mutableState.update {
        if (sample.timeMs >= (it.latest?.timeMs ?: 0)) it.copy(latest = sample) else it
    }

    /** Send past readings in batches and return once all of them are confirmed. */
    private suspend fun deliver(server: ServerConnection, samples: List<Sample>) {
        for (batch in samples.chunked(ServerConnection.MAX_BATCH)) {
            var stored = false
            while (!stored) {
                server.state.first { it == ConnectionState.ONLINE }
                // Confirmations of an earlier, interrupted attempt must not count for this one.
                while (server.acknowledgements.tryReceive().isSuccess) Unit
                stored = server.sendHistory(batch) &&
                    withTimeoutOrNull(10_000) { server.acknowledgements.receive() } != null
            }
        }
    }

    override fun onDestroy() {
        connection?.sendIdle()
        scope.cancel()
        wakeLock?.release()
        mutableState.update { RelayState(connection = it.connection) }
        super.onDestroy()
    }

    private fun goForeground(kind: SourceKind): Boolean {
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.notification_channel), NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_heart)
            .setContentTitle(getString(R.string.notification_title))
            .setContentIntent(open)
            .setOngoing(true)
            .build()
        return try {
            when {
                Build.VERSION.SDK_INT >= 34 && kind == SourceKind.HEALTH_CONNECT ->
                    startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_HEALTH)
                Build.VERSION.SDK_INT >= 29 && kind == SourceKind.BLUETOOTH ->
                    startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
                else -> startForeground(1, notification)
            }
            true
        } catch (error: RuntimeException) {
            // Thrown when a permission was taken away in the meantime.
            Log.w("RelayService", "cannot run in the foreground", error)
            false
        }
    }

    companion object {
        private const val CHANNEL = "sharing"
        private val mutableState = MutableStateFlow(RelayState())
        val state: StateFlow<RelayState> = mutableState.asStateFlow()

        fun start(context: Context) {
            context.startForegroundService(Intent(context, RelayService::class.java))
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, RelayService::class.java))
        }
    }
}
