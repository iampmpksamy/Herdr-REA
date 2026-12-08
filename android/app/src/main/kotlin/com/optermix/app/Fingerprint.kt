package com.optermix.app

import java.security.MessageDigest

/** A short key fingerprint for people to compare: the first 8 bytes of SHA-256, as XXXX-XXXX-XXXX-XXXX. */
object Fingerprint {
    fun of(publicKey: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(publicKey).take(8)
            .joinToString("") { "%02X".format(it) }
            .chunked(4).joinToString("-")
}
