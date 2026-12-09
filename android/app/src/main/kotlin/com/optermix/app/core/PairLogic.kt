package com.optermix.app.core

import org.json.JSONObject
import java.io.IOException
import kotlin.math.abs

/** What a pairing poll means, after the Hub's signature was checked against the pinned key. */
sealed interface PollOutcome {
    /** The owner has not decided yet. */
    data object Pending : PollOutcome

    /** Approved: this device is paired under `deviceId`. */
    data class Approved(val deviceId: String, val expiresAt: Long) : PollOutcome

    /** Over: `denied`, `expired` or `claimed`, signed by the Hub. */
    data class Ended(val state: String, val reason: String?) : PollOutcome

    /** An answer the pinned Hub did not sign: nothing in it is believed. */
    data object Unverified : PollOutcome
}

/** What `hello` showed. */
sealed interface HelloOutcome {
    data class Verified(val hubName: String, val deviceName: String, val expiresAt: Long) : HelloOutcome

    /** The answer is not signed by the Hub this device paired with (ADR-21, gate 6). */
    data object NotMyHub : HelloOutcome
}

object PairLogic {
    /** Hub and device clocks may differ by this much (`limits::AUTH_SKEW_MS`). */
    const val SKEW_MS = 120_000L

    /**
     * Reads a poll answer (a 200 body, or the body of a 410). Every answer but `pending` must
     * carry the Hub's signature over this Hub, this request, this device's key and (when
     * approved) the device id; otherwise it is [PollOutcome.Unverified].
     */
    fun pollOutcome(answer: JSONObject, hubId: String, hubPubkey: String, requestId: String, devicePubkey: String): PollOutcome {
        val sig = answer.optString("hub_sig").ifEmpty { null }
        return when (val state = answer.optString("state")) {
            "pending" -> PollOutcome.Pending
            "approved" -> {
                val deviceId = answer.optString("device_id")
                if (Ids.isDevice(deviceId) && hubSigned(hubPubkey, Signed.pairApproved(hubId, requestId, devicePubkey, deviceId), sig)) {
                    PollOutcome.Approved(deviceId, answer.optLong("expires_at", 0))
                } else {
                    PollOutcome.Unverified
                }
            }
            "denied", "expired", "claimed" ->
                if (hubSigned(hubPubkey, Signed.pairFinal(hubId, requestId, devicePubkey, state), sig)) {
                    PollOutcome.Ended(state, answer.optString("reason").ifEmpty { null })
                } else {
                    PollOutcome.Unverified
                }
            else -> PollOutcome.Unverified
        }
    }

    /**
     * Reads a `hello` answer: it must name this Hub and device and be signed by the pinned key
     * over the nonce this device just sent, with a time close to `hubNow`.
     */
    fun helloOutcome(answer: JSONObject, hubId: String, hubPubkey: String, deviceId: String, nonce: String, hubNow: Long): HelloOutcome {
        val ts = answer.optLong("ts", 0)
        val ok = answer.optString("hub_id") == hubId && answer.optString("device_id") == deviceId && abs(ts - hubNow) <= SKEW_MS &&
            hubSigned(hubPubkey, Signed.hello(hubId, deviceId, nonce, ts), answer.optString("hub_sig").ifEmpty { null })
        if (!ok) return HelloOutcome.NotMyHub
        return HelloOutcome.Verified(answer.optString("hub_name").take(64), answer.optString("device_name").take(64), answer.optLong("expires_at", 0))
    }

    /** Why a pairing request ended, in the owner's words. */
    fun endedText(state: String, reason: String?): String = when {
        state == "expired" -> "The request ran out before it was approved. Open a new pairing window and try again."
        state == "claimed" -> "This request was already used. Pair again with a new code."
        reason == "window_closed" -> "The pairing window was closed, or another device was approved in it. Open a new one and try again."
        reason == "key_in_use" -> "This device's key is already paired. Forget the Hub first, then pair again."
        else -> "The request was denied on the Hub."
    }

    /** What went wrong, for the person: never a raw code alone, never a stack trace. */
    fun errorText(e: Throwable, pairing: Boolean): String = when (e) {
        is HubError -> when (e.code) {
            "not_found" -> if (pairing) "No pairing window is open on this Hub, or phones and tablets are turned off there. Open one in the web app (Pair a device)." else "The Hub does not know this request any more."
            "bad_code" -> "Wrong pairing code. Check it in the web app and type it again."
            "rate_limited" -> "Too many attempts. Wait a few minutes and try again."
            "stale_timestamp" -> "This device's clock and the Hub's differ by more than two minutes. Set the time and try again."
            "bad_signature" -> "The Hub did not accept this device's signature."
            "nonce_seen", "replayed" -> "That request was already sent. Try again."
            "key_in_use" -> "This device's key is already paired with the Hub."
            "mobile_disabled" -> "Phones and tablets are turned off on this Hub (Settings › Server connection in the web app)."
            "revoked" -> "This device was removed from the Hub. Forget the Hub here and pair again."
            "credential_expired" -> "This device was not used for 90 days. Forget the Hub here and pair again."
            "unknown_device" -> "The Hub does not know this device. Forget the Hub here and pair again."
            "bad_identity" -> "This address did not answer like an OpTermix Hub. Check the address."
            "other_hub" -> "The Hub at this address has another key than the QR code named. Nothing was sent to it. Scan the code again on your Hub's own page."
            "too_large", "invalid" -> "The Hub refused the request (${e.code}). Update the app."
            else -> "The Hub answered ${e.status} (${e.code})."
        }
        is IOException -> "Could not reach the Hub. Check the address and this device's connection."
        is java.security.GeneralSecurityException, is java.security.ProviderException -> "This device's key store refused to make or use the key (${e.javaClass.simpleName})."
        else -> "Something went wrong (${e.javaClass.simpleName})."
    }
}
