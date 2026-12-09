package com.optermix.app.core

import com.google.crypto.tink.subtle.Ed25519Verify
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import java.io.IOException
import java.util.concurrent.TimeUnit

/** An answer of the Hub that is not a success: its HTTP status and `{error:{code, message}}`. */
class HubError(val status: Int, val code: String, message: String, val body: JSONObject?) : IOException(message)

/** `GET /api/v2/hub`, checked: a Hub id, a 32-byte key and that key's fingerprint. */
data class HubIdentity(val hubId: String, val name: String, val version: String, val hubPubkey: String, val hubFpr: String, val mobileEnabled: Boolean, val pairingOpen: Boolean, val serverTimeMs: Long)

/** What signs for this device: the Keystore key on a phone, a plain key in a JVM test. */
fun interface Signer {
    /** b64u of the 64-byte `r || s` signature of `message`. */
    fun sign(message: String): String
}

/**
 * The Hub's Ed25519 signature (b64u) of `message` by the key pinned at pairing. Android has no
 * Ed25519 before version 15, so Tink's implementation verifies it.
 */
fun hubSigned(hubPubkey: String, message: String, signature: String?): Boolean {
    val key = B64u.decode(hubPubkey)?.takeIf { it.size == 32 } ?: return false
    val sig = signature?.let { B64u.decode(it) }?.takeIf { it.size == 64 } ?: return false
    return runCatching { Ed25519Verify(key).verify(sig, message.toByteArray()) }.isSuccess
}

/**
 * The Hub's HTTP API as this app uses it (blocking calls: run them off the main thread).
 * `clock` gives the Hub's time, so a phone with a wrong clock still signs acceptable timestamps.
 */
class HubClient(private val baseUrl: String, private val http: OkHttpClient = defaultHttp()) {
    /** Hub time minus this device's time, learnt from the Hub's identity answer. */
    @Volatile
    var clockOffsetMs: Long = 0

    fun now(): Long = System.currentTimeMillis() + clockOffsetMs

    fun identity(): HubIdentity {
        val j = call("GET", "/api/v2/hub", null, null)
        val id = HubIdentity(
            hubId = j.getString("hub_id"),
            name = j.optString("name").take(64),
            version = j.optString("version").take(32),
            hubPubkey = j.getString("hub_pubkey"),
            hubFpr = j.getString("hub_fpr"),
            mobileEnabled = j.optBoolean("mobile_enabled", false),
            pairingOpen = j.optBoolean("pairing_open", false),
            serverTimeMs = j.optLong("server_time_ms", 0),
        )
        val key = B64u.decode(id.hubPubkey)
        if (!Ids.isHub(id.hubId) || key?.size != 32 || Fingerprint.of(key) != id.hubFpr) {
            throw HubError(200, "bad_identity", "This address did not answer like an OpTermix Hub", j)
        }
        if (id.serverTimeMs > 0) clockOffsetMs = id.serverTimeMs - System.currentTimeMillis()
        return id
    }

    /** `POST /api/v2/mobile/pairing/requests`: the signed request with the owner's code. */
    fun pair(body: JSONObject): JSONObject = call("POST", "/api/v2/mobile/pairing/requests", body.toString(), null)

    /** `POST .../poll`: 200 pending or approved; the final states come as [HubError] 410 with the answer in `body`. */
    fun poll(signer: Signer, hubId: String, requestId: String): JSONObject {
        val ts = now()
        val body = JSONObject().put("ts", ts).put("sig", signer.sign(Signed.pairPoll(hubId, requestId, ts)))
        return call("POST", "/api/v2/mobile/pairing/requests/$requestId/poll", body.toString(), null)
    }

    /** `POST /api/v2/mobile/hello` (signed): the Hub signs this device's fresh nonce. */
    fun hello(signer: Signer, hubId: String, deviceId: String, nonce: String): JSONObject {
        val body = JSONObject().put("nonce", nonce).toString()
        return call("POST", "/api/v2/mobile/hello", body, credential(signer, hubId, deviceId, "POST", "/api/v2/mobile/hello", body))
    }

    /**
     * Whether the Hub at this address is the one this device was paired with: it shows the same
     * id and key, and signs a nonce made now with that key (TM-37). Nothing of a stream is
     * believed, and nothing is typed, before this said yes. Throws when the Hub cannot be
     * reached or refuses this device ([HubError]).
     */
    fun proves(signer: Signer, hubId: String, hubPubkey: String, deviceId: String): Boolean {
        val id = identity()
        if (id.hubId != hubId || id.hubPubkey != hubPubkey) return false
        val nonce = newNonce()
        return PairLogic.helloOutcome(hello(signer, hubId, deviceId, nonce), hubId, hubPubkey, deviceId, nonce, now()) is HelloOutcome.Verified
    }

    /** `POST /api/v2/inbox/{id}/seen` (signed): marks a Needs You item seen. */
    fun inboxSeen(signer: Signer, hubId: String, deviceId: String, itemId: String): JSONObject {
        val target = "/api/v2/inbox/$itemId/seen"
        return call("POST", target, "{}", credential(signer, hubId, deviceId, "POST", target, "{}"))
    }

    /** `GET /api/v2/machines/{id}/workspace` (signed): a machine's layout document. Only read here, for the names of its spaces and tabs. */
    fun workspace(signer: Signer, hubId: String, deviceId: String, machineId: String): JSONObject {
        val target = "/api/v2/machines/$machineId/workspace"
        return call("GET", target, null, credential(signer, hubId, deviceId, "GET", target, ""), MAX_DOCUMENT)
    }

    /** `POST /api/v2/mobile/self/revoke` ("Forget this Hub"). */
    fun selfRevoke(signer: Signer, hubId: String, deviceId: String): JSONObject {
        val ts = now()
        val body = JSONObject().put("device_id", deviceId).put("ts", ts).put("sig", signer.sign(Signed.selfRevoke(hubId, deviceId, ts)))
        return call("POST", "/api/v2/mobile/self/revoke", body.toString(), null)
    }

    /** The `Authorization` value for one request: this method, target and body, once. */
    fun credential(signer: Signer, hubId: String, deviceId: String, method: String, target: String, body: String): String {
        val ts = now()
        val nonce = newNonce()
        val sig = signer.sign(Signed.request(hubId, deviceId, method, target, hex(sha256(body.toByteArray())), ts, nonce))
        return Signed.credential(deviceId, ts, nonce, sig)
    }

    /**
     * One signed WebSocket (`/api/v2/events`, `/api/v2/attach/...`): the upgrade request carries
     * the credential for exactly this target; nothing else authenticates the stream.
     */
    fun socket(signer: Signer, hubId: String, deviceId: String, target: String, protocol: String, listener: okhttp3.WebSocketListener): okhttp3.WebSocket {
        val request = Request.Builder().url(baseUrl + target)
            .header("Authorization", credential(signer, hubId, deviceId, "GET", target, ""))
            .header("Sec-WebSocket-Protocol", protocol)
            .build()
        return http.newWebSocket(request, listener)
    }

    private fun call(method: String, path: String, body: String?, authorization: String?, max: Int = MAX_ANSWER): JSONObject {
        val request = Request.Builder().url(baseUrl + path)
            .method(method, body?.toRequestBody(JSON))
            .apply { if (authorization != null) header("Authorization", authorization) }
            .build()
        http.newCall(request).execute().use { res ->
            val text = res.body.string().take(max)
            val json = runCatching { JSONObject(text) }.getOrNull()
            if (res.isSuccessful && json != null) return json
            val error = json?.optJSONObject("error")
            throw HubError(res.code, error?.optString("code").orEmpty().ifEmpty { "http_${res.code}" }, error?.optString("message").orEmpty(), json)
        }
    }

    companion object {
        private val JSON = "application/json".toMediaType()
        private const val MAX_ANSWER = 64 * 1024

        /** A layout document may be larger than other answers (a longer one is not read: no names then). */
        private const val MAX_DOCUMENT = 1024 * 1024

        /**
         * One HTTP client for the whole app: its requests share one small pool of connections
         * (each `HubClient` making its own left a spare connection open per request for minutes).
         * No cookies, no redirects followed (a signed request is for the address it was signed
         * for), short timeouts.
         */
        private val shared: OkHttpClient by lazy {
            OkHttpClient.Builder()
                .followRedirects(false).followSslRedirects(false)
                .connectTimeout(10, TimeUnit.SECONDS).readTimeout(15, TimeUnit.SECONDS).writeTimeout(15, TimeUnit.SECONDS)
                // Open sockets: a ping every 20 s finds a dead connection (the Hub pings too).
                .pingInterval(20, TimeUnit.SECONDS)
                // A request's connection is kept for the next one for a minute, one at most.
                .connectionPool(okhttp3.ConnectionPool(1, 60, TimeUnit.SECONDS))
                .build()
        }

        fun defaultHttp(): OkHttpClient = shared
    }
}
