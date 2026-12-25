package io.github.befaci03.hrmonitor.mobile

/** One notification of the Bluetooth Heart Rate Measurement characteristic (0x2A37). */
data class HeartRateMeasurement(
    val bpm: Int,
    val hasContact: Boolean,
    /** Milliseconds between the latest beats. Empty for sensors that do not tell. */
    val beats: List<Int> = emptyList(),
) {
    companion object {
        private const val WIDE_VALUE = 0x01
        private const val CONTACT_DETECTED = 0x02
        private const val CONTACT_SUPPORTED = 0x04
        private const val HAS_ENERGY = 0x08
        private const val HAS_BEATS = 0x10

        fun parse(bytes: ByteArray): HeartRateMeasurement? {
            val flags = bytes.getOrNull(0)?.toInt() ?: return null
            val low = bytes.getOrNull(1)?.toUByte()?.toInt() ?: return null
            val bpm = if (flags and WIDE_VALUE != 0) {
                val high = bytes.getOrNull(2)?.toUByte()?.toInt() ?: return null
                high * 256 + low
            } else {
                low
            }
            // Sensors without contact detection leave both bits at zero. Trust those.
            val hasContact = flags and CONTACT_SUPPORTED == 0 || flags and CONTACT_DETECTED != 0
            var at = 2
            if (flags and WIDE_VALUE != 0) at += 1
            if (flags and HAS_ENERGY != 0) at += 2
            val beats = mutableListOf<Int>()
            while (flags and HAS_BEATS != 0 && at + 1 < bytes.size) {
                // In units of 1/1024 of a second.
                beats += (bytes[at].toUByte().toInt() + bytes[at + 1].toUByte().toInt() * 256) * 1000 / 1024
                at += 2
            }
            return HeartRateMeasurement(bpm, hasContact, beats)
        }
    }
}
