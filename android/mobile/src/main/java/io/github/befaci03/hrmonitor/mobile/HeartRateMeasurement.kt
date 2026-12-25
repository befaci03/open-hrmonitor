package io.github.befaci03.hrmonitor.mobile

/** One notification of the Bluetooth Heart Rate Measurement characteristic (0x2A37). */
data class HeartRateMeasurement(val bpm: Int, val hasContact: Boolean) {
    companion object {
        private const val WIDE_VALUE = 0x01
        private const val CONTACT_DETECTED = 0x02
        private const val CONTACT_SUPPORTED = 0x04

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
            return HeartRateMeasurement(bpm, hasContact)
        }
    }
}
