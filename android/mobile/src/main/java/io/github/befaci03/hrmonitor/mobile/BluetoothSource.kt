package io.github.befaci03.hrmonitor.mobile

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.os.Build
import android.os.ParcelUuid
import android.util.Log
import java.util.UUID
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.channels.trySendBlocking
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.withTimeoutOrNull

private fun shortUuid(id: Int): UUID = UUID.fromString("%08x-0000-1000-8000-00805f9b34fb".format(id))

private val HEART_RATE_SERVICE = shortUuid(0x180D)
private val HEART_RATE_MEASUREMENT = shortUuid(0x2A37)
private val BATTERY_SERVICE = shortUuid(0x180F)
private val BATTERY_LEVEL = shortUuid(0x2A19)
private val CLIENT_CONFIGURATION = shortUuid(0x2902)

/** Any sensor that speaks the standard Bluetooth heart rate profile. */
@SuppressLint("MissingPermission") // MainActivity asks before the service starts.
class BluetoothSource(private val context: Context) : HeartRateSource {
    private val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter

    override fun events(): Flow<SourceEvent> = flow {
        while (true) {
            val sensor = findSensor()
            if (sensor != null) {
                emitAll(readings(sensor))
                emit(SourceEvent.Lost)
            }
            // Android blocks apps that start more than five scans in half a minute.
            delay(7_000)
        }
    }

    /** Listen for a few seconds and pick the strongest signal, which should be the one worn. */
    private suspend fun findSensor(): BluetoothDevice? {
        val scanner = adapter?.bluetoothLeScanner ?: return null
        var best: ScanResult? = null
        val results = callbackFlow {
            val callback = object : ScanCallback() {
                override fun onScanResult(type: Int, result: ScanResult) {
                    trySend(result)
                }

                override fun onScanFailed(error: Int) {
                    Log.w("BluetoothSource", "scan failed: $error")
                    close()
                }
            }
            val filter = ScanFilter.Builder().setServiceUuid(ParcelUuid(HEART_RATE_SERVICE)).build()
            val settings = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build()
            scanner.startScan(listOf(filter), settings, callback)
            awaitClose { runCatching { scanner.stopScan(callback) } }
        }
        withTimeoutOrNull(4_000) {
            results.collect { result -> if (result.rssi > (best?.rssi ?: Int.MIN_VALUE)) best = result }
        }
        return best?.device
    }

    /** Ends when the sensor disconnects. */
    private fun readings(device: BluetoothDevice): Flow<SourceEvent> = callbackFlow {
        val callback = object : BluetoothGattCallback() {
            override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, state: Int) {
                if (state == BluetoothProfile.STATE_CONNECTED) gatt.discoverServices()
                else if (state == BluetoothProfile.STATE_DISCONNECTED) close()
            }

            override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
                val measurement = gatt.getService(HEART_RATE_SERVICE)?.getCharacteristic(HEART_RATE_MEASUREMENT)
                val configuration = measurement?.getDescriptor(CLIENT_CONFIGURATION)
                if (configuration == null) {
                    close()
                    return
                }
                gatt.setCharacteristicNotification(measurement, true)
                gatt.enable(configuration)
            }

            // One question at a time, or Bluetooth drops the second one.
            @Suppress("DEPRECATION")
            override fun onDescriptorWrite(gatt: BluetoothGatt, descriptor: BluetoothGattDescriptor, status: Int) {
                gatt.getService(BATTERY_SERVICE)?.getCharacteristic(BATTERY_LEVEL)?.let(gatt::readCharacteristic)
            }

            override fun onCharacteristicRead(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                value: ByteArray,
                status: Int,
            ) = onCharge(status, value)

            @Deprecated("Called instead of the one above before Android 13")
            @Suppress("DEPRECATION")
            override fun onCharacteristicRead(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) {
                if (Build.VERSION.SDK_INT < 33) characteristic.value?.let { onCharge(status, it) }
            }

            private fun onCharge(status: Int, value: ByteArray) {
                val percent = value.firstOrNull()?.toInt() ?: return
                if (status == BluetoothGatt.GATT_SUCCESS && percent in 0..100) trySendBlocking(SourceEvent.Charge(percent))
            }

            override fun onCharacteristicChanged(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                value: ByteArray,
            ) = onValue(value)

            @Deprecated("Called instead of the one above before Android 13")
            @Suppress("DEPRECATION")
            override fun onCharacteristicChanged(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic) {
                if (Build.VERSION.SDK_INT < 33) characteristic.value?.let(::onValue)
            }

            private fun onValue(value: ByteArray) {
                val measurement = HeartRateMeasurement.parse(value) ?: return
                trySendBlocking(
                    if (measurement.hasContact && measurement.bpm > 0) SourceEvent.Live(measurement.bpm, measurement.beats)
                    else SourceEvent.Lost,
                )
            }
        }
        val gatt = device.connectGatt(context, false, callback, BluetoothDevice.TRANSPORT_LE)
        awaitClose {
            gatt.disconnect()
            gatt.close()
        }
    }

    private fun BluetoothGatt.enable(descriptor: BluetoothGattDescriptor) {
        val value = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
        if (Build.VERSION.SDK_INT >= 33) {
            writeDescriptor(descriptor, value)
        } else {
            @Suppress("DEPRECATION")
            descriptor.value = value
            @Suppress("DEPRECATION")
            writeDescriptor(descriptor)
        }
    }
}
