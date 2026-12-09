package com.optermix.app.device

import android.content.Context
import androidx.core.content.edit

/**
 * What this device remembers of its Hub, in app-private storage. No secret is here: the key is in
 * the Keystore, and the Hub's key is a public key (pinned at pairing; a Hub that later shows
 * another key is refused).
 */
class HubStore(context: Context) {
    private val prefs = context.getSharedPreferences("hub", Context.MODE_PRIVATE)

    data class Hub(val url: String, val hubId: String, val hubPubkey: String, val hubName: String, val deviceName: String)

    /** A pairing request that waits for the owner's approval. */
    data class Pending(val hub: Hub, val requestId: String, val expiresAt: Long)

    data class Paired(val hub: Hub, val deviceId: String)

    fun pending(): Pending? {
        val hub = hub() ?: return null
        val id = prefs.getString("pending_request", null) ?: return null
        return Pending(hub, id, prefs.getLong("pending_expires", 0))
    }

    fun paired(): Paired? {
        val hub = hub() ?: return null
        val id = prefs.getString("device_id", null) ?: return null
        return Paired(hub, id)
    }

    fun savePending(p: Pending) {
        prefs.edit {
            clear()
            putString("url", p.hub.url).putString("hub_id", p.hub.hubId).putString("hub_pubkey", p.hub.hubPubkey)
            putString("hub_name", p.hub.hubName).putString("device_name", p.hub.deviceName)
            putString("pending_request", p.requestId).putLong("pending_expires", p.expiresAt)
        }
    }

    /** The owner approved: the request becomes this device's pairing. */
    fun savePaired(deviceId: String) {
        prefs.edit { remove("pending_request").remove("pending_expires").putString("device_id", deviceId) }
    }

    fun saveHubName(name: String) {
        prefs.edit { putString("hub_name", name) }
    }

    fun clear() {
        prefs.edit { clear() }
    }

    private fun hub(): Hub? {
        val url = prefs.getString("url", null) ?: return null
        val id = prefs.getString("hub_id", null) ?: return null
        val key = prefs.getString("hub_pubkey", null) ?: return null
        return Hub(url, id, key, prefs.getString("hub_name", "") ?: "", prefs.getString("device_name", "") ?: "")
    }
}
