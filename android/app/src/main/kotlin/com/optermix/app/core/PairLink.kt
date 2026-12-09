package com.optermix.app.core

import java.net.URLDecoder

/**
 * What a pairing QR code says (0.11.0): the Hub's address, the one-time code of its open pairing
 * window, and the fingerprint of the Hub's key. The web app's Pair a device page draws it
 * (web core/pairing-link.ts); the format is pinned for both sides by
 * protocol/rea-protocol/fixtures/pairing-link/links.json.
 *
 * It only fills the form. The fingerprint is the one thing a typed code does not have: the app
 * pairs only with a Hub whose key has it, so an address that answers as another Hub gets nothing.
 */
data class PairLink(val address: String, val code: String, val hubFpr: String) {
    companion object {
        private const val PREFIX = "optermix://pair?"
        private const val MAX = 512
        private val FPR = Regex("([0-9A-F]{4}-){3}[0-9A-F]{4}")

        /**
         * Reads a link, or null: anything that is not exactly a version-1 pairing link with a
         * valid address (https; cleartext only where `allowCleartext`, as when typed), a
         * 10-character code and a fingerprint is refused whole. A key this version does not know
         * is ignored; a key given twice is refused.
         */
        fun parse(text: String, allowCleartext: Boolean): PairLink? {
            if (text.length > MAX || !text.startsWith(PREFIX)) return null
            val said = HashMap<String, String>()
            for (part in text.substring(PREFIX.length).split('&')) {
                val key = part.substringBefore('=')
                if (key.isEmpty() || !part.contains('=') || key in said) return null
                // Decoded strictly: a broken escape is an error, and '+' is not a space here.
                val raw = part.substringAfter('=')
                if (raw.contains('+')) return null
                said[key] = runCatching { URLDecoder.decode(raw, "UTF-8") }.getOrNull() ?: return null
            }
            if (said["v"] != "1") return null
            val address = HubUrl.parse(said["h"] ?: return null, allowCleartext) ?: return null
            val code = said["c"] ?: return null
            if (PairingCode.normalize(code) == null) return null
            val fpr = said["k"] ?: return null
            if (!FPR.matches(fpr)) return null
            return PairLink(address, code, fpr)
        }
    }
}
