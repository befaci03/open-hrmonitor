package io.github.befaci03.hrmonitor.mobile

import android.Manifest
import android.bluetooth.BluetoothManager
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.text.format.DateUtils
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.RadioGroup
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.health.connect.client.HealthConnectClient
import androidx.health.connect.client.HealthConnectFeatures
import androidx.health.connect.client.PermissionController
import androidx.lifecycle.lifecycleScope
import io.github.befaci03.hrmonitor.core.ConnectionState
import io.github.befaci03.hrmonitor.core.CredentialStore
import io.github.befaci03.hrmonitor.core.PairingResult
import io.github.befaci03.hrmonitor.core.ServerAddress
import io.github.befaci03.hrmonitor.core.discoverServers
import io.github.befaci03.hrmonitor.core.pair
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.firstOrNull
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private val settings by lazy { PhoneSettings(this) }
    private val credentials by lazy { CredentialStore(this) }
    private var problem: Int? = null
    private var pairingAgain = false

    private val healthPermissions =
        registerForActivityResult(PermissionController.createRequestPermissionResultContract()) { granted ->
            startOrExplain(HealthConnectSource.READ_HEART_RATE in granted)
        }
    private val systemPermissions =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            if (settings.source == SourceKind.BLUETOOTH) startOrExplain(bluetoothPermissions().all(::isGranted))
            else requestHealthAccess()
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)
        padForSystemBars(findViewById(R.id.root))

        findViewById<Button>(R.id.toggle).setOnClickListener { toggle() }
        findViewById<Button>(R.id.pair).setOnClickListener { submitPairing() }
        findViewById<Button>(R.id.pair_again).setOnClickListener {
            pairingAgain = true
            show()
        }
        findViewById<RadioGroup>(R.id.source).apply {
            check(if (settings.source == SourceKind.BLUETOOTH) R.id.source_bluetooth else R.id.source_health)
            setOnCheckedChangeListener { _, id ->
                settings.source = if (id == R.id.source_bluetooth) SourceKind.BLUETOOTH else SourceKind.HEALTH_CONNECT
                problem = null
                // The running service would keep using the old source.
                RelayService.stop(this@MainActivity)
                show()
            }
        }

        lifecycleScope.launch { RelayService.state.collect { show() } }
        lifecycleScope.launch {
            // "2 minutes ago" gets old by itself.
            while (isActive) {
                delay(15_000)
                show()
            }
        }
        lifecycleScope.launch {
            val found = discoverServers(this@MainActivity).firstOrNull() ?: return@launch
            val field = findViewById<EditText>(R.id.server)
            if (field.text.isEmpty()) {
                field.setText(found.toString())
                findViewById<TextView>(R.id.pair_message).setText(R.string.server_found)
            }
        }
    }

    /** Android 15 draws apps below the system bars whether they like it or not. */
    private fun padForSystemBars(root: View) {
        if (Build.VERSION.SDK_INT < 30) return
        root.setOnApplyWindowInsetsListener { view, insets ->
            val bars = insets.getInsets(
                android.view.WindowInsets.Type.systemBars() or android.view.WindowInsets.Type.ime(),
            )
            view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            insets
        }
    }

    private fun toggle() {
        problem = null
        if (RelayService.state.value.running) {
            RelayService.stop(this)
            return
        }
        when (settings.source) {
            SourceKind.HEALTH_CONNECT -> {
                if (HealthConnectClient.getSdkStatus(this) != HealthConnectClient.SDK_AVAILABLE) {
                    return explain(R.string.status_health_missing)
                }
            }
            SourceKind.BLUETOOTH -> {
                if (getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled != true) {
                    return explain(R.string.status_bluetooth_off)
                }
            }
        }
        val wanted = buildList {
            if (settings.source == SourceKind.BLUETOOTH) addAll(bluetoothPermissions())
            if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
        }
        systemPermissions.launch(wanted.toTypedArray())
    }

    private fun requestHealthAccess() {
        val client = HealthConnectClient.getOrCreate(this)
        val background = client.features.getFeatureStatus(
            HealthConnectFeatures.FEATURE_READ_HEALTH_DATA_IN_BACKGROUND,
        ) == HealthConnectFeatures.FEATURE_STATUS_AVAILABLE
        val wanted = buildSet {
            add(HealthConnectSource.READ_HEART_RATE)
            if (background) add(HealthConnectSource.READ_IN_BACKGROUND)
        }
        lifecycleScope.launch {
            val granted = runCatching { client.permissionController.getGrantedPermissions() }.getOrDefault(emptySet())
            if (granted.containsAll(wanted)) startOrExplain(true) else healthPermissions.launch(wanted)
        }
    }

    private fun bluetoothPermissions() =
        if (Build.VERSION.SDK_INT >= 31) {
            listOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
        } else {
            listOf(Manifest.permission.ACCESS_FINE_LOCATION)
        }

    private fun isGranted(permission: String) = checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

    private fun startOrExplain(allowed: Boolean) {
        if (allowed) RelayService.start(this) else explain(R.string.status_permission)
    }

    private fun explain(text: Int) {
        problem = text
        show()
    }

    private fun submitPairing() {
        val message = findViewById<TextView>(R.id.pair_message)
        val button = findViewById<Button>(R.id.pair)
        val code = findViewById<EditText>(R.id.code)
        val address = ServerAddress.parse(findViewById<EditText>(R.id.server).text.toString())
            ?: return message.setText(R.string.pair_bad_address)
        if (code.text.length != 6) return message.setText(R.string.pair_bad_code)

        button.isEnabled = false
        message.setText(R.string.pair_working)
        lifecycleScope.launch {
            val name = Settings.Global.getString(contentResolver, "device_name") ?: Build.MODEL
            val model = "${Build.MANUFACTURER} ${Build.MODEL}"
            when (val result = pair(address, code.text.toString(), name, settings.source.wireName, model)) {
                is PairingResult.Paired -> {
                    // A running session would go on using the old token.
                    RelayService.stop(this@MainActivity)
                    credentials.save(result.credentials)
                    pairingAgain = false
                    message.text = ""
                }
                PairingResult.WrongCode -> message.setText(R.string.pair_wrong_code)
                PairingResult.Unreachable -> message.setText(R.string.pair_unreachable)
            }
            code.text.clear()
            button.isEnabled = true
            show()
        }
    }

    private fun show() {
        val state = RelayService.state.value
        val server = credentials.load()?.server
        findViewById<TextView>(R.id.bpm).text = state.latest?.bpm?.toString() ?: getString(R.string.no_reading)
        findViewById<TextView>(R.id.status).text = statusText(state, server != null)
        findViewById<Button>(R.id.toggle).apply {
            isEnabled = server != null
            setText(if (state.running) R.string.stop else R.string.start)
        }
        findViewById<TextView>(R.id.source_hint).setText(
            if (settings.source == SourceKind.BLUETOOTH) R.string.source_bluetooth_hint else R.string.source_health_hint,
        )
        val showPairing = server == null || pairingAgain
        findViewById<View>(R.id.pairing).visibility = if (showPairing) View.VISIBLE else View.GONE
        findViewById<View>(R.id.paired).visibility = if (showPairing) View.GONE else View.VISIBLE
        findViewById<TextView>(R.id.paired_with).text = getString(R.string.server_paired, server)
    }

    private fun statusText(state: RelayState, paired: Boolean): CharSequence {
        val latest = state.latest
        val waiting = if (settings.source == SourceKind.BLUETOOTH) R.string.status_waiting_bluetooth else R.string.status_waiting_health
        return when {
            state.running && state.connection == ConnectionState.OFFLINE -> getText(R.string.status_offline)
            state.running && state.connection == ConnectionState.CONNECTING -> getText(R.string.status_connecting)
            state.running && latest != null -> getString(
                R.string.status_live,
                DateUtils.getRelativeTimeSpanString(latest.timeMs, System.currentTimeMillis(), DateUtils.SECOND_IN_MILLIS),
            )
            state.running -> getText(waiting)
            !paired && state.connection == ConnectionState.UNPAIRED -> getText(R.string.status_unpaired)
            !paired -> getText(R.string.status_not_paired)
            else -> getText(problem ?: R.string.status_ready)
        }
    }
}
