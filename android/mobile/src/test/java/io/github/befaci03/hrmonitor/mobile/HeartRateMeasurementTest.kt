package io.github.befaci03.hrmonitor.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class HeartRateMeasurementTest {
    private fun parse(vararg bytes: Int) = HeartRateMeasurement.parse(ByteArray(bytes.size) { bytes[it].toByte() })

    @Test
    fun `reads narrow and wide values`() {
        assertEquals(HeartRateMeasurement(180, true), parse(0x00, 180))
        assertEquals(HeartRateMeasurement(300, true), parse(0x01, 0x2C, 0x01))
    }

    @Test
    fun `knows when the strap is off`() {
        assertEquals(false, parse(0x04, 70)?.hasContact)
        assertEquals(true, parse(0x06, 70)?.hasContact)
    }

    @Test
    fun `reads the time between beats, also behind other fields`() {
        assertEquals(listOf(1000, 500), parse(0x10, 60, 0x00, 0x04, 0x00, 0x02)?.beats)
        assertEquals(listOf(1000), parse(0x18, 60, 9, 9, 0x00, 0x04)?.beats)
        assertEquals(listOf(1000), parse(0x11, 60, 0, 0x00, 0x04)?.beats)
        assertEquals("half a value", emptyList<Int>(), parse(0x10, 60, 0x00)?.beats)
    }

    @Test
    fun `ignores broken packets`() {
        assertNull(parse())
        assertNull(parse(0x00))
        assertNull(parse(0x01, 0x2C))
    }
}
