package io.github.befaci03.hrmonitor.wear

import android.app.Activity
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.widget.Button
import android.widget.EditText
import android.widget.TextView
import io.github.befaci03.hrmonitor.core.CredentialStore
import io.github.befaci03.hrmonitor.core.PairingResult
import io.github.befaci03.hrmonitor.core.ServerAddress
import io.github.befaci03.hrmonitor.core.discoverServers
import io.github.befaci03.hrmonitor.core.pair
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.firstOrNull
import kotlinx.coroutines.launch

class PairActivity : Activity() {
    private val scope = MainScope()
    private val code by lazy { findViewById<EditText>(R.id.code) }
    private val server by lazy { findViewById<EditText>(R.id.server) }
    private val message by lazy { findViewById<TextView>(R.id.message) }
    private val button by lazy { findViewById<Button>(R.id.pair) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_pair)
        button.setOnClickListener { submit() }
        CredentialStore(this).load()?.let { server.setText(it.server.toString()) }
        scope.launch {
            val found = discoverServers(this@PairActivity).firstOrNull() ?: return@launch
            // Never overwrite an address someone typed.
            if (server.text.isEmpty()) {
                server.setText(found.toString())
                message.setText(R.string.pair_found)
            }
        }
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    private fun submit() {
        val digits = code.text.toString()
        val address = ServerAddress.parse(server.text.toString())
        if (digits.length != 6) return message.setText(R.string.pair_bad_code)
        if (address == null) return message.setText(R.string.pair_bad_address)

        button.isEnabled = false
        message.setText(R.string.pair_working)
        scope.launch {
            val result = pair(address, digits, watchName(), "wear_os", "${Build.MANUFACTURER} ${Build.MODEL}")
            button.isEnabled = true
            when (result) {
                is PairingResult.Paired -> {
                    // A running session would go on using the old token.
                    MonitorService.stop(this@PairActivity)
                    CredentialStore(this@PairActivity).save(result.credentials)
                    finish()
                }
                PairingResult.WrongCode -> {
                    code.text.clear()
                    message.setText(R.string.pair_wrong_code)
                }
                PairingResult.Unreachable -> message.setText(R.string.pair_unreachable)
            }
        }
    }

    /** The name set by the owner, like "Galaxy Watch7 (K3F2)", or the model number. */
    private fun watchName() = Settings.Global.getString(contentResolver, "device_name") ?: Build.MODEL
}
