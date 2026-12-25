package io.github.befaci03.hrmonitor.core

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.os.BatteryManager
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.toSet
import kotlinx.coroutines.withTimeoutOrNull

data class Battery(val percent: Int, val charging: Boolean)

/** The charge of this device, now and whenever it changes. */
fun batteryLevel(context: Context): Flow<Battery> = callbackFlow {
    val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
            val scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
            if (level < 0 || scale <= 0) return
            trySend(Battery(level * 100 / scale, intent.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0))
        }
    }
    context.applicationContext.registerReceiver(receiver, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
    awaitClose { context.applicationContext.unregisterReceiver(receiver) }
}.distinctUntilChanged()

/** Emits whenever traffic starts to take another way, for example Wi-Fi instead of the phone. */
fun networkChanges(context: Context): Flow<Unit> = callbackFlow {
    val manager = context.applicationContext.getSystemService(ConnectivityManager::class.java)
    val callback = object : ConnectivityManager.NetworkCallback() {
        private var current: Network? = null

        override fun onAvailable(network: Network) {
            // The first one is what we already use.
            if (current != null && current != network) trySend(Unit)
            current = network
        }

        override fun onLost(network: Network) {
            // Keep it in mind: the next one is a change, even if it is the same network again.
            if (current == network) trySend(Unit)
        }
    }
    manager.registerDefaultNetworkCallback(callback)
    awaitClose { manager.unregisterNetworkCallback(callback) }
}

/** Every server that answers within a few seconds. */
suspend fun nearbyServers(context: Context): List<ServerAddress> {
    val found = mutableSetOf<ServerAddress>()
    withTimeoutOrNull(5_000) { discoverServers(context).toSet(found) }
    return found.toList()
}
