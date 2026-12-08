package com.optermix.app

import org.junit.Assert.assertEquals
import org.junit.Test

class FingerprintTest {
    @Test
    fun groupsTheFirstEightBytesOfSha256() {
        // SHA-256("abc") = BA7816BF 8F01CFEA ...
        assertEquals("BA78-16BF-8F01-CFEA", Fingerprint.of("abc".toByteArray()))
    }
}
