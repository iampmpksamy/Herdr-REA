package com.optermix.app

import android.app.Application
import android.os.Build
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.optermix.app.core.HelloOutcome
import com.optermix.app.core.HubClient
import com.optermix.app.core.HubError
import com.optermix.app.core.HubUrl
import com.optermix.app.core.PairLogic
import com.optermix.app.core.PairingCode
import com.optermix.app.core.PollOutcome
import com.optermix.app.core.Signed
import com.optermix.app.core.newNonce
import com.optermix.app.device.DeviceKey
import com.optermix.app.device.HubStore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** What the app shows: connect to a Hub, wait for the owner, or paired. */
sealed interface PairState {
    /** Not paired. `error` is why the last attempt ended; `busy` while a request is out. */
    data class Setup(val error: String? = null, val busy: Boolean = false) : PairState

    /** The request is with the owner: both screens show `fingerprint`. */
    data class Waiting(val hubName: String, val fingerprint: String, val expiresAt: Long) : PairState

    /** Paired. `status` is the last check of the connection; `canForgetOnly` when the Hub refuses this device for good. */
    data class Paired(val hubName: String, val hubUrl: String, val hubFingerprint: String, val deviceName: String, val status: Status, val busy: Boolean = false) : PairState
}

/** The paired screen's connection line. */
sealed interface Status {
    data object Unchecked : Status

    data object Checking : Status

    data object Connected : Status

    /** The Hub's answer was not signed by the key pinned at pairing: nothing is sent to it. */
    data object NotMyHub : Status

    data class Problem(val text: String) : Status
}

/**
 * Pairing with a Hub (S5, ADR-21): the request with the owner's code, the wait for the approval
 * (checked against the Hub key pinned in the first answer), the connection check that makes the
 * Hub prove that key again, and "Forget this Hub". All Hub calls run off the main thread.
 */
class PairViewModel(app: Application) : AndroidViewModel(app) {
    private val store = HubStore(app)
    private val _state = MutableStateFlow<PairState>(PairState.Setup())
    val state: StateFlow<PairState> = _state
    private var polling: Job? = null

    /** The name this device suggests for itself. */
    val defaultName: String = listOf(Build.MANUFACTURER.replaceFirstChar { it.uppercase() }, Build.MODEL).filter { it.isNotBlank() }.joinToString(" ").take(64)

    init {
        val paired = store.paired()
        val pending = store.pending()
        when {
            paired != null && DeviceKey.load() != null -> {
                _state.value = pairedState(paired.hub, Status.Unchecked)
                check()
            }
            pending != null && DeviceKey.load() != null && pending.expiresAt > System.currentTimeMillis() -> resume(pending)
            else -> forgetLocally(null)
        }
    }

    private fun pairedState(hub: HubStore.Hub, status: Status, busy: Boolean = false) =
        PairState.Paired(hub.hubName.ifEmpty { "OpTermix Hub" }, hub.url, com.optermix.app.core.Fingerprint.of(com.optermix.app.core.B64u.decode(hub.hubPubkey) ?: ByteArray(0)), hub.deviceName, status, busy)

    /** What a scanned QR code (or a pairing link another app handed over) said, until the form took it. */
    private val _scanned = MutableStateFlow<com.optermix.app.core.PairLink?>(null)
    val scanned: StateFlow<com.optermix.app.core.PairLink?> = _scanned

    /**
     * Takes the text of a QR code. It only fills the form (nothing is sent before the person
     * presses Pair). False when it is not a pairing code of a Hub, or this device is paired or
     * waiting already.
     */
    fun offer(text: String): Boolean {
        val s = _state.value
        if (s !is PairState.Setup || s.busy) return false
        _scanned.value = com.optermix.app.core.PairLink.parse(text, BuildConfig.DEBUG) ?: return false
        return true
    }

    /** The form took what was scanned. */
    fun taken() {
        _scanned.value = null
    }

    /**
     * Sends the pairing request. `allowCleartext` only in debug builds (a test Hub over http).
     * `hubFpr` is the fingerprint a QR code named for this address: the request goes only to a
     * Hub whose key has it.
     */
    fun pair(address: String, code: String, name: String, hubFpr: String? = null) {
        if ((_state.value as? PairState.Setup)?.busy == true) return
        val url = HubUrl.parse(address, BuildConfig.DEBUG)
        val normalized = PairingCode.normalize(code)
        val deviceName = name.trim().take(64).ifEmpty { defaultName }
        when {
            url == null -> return fail(if (address.trim().startsWith("http://")) "Use an https:// address: a Hub is reached over HTTPS." else "Type the Hub's address, like hub.example.com.")
            normalized == null -> return fail("The pairing code has 10 letters and digits, like K7QP2-M9XRD.")
        }
        _state.value = PairState.Setup(busy = true)
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    val client = HubClient(url!!)
                    val hub = client.identity()
                    // The QR code named the Hub's key: an address that answers with another key gets nothing.
                    if (hubFpr != null && com.optermix.app.core.Fingerprint.of(com.optermix.app.core.B64u.decode(hub.hubPubkey) ?: ByteArray(0)) != hubFpr) throw HubError(200, "other_hub", "", null)
                    if (!hub.mobileEnabled) throw HubError(403, "mobile_disabled", "", null)
                    if (!hub.pairingOpen) throw HubError(404, "not_found", "", null)
                    val key = DeviceKey.create()
                    val nonce = newNonce()
                    val ts = client.now()
                    val body = JSONObject()
                        .put("code", normalized).put("pubkey", key.publicB64u).put("nonce", nonce).put("ts", ts)
                        .put("name", deviceName).put("form", form()).put("os", "android").put("os_version", Build.VERSION.RELEASE.take(64))
                        .put("model", Build.MODEL.take(64).ifBlank { "Android" }).put("app_version", BuildConfig.VERSION_NAME).put("key_store", key.keyStore)
                        .put("sig", key.sign(Signed.pair(hub.hubId, PairingCode.hash(normalized!!), nonce, ts, key.publicB64u)))
                    val created = client.pair(body)
                    // The answer must be about this key and the Hub just asked.
                    if (created.optString("fingerprint") != key.fingerprint || created.optString("hub_id") != hub.hubId || created.optString("hub_pubkey") != hub.hubPubkey) {
                        throw HubError(200, "bad_identity", "", created)
                    }
                    val pending = HubStore.Pending(HubStore.Hub(url, hub.hubId, hub.hubPubkey, hub.name, deviceName), created.getString("request_id"), System.currentTimeMillis() + (created.optLong("expires_at", 0) - client.now()).coerceIn(0, 15 * 60_000))
                    store.savePending(pending)
                    pending to client
                }
            }.onSuccess { (pending, client) -> wait(pending, client) }.onFailure { e ->
                DeviceKey.delete()
                store.clear()
                fail(if (e is DeviceKey.SoftwareKeyException) "This device cannot keep a key in secure hardware, so it cannot pair." else PairLogic.errorText(e, pairing = true))
            }
        }
    }

    private fun form(): String = if (getApplication<Application>().resources.configuration.smallestScreenWidthDp >= 600) "tablet" else "phone"

    private fun fail(text: String) {
        _state.value = PairState.Setup(error = text)
    }

    private fun resume(pending: HubStore.Pending) = wait(pending, HubClient(pending.hub.url))

    /** Shows the fingerprint and polls every 3 s until the owner decides or the request runs out. */
    private fun wait(pending: HubStore.Pending, client: HubClient) {
        val key = DeviceKey.load() ?: return forgetLocally("The key of this request is gone. Pair again.")
        _state.value = PairState.Waiting(pending.hub.hubName.ifEmpty { "OpTermix Hub" }, key.fingerprint, pending.expiresAt)
        polling?.cancel()
        polling = viewModelScope.launch {
            while (true) {
                delay(POLL_MS)
                if (System.currentTimeMillis() > pending.expiresAt + PairLogic.SKEW_MS) return@launch forgetLocally(PairLogic.endedText("expired", null))
                val answer = runCatching { withContext(Dispatchers.IO) { client.poll(key::sign, pending.hub.hubId, pending.requestId) } }
                    .recoverCatching { e -> (e as? HubError)?.takeIf { it.status == 410 }?.body ?: throw e }
                val json = answer.getOrElse { e ->
                    // A poll sent too soon or twice, or a network blip: try again at the next tick.
                    if (e is HubError && e.code !in setOf("rate_limited", "replayed")) return@launch forgetLocally(PairLogic.errorText(e, pairing = false))
                    continue
                }
                when (val o = PairLogic.pollOutcome(json, pending.hub.hubId, pending.hub.hubPubkey, pending.requestId, key.publicB64u)) {
                    PollOutcome.Pending -> {}
                    is PollOutcome.Approved -> {
                        store.savePaired(o.deviceId)
                        _state.value = pairedState(pending.hub, Status.Unchecked)
                        return@launch check()
                    }
                    is PollOutcome.Ended -> return@launch forgetLocally(PairLogic.endedText(o.state, o.reason))
                    PollOutcome.Unverified -> return@launch forgetLocally("The Hub's answer was not signed by the Hub this request went to. Nothing was paired.")
                }
            }
        }
    }

    /** Gives up a waiting request (the Hub lets it run out; nothing was paired). */
    fun cancel() = forgetLocally(null)

    /** Makes the Hub prove its pinned key over a fresh nonce, and reads this device's standing. */
    fun check() {
        val paired = store.paired() ?: return
        val key = DeviceKey.load() ?: return forgetLocally("This device's key is gone. Pair again.")
        _state.value = pairedState(paired.hub, Status.Checking)
        viewModelScope.launch {
            val status = runCatching {
                withContext(Dispatchers.IO) {
                    val client = HubClient(paired.hub.url)
                    // The Hub's time first (public), so a wrong clock here does not fail the signature's time check.
                    val id = client.identity()
                    if (id.hubId != paired.hub.hubId || id.hubPubkey != paired.hub.hubPubkey) return@withContext Status.NotMyHub
                    val nonce = newNonce()
                    when (val o = PairLogic.helloOutcome(client.hello(key::sign, paired.hub.hubId, paired.deviceId, nonce), paired.hub.hubId, paired.hub.hubPubkey, paired.deviceId, nonce, client.now())) {
                        is HelloOutcome.Verified -> {
                            if (o.hubName.isNotEmpty() && o.hubName != paired.hub.hubName) store.saveHubName(o.hubName)
                            Status.Connected
                        }
                        HelloOutcome.NotMyHub -> Status.NotMyHub
                    }
                }
            }.getOrElse { Status.Problem(PairLogic.errorText(it, pairing = false)) }
            (store.paired() ?: return@launch).let { _state.value = pairedState(it.hub, status) }
        }
    }

    /** "Forget this Hub": tells the Hub (a signed self-revoke, best effort), then deletes the key and what was stored. */
    fun forget() {
        val paired = store.paired() ?: return forgetLocally(null)
        _state.value = pairedState(paired.hub, Status.Checking, busy = true)
        viewModelScope.launch {
            val key = DeviceKey.load()
            if (key != null) {
                runCatching {
                    withContext(Dispatchers.IO) {
                        val client = HubClient(paired.hub.url)
                        runCatching { client.identity() }
                        client.selfRevoke(key::sign, paired.hub.hubId, paired.deviceId)
                    }
                }
            }
            forgetLocally(null)
        }
    }

    private fun forgetLocally(message: String?) {
        polling?.cancel()
        DeviceKey.delete()
        store.clear()
        _state.value = PairState.Setup(error = message)
    }

    private companion object {
        /** `limits::PAIRING_POLL_MS`. */
        const val POLL_MS = 3_000L
    }
}
