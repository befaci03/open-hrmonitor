package io.github.befaci03.hrmonitor.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ServerAddressTest {
    private fun url(text: String) = ServerAddress.parse(text)?.webSocketUrl

    @Test
    fun `understands what people type`() {
        assertEquals("ws://192.168.1.4:7373/ws/device", url("192.168.1.4"))
        assertEquals("ws://192.168.1.4:8000/ws/device", url(" 192.168.1.4:8000/ "))
        assertEquals("ws://my-pc.local:7373/ws/device", url("http://my-pc.local"))
        assertEquals("wss://hr.example.com:443/ws/device", url("https://hr.example.com/"))
    }

    @Test
    fun `refuses nonsense`() {
        for (text in listOf("", "   ", "ftp://host", "http://", "a b")) assertNull(text, url(text))
    }

    @Test
    fun `survives being stored`() {
        for (text in listOf("10.0.0.2", "https://hr.example.com:8443")) {
            val address = ServerAddress.parse(text)!!
            assertEquals(address, ServerAddress.parse(address.toString()))
        }
    }
}
