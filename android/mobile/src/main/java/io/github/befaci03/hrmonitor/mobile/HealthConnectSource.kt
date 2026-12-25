package io.github.befaci03.hrmonitor.mobile

import android.content.Context
import android.util.Log
import androidx.health.connect.client.HealthConnectClient
import androidx.health.connect.client.changes.UpsertionChange
import androidx.health.connect.client.permission.HealthPermission
import androidx.health.connect.client.records.HeartRateRecord
import androidx.health.connect.client.request.ChangesTokenRequest
import androidx.health.connect.client.request.ReadRecordsRequest
import androidx.health.connect.client.time.TimeRangeFilter
import io.github.befaci03.hrmonitor.core.Sample
import java.time.Duration
import java.time.Instant
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.FlowCollector
import kotlinx.coroutines.flow.flow

/**
 * Follows what Samsung Health writes into Health Connect. This is the only door a Galaxy Fit
 * leaves open: the band runs no apps and does not broadcast its readings.
 *
 * Asks for changes rather than for a time range, because bands deliver old readings late.
 */
class HealthConnectSource(private val context: Context) : HeartRateSource {
    private val preferences = context.getSharedPreferences("health_connect", Context.MODE_PRIVATE)

    override fun events(): Flow<SourceEvent> = flow {
        val client = HealthConnectClient.getOrCreate(context)
        while (true) {
            try {
                val token = preferences.getString("token", null)
                if (token == null || !sendChanges(client, token)) sendLastDay(client)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                // Usually the hourly quota or a restart of Health Connect. The next round retries.
                Log.w("HealthConnectSource", "reading failed", error)
            }
            delay(POLL_MS)
        }
    }

    /** Returns false when the token is too old and everything has to be read again. */
    private suspend fun FlowCollector<SourceEvent>.sendChanges(client: HealthConnectClient, first: String): Boolean {
        var token = first
        do {
            val changes = client.getChanges(token)
            if (changes.changesTokenExpired) return false
            token = changes.nextChangesToken
            val records = changes.changes.filterIsInstance<UpsertionChange>().map { it.record }
            emitPast(records.filterIsInstance<HeartRateRecord>(), token)
        } while (changes.hasMore)
        return true
    }

    private suspend fun FlowCollector<SourceEvent>.sendLastDay(client: HealthConnectClient) {
        // Taken before reading, so nothing written in between can slip through.
        val token = client.getChangesToken(ChangesTokenRequest(setOf(HeartRateRecord::class)))
        val records = mutableListOf<HeartRateRecord>()
        var page: String? = null
        do {
            val response = client.readRecords(
                ReadRecordsRequest(
                    HeartRateRecord::class,
                    TimeRangeFilter.after(Instant.now().minus(Duration.ofDays(1))),
                    pageToken = page,
                ),
            )
            records += response.records
            page = response.pageToken
        } while (!page.isNullOrEmpty())
        emitPast(records, token)
    }

    /** The token is only saved once the server has the readings, so a crash loses nothing. */
    private suspend fun FlowCollector<SourceEvent>.emitPast(records: List<HeartRateRecord>, token: String) {
        val samples = records
            .flatMap { it.samples }
            .map { Sample(it.time.toEpochMilli(), it.beatsPerMinute.toInt()) }
            .sortedBy { it.timeMs }
        emit(SourceEvent.Past(samples) { preferences.edit().putString("token", token).apply() })
    }

    companion object {
        private const val POLL_MS = 30_000L
        val READ_HEART_RATE = HealthPermission.getReadPermission(HeartRateRecord::class)
        const val READ_IN_BACKGROUND = HealthPermission.PERMISSION_READ_HEALTH_DATA_IN_BACKGROUND
    }
}
