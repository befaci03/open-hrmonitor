package io.github.befaci03.hrmonitor.core

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import java.net.Inet4Address
import java.net.InetAddress
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow

private const val SERVICE_TYPE = "_hrmonitor._tcp"

/** Servers that announce themselves on the local network. Watches need Wi-Fi for this. */
fun discoverServers(context: Context): Flow<ServerAddress> = callbackFlow {
    val manager = context.applicationContext.getSystemService(NsdManager::class.java)
    if (manager == null) {
        close()
        return@callbackFlow
    }
    val listener = object : NsdManager.DiscoveryListener {
        override fun onServiceFound(service: NsdServiceInfo) {
            @Suppress("DEPRECATION") // The replacement only exists since Android 14.
            manager.resolveService(service, object : NsdManager.ResolveListener {
                override fun onServiceResolved(resolved: NsdServiceInfo) {
                    val address = resolved.addresses().filterIsInstance<Inet4Address>().firstOrNull() ?: return
                    trySend(ServerAddress(false, address.hostAddress ?: return, resolved.port))
                }

                override fun onResolveFailed(service: NsdServiceInfo, error: Int) = Unit
            })
        }

        override fun onServiceLost(service: NsdServiceInfo) = Unit
        override fun onDiscoveryStarted(type: String) = Unit
        override fun onDiscoveryStopped(type: String) = Unit
        override fun onStopDiscoveryFailed(type: String, error: Int) = Unit
        override fun onStartDiscoveryFailed(type: String, error: Int) {
            close()
        }
    }
    manager.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
    awaitClose { runCatching { manager.stopServiceDiscovery(listener) } }
}

private fun NsdServiceInfo.addresses(): List<InetAddress> =
    if (Build.VERSION.SDK_INT >= 34) {
        hostAddresses
    } else {
        @Suppress("DEPRECATION")
        listOfNotNull(host)
    }
