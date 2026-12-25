package io.github.befaci03.hrmonitor.mobile

import io.github.befaci03.hrmonitor.core.Sample
import kotlinx.coroutines.flow.Flow

enum class SourceKind(val wireName: String) {
    HEALTH_CONNECT("health_connect"),
    BLUETOOTH("ble_strap"),
}

/** What a source has to say. */
sealed interface SourceEvent {
    /** Measured just now, with the milliseconds between the latest beats if the sensor knows them. */
    data class Live(val bpm: Int, val beats: List<Int> = emptyList()) : SourceEvent

    /** The battery of the sensor, not of the phone. */
    data class Charge(val percent: Int) : SourceEvent

    /** Measured earlier. `onStored` runs once the server has all of it. */
    class Past(val samples: List<Sample>, val onStored: () -> Unit) : SourceEvent

    /** The sensor was taken off or went out of range. */
    data object Lost : SourceEvent
}

interface HeartRateSource {
    /** Runs for as long as it is collected. */
    fun events(): Flow<SourceEvent>
}
