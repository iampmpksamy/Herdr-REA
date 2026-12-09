package com.optermix.app.core

import java.math.BigInteger
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64

/**
 * The parts of `rea-mobile.v1` a phone needs (docs/DEVICE-PAIRING.md section 11, ADR-21), in plain
 * Kotlin so they are tested on the JVM against the strings the Hub's Rust code signs and checks
 * (protocol/rea-protocol/src/auth_mobile.rs). Nothing here touches Android or the network.
 */
object B64u {
    fun encode(bytes: ByteArray): String = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)

    /** Strict: base64url without padding; null for anything else. */
    fun decode(text: String): ByteArray? =
        if (text.any { !(it.isLetterOrDigit() && it.code < 128) && it != '-' && it != '_' }) null
        else runCatching { Base64.getUrlDecoder().decode(text) }.getOrNull()
}

fun sha256(bytes: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(bytes)

fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

/** 32 random bytes, b64u: a request or pairing nonce. */
fun newNonce(): String = B64u.encode(ByteArray(32).also { SecureRandom().nextBytes(it) })

/** fpr(key): the first 8 bytes of SHA-256(key) as `XXXX-XXXX-XXXX-XXXX`, what both screens show. */
object Fingerprint {
    fun of(key: ByteArray): String = sha256(key).take(8).joinToString("") { "%02X".format(it) }.chunked(4).joinToString("-")

    /** The 16 characters of a fingerprint for the 4x4 grid; empty when it is not one. */
    fun cells(fingerprint: String): List<Char> = fingerprint.filter { it != '-' }.uppercase().let { c ->
        if (c.length == 16 && c.all { it in "0123456789ABCDEF" }) c.toList() else emptyList()
    }
}

/** The owner's 10-character pairing code. */
object PairingCode {
    private const val CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"

    /** Upper-cased, '-' and spaces removed, I and L read as 1, O as 0; null unless 10 characters remain. */
    fun normalize(code: String): String? {
        val out = StringBuilder()
        for (ch in code) {
            val c = when (val u = ch.uppercaseChar()) {
                '-', ' ' -> continue
                'I', 'L' -> '1'
                'O' -> '0'
                else -> u
            }
            if (c !in CROCKFORD) return null
            out.append(c)
        }
        return if (out.length == 10) out.toString() else null
    }

    /** hex(SHA-256(normalized code)): what the pairing request signs. */
    fun hash(normalized: String): String = hex(sha256(normalized.toByteArray()))
}

/** Hub, device and pairing-request ids: a prefix and 26 lowercase Crockford characters. */
object Ids {
    private val BODY = Regex("[0-9a-hjkmnp-tv-z]{26}")

    fun isHub(s: String) = s.startsWith("hb_") && BODY.matches(s.drop(3))

    fun isDevice(s: String) = s.startsWith("dv_") && BODY.matches(s.drop(3))

    fun isRequest(s: String) = s.startsWith("pr_") && BODY.matches(s.drop(3))
}

/** The exact signed strings: parts joined with a line feed. */
object Signed {
    fun pair(hubId: String, codeHashHex: String, nonce: String, ts: Long, pubkey: String) =
        listOf("rea-mobile-pair.v1", hubId, codeHashHex, nonce, ts.toString(), pubkey).joinToString("\n")

    fun pairPoll(hubId: String, requestId: String, ts: Long) =
        listOf("rea-mobile-pair-poll.v1", hubId, requestId, ts.toString()).joinToString("\n")

    /** `target` is the path and query exactly as sent; `bodySha256Hex` of the body as sent. */
    fun request(hubId: String, deviceId: String, method: String, target: String, bodySha256Hex: String, ts: Long, nonce: String) =
        listOf("rea-mobile-req.v1", hubId, deviceId, method, target, bodySha256Hex, ts.toString(), nonce).joinToString("\n")

    fun selfRevoke(hubId: String, deviceId: String, ts: Long) =
        listOf("rea-mobile-self-revoke.v1", hubId, deviceId, ts.toString()).joinToString("\n")

    /** Signed by the Hub (Ed25519): an approval, bound to this request, key and device id. */
    fun pairApproved(hubId: String, requestId: String, devicePubkey: String, deviceId: String) =
        listOf("rea-mobile-pair-approved.v1", hubId, requestId, devicePubkey, deviceId).joinToString("\n")

    /** Signed by the Hub: a final answer (`denied`, `expired`, `claimed`). */
    fun pairFinal(hubId: String, requestId: String, devicePubkey: String, state: String) =
        listOf("rea-mobile-pair-final.v1", hubId, requestId, devicePubkey, state).joinToString("\n")

    /** Signed by the Hub over this device's fresh nonce: proof it holds the pinned key. */
    fun hello(hubId: String, deviceId: String, nonce: String, ts: Long) =
        listOf("rea-mobile-hello.v1", hubId, deviceId, nonce, ts.toString()).joinToString("\n")

    /** The `Authorization` value of one signed request. */
    fun credential(deviceId: String, ts: Long, nonce: String, sig: String) = "Rea-Mobile v=1,device=$deviceId,ts=$ts,nonce=$nonce,sig=$sig"
}

/** ECDSA P-256 encodings: the wire has the 65-byte point and the 64-byte `r || s`. */
object Ecdsa {
    /** `04 || X || Y`, each coordinate 32 bytes big-endian. */
    fun point(x: BigInteger, y: BigInteger): ByteArray = byteArrayOf(4) + fixed(x) + fixed(y)

    /**
     * A DER signature (`SEQUENCE { INTEGER r, INTEGER s }`, what `SHA256withECDSA` returns) as
     * `r || s`. Throws for anything that is not exactly that.
     */
    fun derToRaw(der: ByteArray): ByteArray {
        require(der.size in 8..72 && der[0] == 0x30.toByte() && (der[1].toInt() and 0xff) == der.size - 2) { "not a DER ECDSA signature" }
        var at = 2
        fun integer(): BigInteger {
            require(at + 2 <= der.size && der[at] == 0x02.toByte()) { "not a DER integer" }
            val len = der[at + 1].toInt() and 0xff
            require(len in 1..33 && at + 2 + len <= der.size) { "bad DER integer length" }
            val value = BigInteger(der.copyOfRange(at + 2, at + 2 + len))
            require(value.signum() > 0) { "r and s are positive" }
            at += 2 + len
            return value
        }
        val r = integer()
        val s = integer()
        require(at == der.size) { "trailing bytes" }
        return fixed(r) + fixed(s)
    }

    private fun fixed(n: BigInteger): ByteArray {
        val b = n.toByteArray().dropWhile { it == 0.toByte() }.toByteArray()
        require(b.size <= 32) { "more than 32 bytes" }
        return ByteArray(32 - b.size) + b
    }
}

/** The Hub address a person types. */
object HubUrl {
    /**
     * `https://host[:port]` without a path. A bare host gets `https://`. `http://` is refused
     * unless `allowCleartext` (debug builds, for a test Hub): a signed request hides no content.
     * Returns the normalized address, or null with nothing guessed.
     */
    fun parse(input: String, allowCleartext: Boolean): String? {
        var s = input.trim().trimEnd('/')
        if (s.isEmpty() || s.any { it.isWhitespace() }) return null
        if (!s.contains("://")) s = "https://$s"
        val m = Regex("^(https?)://([A-Za-z0-9.-]+|\\[[0-9A-Fa-f:]+])(:([0-9]{1,5}))?$").matchEntire(s) ?: return null
        val (scheme, host, _, port) = m.destructured
        if (scheme == "http" && !allowCleartext) return null
        if (host.startsWith(".") || host.endsWith(".") || host.contains("..")) return null
        if (port.isNotEmpty() && port.toInt() !in 1..65535) return null
        return s.lowercase()
    }
}
