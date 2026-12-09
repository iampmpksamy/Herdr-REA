package com.optermix.app.core

import com.google.crypto.tink.subtle.Ed25519Sign
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.security.KeyPairGenerator
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec

/** The app's half of rea-mobile.v1 against what the Hub's Rust code signs and checks. */
class WireTest {
    private fun unhex(s: String) = s.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    /** The same strings as `signed_strings_are_exact` in protocol/rea-protocol/src/auth_mobile.rs. */
    @Test
    fun signedStringsAreTheHubs() {
        assertEquals("rea-mobile-pair.v1\nhb_x\nab12\nn\n7\npk", Signed.pair("hb_x", "ab12", "n", 7, "pk"))
        assertEquals("rea-mobile-pair-poll.v1\nhb_x\npr_r\n8", Signed.pairPoll("hb_x", "pr_r", 8))
        assertEquals("rea-mobile-req.v1\nhb_x\ndv_y\nGET\n/api/v2/machines?x=1\ne3b0\n9\nn", Signed.request("hb_x", "dv_y", "GET", "/api/v2/machines?x=1", "e3b0", 9, "n"))
        assertEquals("rea-mobile-self-revoke.v1\nhb_x\ndv_y\n10", Signed.selfRevoke("hb_x", "dv_y", 10))
        assertEquals("rea-mobile-pair-approved.v1\nhb_x\npr_r\npk\ndv_y", Signed.pairApproved("hb_x", "pr_r", "pk", "dv_y"))
        assertEquals("rea-mobile-pair-final.v1\nhb_x\npr_r\npk\ndenied", Signed.pairFinal("hb_x", "pr_r", "pk", "denied"))
        assertEquals("rea-mobile-hello.v1\nhb_x\ndv_y\nn\n11", Signed.hello("hb_x", "dv_y", "n", 11))
        assertEquals("Rea-Mobile v=1,device=dv_y,ts=9,nonce=n,sig=s", Signed.credential("dv_y", 9, "n", "s"))
    }

    @Test
    fun fingerprintCodeAndIds() {
        // SHA-256("abc") = BA7816BF 8F01CFEA ...
        assertEquals("BA78-16BF-8F01-CFEA", Fingerprint.of("abc".toByteArray()))
        assertEquals("BA7816BF8F01CFEA".toList(), Fingerprint.cells("BA78-16BF-8F01-CFEA"))
        assertTrue(Fingerprint.cells("BA78-16BF-8F01").isEmpty() && Fingerprint.cells("ZZZZ-16BF-8F01-CFEA").isEmpty())
        // As ids::normalize_pairing_code: case, dashes, spaces, I/L as 1, O as 0.
        assertEquals("K7QP2M9XRD", PairingCode.normalize("k7qp2-m9xrd"))
        assertEquals("1100ABCDEF", PairingCode.normalize(" il oO-abcdef "))
        for (bad in listOf("", "K7QP2-M9XR", "K7QP2-M9XRDD", "K7QP2-M9XR!", "K7QP2-M9XRU")) assertNull(bad, PairingCode.normalize(bad))
        assertEquals(hex(sha256("K7QP2M9XRD".toByteArray())), PairingCode.hash("K7QP2M9XRD"))
        assertTrue(Ids.isHub("hb_0123456789abcdefghjkmnpqrs") && Ids.isDevice("dv_0123456789abcdefghjkmnpqrs") && Ids.isRequest("pr_0123456789abcdefghjkmnpqrs"))
        assertFalse(Ids.isHub("hb_0123456789abcdefghjkmnpqr") || Ids.isHub("dv_0123456789abcdefghjkmnpqrs") || Ids.isDevice("dv_0123456789abcdefghjkmnpqrl") || Ids.isDevice("dv_0123456789ABCDEFGHJKMNPQRS"))
        assertEquals(43, newNonce().length)
        assertEquals(32, B64u.decode(newNonce())!!.size)
        assertNull(B64u.decode("a b"))
        assertNull(B64u.decode("ab=="))
    }

    /** What Android Keystore returns (DER) becomes the wire's 64 bytes; the point is 65 bytes. */
    @Test
    fun ecdsaEncodings() {
        val pair = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp256r1")) }.generateKeyPair()
        val public = pair.public as ECPublicKey
        val point = Ecdsa.point(public.w.affineX, public.w.affineY)
        assertEquals(65, point.size)
        assertEquals(4, point[0].toInt())
        repeat(200) { i ->
            val msg = "message $i".toByteArray()
            val der = Signature.getInstance("SHA256withECDSA").run { initSign(pair.private); update(msg); sign() }
            val raw = Ecdsa.derToRaw(der)
            assertEquals(64, raw.size)
            // r || s in the JDK's own fixed-size format verifies: the conversion kept both numbers.
            assertTrue(Signature.getInstance("SHA256withECDSAinP1363Format").run { initVerify(pair.public); update(msg); verify(raw) })
        }
        // RFC 6979 A.2.5 (P-256, SHA-256, "sample"): r and s with their high bits set need a leading zero in DER.
        val r = unhex("efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716")
        val s = unhex("f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8")
        val der = byteArrayOf(0x30, 70, 0x02, 33, 0) + r + byteArrayOf(0x02, 33, 0) + s
        assertEquals(hex(r + s), hex(Ecdsa.derToRaw(der)))
        // A short r (leading zero bytes dropped by DER) is padded back to 32 bytes.
        val short = byteArrayOf(0x30, 38, 0x02, 2, 0x01, 0x02, 0x02, 32) + s.copyOf(32).also { it[0] = 0x7f }
        assertEquals(hex(ByteArray(30) + byteArrayOf(1, 2)), hex(Ecdsa.derToRaw(short).copyOf(32)))
        for (bad in listOf(byteArrayOf(), der.copyOf(der.size - 1), der + 0, byteArrayOf(0x31) + der.drop(1), byteArrayOf(0x30, 6, 0x02, 1, 0, 0x02, 1, 1), byteArrayOf(0x30, 6, 0x02, 1, 0x80.toByte(), 0x02, 1, 1))) {
            assertThrows(IllegalArgumentException::class.java) { Ecdsa.derToRaw(bad) }
        }
    }

    @Test
    fun hubAddresses() {
        assertEquals("https://hub.example.com", HubUrl.parse(" Hub.Example.com/ ", false))
        assertEquals("https://hub.example.com:8443", HubUrl.parse("https://hub.example.com:8443", false))
        assertEquals("http://127.0.0.1:18960", HubUrl.parse("http://127.0.0.1:18960", true))
        assertNull("http only in debug builds", HubUrl.parse("http://127.0.0.1:18960", false))
        for (bad in listOf("", "hub example.com", "https://hub.example.com/path", "https://user@hub.example.com", "ftp://hub.example.com", "https://hub..example.com", "https://hub.example.com:99999", "https://hub.example.com?x=1")) {
            assertNull(bad, HubUrl.parse(bad, true))
        }
    }

    /** RFC 8032 section 7.1, TEST 1: Tink verifies what the Hub's ed25519-dalek signs. */
    @Test
    fun hubSignaturesAreEd25519() {
        val pub = B64u.encode(unhex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"))
        val sig = B64u.encode(unhex("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"))
        assertTrue(hubSigned(pub, "", sig))
        assertFalse(hubSigned(pub, "x", sig))
        assertFalse(hubSigned(pub, "", null) || hubSigned(pub, "", "AAAA") || hubSigned("AAAA", "", sig))
    }

    /** A poll answer or a hello counts only when the pinned Hub signed exactly it. */
    @Test
    fun answersAreBelievedOnlyWhenThePinnedHubSignedThem() {
        val hub = Ed25519Sign.KeyPair.newKeyPair()
        val other = Ed25519Sign.KeyPair.newKeyPair()
        val hubPub = B64u.encode(hub.publicKey)
        fun sign(by: Ed25519Sign.KeyPair, msg: String) = B64u.encode(Ed25519Sign(by.privateKey).sign(msg.toByteArray()))
        val (hubId, req, dev, devPub) = listOf("hb_0123456789abcdefghjkmnpqrs", "pr_0123456789abcdefghjkmnpqrs", "dv_0123456789abcdefghjkmnpqrs", "device-public-key")
        fun approved(sig: String?, device: String = dev) = JSONObject().put("state", "approved").put("device_id", device).put("expires_at", 9L).also { if (sig != null) it.put("hub_sig", sig) }

        assertEquals(PollOutcome.Pending, PairLogic.pollOutcome(JSONObject().put("state", "pending"), hubId, hubPub, req, devPub))
        val good = sign(hub, Signed.pairApproved(hubId, req, devPub, dev))
        assertEquals(PollOutcome.Approved(dev, 9), PairLogic.pollOutcome(approved(good), hubId, hubPub, req, devPub))
        // Unsigned, signed by another key, for another device id, request or device key: not believed.
        assertEquals(PollOutcome.Unverified, PairLogic.pollOutcome(approved(null), hubId, hubPub, req, devPub))
        assertEquals(PollOutcome.Unverified, PairLogic.pollOutcome(approved(sign(other, Signed.pairApproved(hubId, req, devPub, dev))), hubId, hubPub, req, devPub))
        assertEquals(PollOutcome.Unverified, PairLogic.pollOutcome(approved(good, "dv_zzzzzzzzzzzzzzzzzzzzzzzzzz"), hubId, hubPub, req, devPub))
        assertEquals(PollOutcome.Unverified, PairLogic.pollOutcome(approved(good), hubId, hubPub, "pr_zzzzzzzzzzzzzzzzzzzzzzzzzz", devPub))
        assertEquals(PollOutcome.Unverified, PairLogic.pollOutcome(approved(good), hubId, hubPub, req, "another-key"))
        // A final state, with its reason; a signature for another state does not move.
        val denied = JSONObject().put("state", "denied").put("reason", "owner").put("hub_sig", sign(hub, Signed.pairFinal(hubId, req, devPub, "denied")))
        assertEquals(PollOutcome.Ended("denied", "owner"), PairLogic.pollOutcome(denied, hubId, hubPub, req, devPub))
        assertEquals(PollOutcome.Unverified, PairLogic.pollOutcome(JSONObject(denied.toString()).put("state", "expired"), hubId, hubPub, req, devPub))
        assertEquals(PollOutcome.Unverified, PairLogic.pollOutcome(JSONObject().put("state", "weird"), hubId, hubPub, req, devPub))

        // hello: this Hub, this device, the nonce just sent, a time near the Hub's.
        val now = 1_800_000_000_000L
        val nonce = newNonce()
        fun hello(by: Ed25519Sign.KeyPair, n: String = nonce, ts: Long = now) = JSONObject().put("hub_id", hubId).put("device_id", dev).put("ts", ts)
            .put("hub_name", "Home Hub").put("device_name", "Tab").put("expires_at", 5L).put("hub_sig", sign(by, Signed.hello(hubId, dev, n, ts)))
        assertEquals(HelloOutcome.Verified("Home Hub", "Tab", 5), PairLogic.helloOutcome(hello(hub), hubId, hubPub, dev, nonce, now + 1_000))
        assertEquals("another Hub's key", HelloOutcome.NotMyHub, PairLogic.helloOutcome(hello(other), hubId, hubPub, dev, nonce, now))
        assertEquals("a recorded answer", HelloOutcome.NotMyHub, PairLogic.helloOutcome(hello(hub, newNonce()), hubId, hubPub, dev, nonce, now))
        assertEquals("an old answer", HelloOutcome.NotMyHub, PairLogic.helloOutcome(hello(hub, ts = now - 121_000), hubId, hubPub, dev, nonce, now))
        assertEquals("another device", HelloOutcome.NotMyHub, PairLogic.helloOutcome(hello(hub), hubId, hubPub, "dv_zzzzzzzzzzzzzzzzzzzzzzzzzz", nonce, now))
    }

    @Test
    fun errorsReadAsSentences() {
        fun text(code: String, status: Int = 400, pairing: Boolean = true) = PairLogic.errorText(HubError(status, code, "", null), pairing)
        assertTrue(text("bad_code").startsWith("Wrong pairing code"))
        assertTrue(text("not_found", 404).contains("No pairing window is open"))
        assertTrue(text("revoked", 403, false).contains("removed from the Hub"))
        assertTrue(text("mobile_disabled", 403).contains("turned off"))
        assertEquals("The Hub answered 500 (internal).", text("internal", 500))
        assertTrue(PairLogic.errorText(java.net.ConnectException("x"), true).startsWith("Could not reach the Hub"))
        // A key-store failure or anything unexpected is a sentence, never a raw exception text.
        assertEquals("This device's key store refused to make or use the key (KeyStoreException).", PairLogic.errorText(java.security.KeyStoreException("User not authenticated"), true))
        assertEquals("Something went wrong (IllegalStateException).", PairLogic.errorText(IllegalStateException("internal detail"), true))
        assertTrue(PairLogic.endedText("denied", "window_closed").contains("pairing window was closed"))
        assertTrue(PairLogic.endedText("expired", null).contains("ran out"))
    }
}
