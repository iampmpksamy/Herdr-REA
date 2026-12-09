package com.optermix.app.core

import org.json.JSONObject

/** A machine as the lists show it (the Hub's `Machine` view; only what this app uses). */
data class Machine(val id: String, val name: String, val role: String, val state: String, val os: String, val coreId: String?) {
    val online: Boolean get() = state == "online"

    companion object {
        fun of(j: JSONObject): Machine? {
            val id = j.optString("machine_id")
            if (!id.startsWith("mc_")) return null
            return Machine(id, clean(j.optString("display_name"), 64).ifEmpty { "Machine" }, j.optString("role"), j.optString("state"), clean(text(j, "os"), 20), text(j, "core_id").ifEmpty { null })
        }
    }
}

/** A terminal as the lists show it (the Hub's `TerminalView`). */
data class Terminal(
    val ref: String, val machineId: String, val coreId: String, val address: String, val label: String, val cwd: String, val state: String,
    val cols: Int, val rows: Int, val holder: String?, val holderIsMe: Boolean,
) {
    val live: Boolean get() = state != "finished"

    companion object {
        fun of(j: JSONObject): Terminal? {
            val core = j.optString("core_id")
            val address = j.optString("address")
            if (!Regex("[0-9a-f]{32}").matches(core) || !Regex("t[0-9a-z]{1,16}").matches(address)) return null
            val holder = j.optJSONObject("lease")?.optJSONObject("holder")
            // What a person calls it: its name, else the program's title, else its address.
            val label = listOf(text(j, "name"), text(j, "title"), text(j, "argv0")).firstOrNull { it.isNotBlank() } ?: address
            return Terminal(
                "$core/$address", j.optString("machine_id"), core, address, clean(label, 80), clean(text(j, "cwd"), 200), j.optString("state"),
                j.optInt("cols", 80).coerceIn(10, 500), j.optInt("rows", 24).coerceIn(2, 300),
                holder?.let { clean(it.optString("label"), 64) }, holder?.optBoolean("you", false) == true,
            )
        }
    }
}

/** A Needs You item (the Hub's `InboxItem`): an agent that waits for the person, or finished. */
data class InboxItem(val id: String, val ref: String, val app: String, val kind: String, val msg: String, val title: String, val since: Long, val actions: List<String>) {
    /** "Claude Code wants permission": who and what, in words. */
    val headline: String get() = "${app.ifEmpty { "An agent" }} ${KIND_TEXT[kind] ?: "needs you"}"

    /** Offered only when the Hub lists it (a finished turn nobody has seen). */
    val canMarkSeen: Boolean get() = "mark_seen" in actions

    companion object {
        private val KIND_TEXT = mapOf("permission" to "wants permission", "question" to "has a question", "auth" to "needs a sign-in", "error" to "stopped with an error", "done" to "finished")
        // The names agents give themselves in their reports (`claude-code`), and their programs' names.
        private val APPS = mapOf("claude-code" to "Claude Code", "claude" to "Claude Code", "codex" to "Codex", "opencode" to "OpenCode", "agy" to "Antigravity", "antigravity" to "Antigravity", "gemini" to "Gemini CLI", "copilot" to "Copilot CLI", "pi" to "Pi")

        fun of(j: JSONObject): InboxItem? {
            val id = j.optString("id")
            val ref = j.optString("ref")
            if (!Regex("ib[0-9a-f]{32}").matches(id) || !Regex("[0-9a-f]{32}/t[0-9a-z]{1,16}").matches(ref)) return null
            val app = text(j, "app")
            val actions = j.optJSONArray("actions")?.let { a -> (0 until a.length()).map { a.optString(it) } } ?: emptyList()
            return InboxItem(id, ref, APPS[app.lowercase()] ?: clean(app, 30), j.optString("kind"), clean(text(j, "msg"), 200), clean(text(j, "title"), 80), j.optLong("since", 0), actions)
        }
    }
}

/** A JSON string field that may be null or missing. */
private fun text(j: JSONObject, key: String): String = if (j.isNull(key)) "" else j.optString(key)

/**
 * Text from the Hub, made safe to show: control characters and the invisible direction marks a
 * hostile title could use are dropped, and the length is capped (as the web app's displayText).
 */
fun clean(s: String, max: Int): String = buildString {
    for (ch in s) {
        val c = ch.code
        val hidden = c < 0x20 || c == 0x7f || c in 0x80..0x9f || c in 0x200b..0x200f || c in 0x202a..0x202e || c in 0x2066..0x2069 || c == 0xfeff
        if (!hidden) append(ch)
        if (length >= max) break
    }
}.trim()

/** Where a `rea-sync.v1` stream is: the Hub's epoch and the last sequence number seen. */
data class Cursor(val epoch: String, val seq: Long)

/**
 * The app's copy of what the Hub knows (machines and terminals), kept by `rea-sync.v1` messages:
 * a snapshot replaces it, an event changes one entry. Plain Kotlin, no socket in here.
 */
class SyncModel(private val topics: List<String> = listOf("machines", "terminals", "inbox")) {
    private val machines = LinkedHashMap<String, Machine>()
    private val terminals = LinkedHashMap<String, Terminal>()
    private val inbox = LinkedHashMap<String, InboxItem>()

    /** Where to resume from after a reconnect; null asks for a snapshot. */
    var cursor: Cursor? = null
        private set

    fun machines(): List<Machine> = machines.values.sortedBy { it.name.lowercase() }

    fun terminals(): List<Terminal> = terminals.values.filter { it.live }.sortedWith(compareBy({ it.machineId }, { it.address.length }, { it.address }))

    /** Needs You, newest first. */
    fun inbox(): List<InboxItem> = inbox.values.sortedByDescending { it.since }

    /** Applies one message of the Hub; true when the lists changed. */
    fun apply(msg: JSONObject): Boolean {
        return when (msg.optString("type")) {
            "snapshot" -> {
                machines.clear()
                terminals.clear()
                inbox.clear()
                msg.optJSONArray("inbox")?.let { a -> for (i in 0 until a.length()) InboxItem.of(a.getJSONObject(i))?.let { inbox[it.id] = it } }
                msg.optJSONArray("machines")?.let { a -> for (i in 0 until a.length()) Machine.of(a.getJSONObject(i))?.let { machines[it.id] = it } }
                msg.optJSONArray("terminals")?.let { a -> for (i in 0 until a.length()) Terminal.of(a.getJSONObject(i))?.let { terminals[it.ref] = it } }
                cursor = Cursor(msg.optString("epoch"), msg.optLong("seq"))
                true
            }
            "event" -> {
                cursor = Cursor(msg.optString("epoch"), msg.optLong("seq"))
                val key = msg.optString("key")
                val value = msg.optJSONObject("value")
                val delete = msg.optString("op") == "delete"
                when (msg.optString("topic")) {
                    "machines" -> if (delete) machines.remove(key) != null else Machine.of(value ?: return false)?.let { machines[it.id] = it } != null
                    "terminals" -> if (delete) terminals.remove(key) != null else Terminal.of(value ?: return false)?.let { terminals[it.ref] = it } != null
                    "inbox" -> if (delete) inbox.remove(key) != null else InboxItem.of(value ?: return false)?.let { inbox[it.id] = it } != null
                    else -> false
                }
            }
            "heartbeat" -> false
            // The Hub cannot resume from our cursor: its snapshot follows.
            "resync" -> {
                cursor = null
                false
            }
            else -> false
        }
    }

    /** The first message on a (re)connected stream: resume after `cursor`, or start fresh. */
    fun subscribe(): String {
        val since = cursor?.let { JSONObject().put("epoch", it.epoch).put("seq", it.seq) } ?: JSONObject.NULL
        return JSONObject().put("type", "subscribe").put("since", since).put("topics", org.json.JSONArray(topics)).toString()
    }
}

/** A client id of a terminal stream: `cl_` and 26 Crockford characters. */
fun newClientId(): String {
    val alphabet = "0123456789abcdefghjkmnpqrstvwxyz"
    val r = java.security.SecureRandom()
    return "cl_" + (1..26).map { alphabet[r.nextInt(32)] }.joinToString("")
}
