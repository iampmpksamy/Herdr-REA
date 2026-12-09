package com.optermix.app.core

import com.google.crypto.tink.subtle.Ed25519Sign
import com.sun.net.httpserver.HttpServer
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.InetSocketAddress

/**
 * TM-37: before any stream the app asks the Hub to prove the key pinned at pairing. A real HTTP
 * server on loopback plays the Hub, and an impostor that knows everything public about it.
 */
class ProofTest {
    private val hubId = "hb_0123456789abcdefghjkmnpqrs"
    private val deviceId = "dv_0123456789abcdefghjkmnpqrs"
    private val hub = Ed25519Sign.KeyPair.newKeyPair()
    private val hubPub = B64u.encode(hub.publicKey)
    private var server: HttpServer? = null
    private var hellos = 0

    /** A server that shows `shown` as its key and signs hello answers with `signer`. */
    private fun serve(shown: ByteArray, signer: Ed25519Sign.KeyPair, replay: JSONObject? = null): String {
        val s = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        fun answer(x: com.sun.net.httpserver.HttpExchange, body: JSONObject) {
            val bytes = body.toString().toByteArray()
            x.responseHeaders.add("content-type", "application/json")
            x.sendResponseHeaders(200, bytes.size.toLong())
            x.responseBody.use { it.write(bytes) }
        }
        s.createContext("/api/v2/hub") { x ->
            answer(x, JSONObject().put("hub_id", hubId).put("name", "Home Hub").put("version", "0.10.0").put("hub_pubkey", B64u.encode(shown)).put("hub_fpr", Fingerprint.of(shown)).put("mobile_enabled", true).put("server_time_ms", System.currentTimeMillis()))
        }
        s.createContext("/api/v2/mobile/hello") { x ->
            hellos++
            val nonce = JSONObject(x.requestBody.readBytes().toString(Charsets.UTF_8)).getString("nonce")
            val ts = System.currentTimeMillis()
            val sig = B64u.encode(Ed25519Sign(signer.privateKey).sign(Signed.hello(hubId, deviceId, nonce, ts).toByteArray()))
            answer(x, replay ?: JSONObject().put("hub_id", hubId).put("device_id", deviceId).put("ts", ts).put("hub_name", "Home Hub").put("device_name", "Tab").put("expires_at", 5L).put("hub_sig", sig))
        }
        s.start()
        server = s
        return "http://127.0.0.1:${s.address.port}"
    }

    @After
    fun stop() {
        server?.stop(0)
    }

    private fun proves(url: String) = HubClient(url).proves({ "device-signature" }, hubId, hubPub, deviceId)

    @Test
    fun theHubThatHoldsThePinnedKeyIsBelieved() {
        assertTrue(proves(serve(hub.publicKey, hub)))
        assertEquals(1, hellos)
    }

    @Test
    fun anImpostorThatShowsTheHubsPublicKeyButCannotSignIsNot() {
        // It answers the public identity exactly as the Hub does, and signs with its own key.
        assertFalse(proves(serve(hub.publicKey, Ed25519Sign.KeyPair.newKeyPair())))
        assertEquals(1, hellos)
    }

    @Test
    fun aRecordedAnswerOfTheRealHubIsNot() {
        // What the real Hub once signed for another nonce is replayed.
        val ts = System.currentTimeMillis()
        val old = JSONObject().put("hub_id", hubId).put("device_id", deviceId).put("ts", ts).put("hub_name", "Home Hub").put("device_name", "Tab").put("expires_at", 5L)
            .put("hub_sig", B64u.encode(Ed25519Sign(hub.privateKey).sign(Signed.hello(hubId, deviceId, newNonce(), ts).toByteArray())))
        assertFalse(proves(serve(hub.publicKey, hub, replay = old)))
    }

    @Test
    fun aHubThatShowsAnotherKeyIsRefusedBeforeAnythingSignedIsSent() {
        val other = Ed25519Sign.KeyPair.newKeyPair()
        assertFalse(proves(serve(other.publicKey, other)))
        assertEquals("no signed request reaches a Hub that shows another key", 0, hellos)
    }
}
