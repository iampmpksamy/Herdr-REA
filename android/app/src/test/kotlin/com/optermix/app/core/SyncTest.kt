package com.optermix.app.core

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The app's copy of the Hub's state, fed with the contract's own fixtures (shared with the Hub and the web app). */
class SyncTest {
    private fun fixture(name: String) = JSONObject(File("../../protocol/rea-protocol/fixtures/sync/$name").readText())

    @Test
    fun aSnapshotThenEventsKeepTheLists() {
        val model = SyncModel()
        assertNull(model.cursor)
        assertTrue(JSONObject(model.subscribe()).isNull("since"))
        val snapshot = fixture("h2c-snapshot.json")
        assertTrue(model.apply(snapshot))
        assertEquals(Cursor(snapshot.getString("epoch"), snapshot.getLong("seq")), model.cursor)
        assertEquals(snapshot.getJSONArray("machines").length(), model.machines().size)
        val desk = model.machines().first { it.name == "Desk" }
        assertTrue(desk.online && desk.os == "linux" && desk.coreId == "0f1e2d3c4b5a69788796a5b4c3d2e1f0")
        val t = model.terminals().first { it.ref == "0f1e2d3c4b5a69788796a5b4c3d2e1f0/t1" }
        assertEquals(listOf("claude", "/home/user/src/api", desk.id), listOf(t.label, t.cwd, t.machineId))
        // Needs You comes with the snapshot and follows its events.
        val item = model.inbox().single()
        assertEquals(listOf("Claude Code wants permission", "Run tests?", "api", t.ref, false), listOf(item.headline, item.msg, item.title, item.ref, item.canMarkSeen))
        val done = JSONObject(snapshot.getJSONArray("inbox").getJSONObject(0).toString()).put("id", "ib" + "1".repeat(32)).put("kind", "done").put("since", item.since + 5).put("actions", org.json.JSONArray(listOf("open", "mark_seen")))
        fun inboxEvent(op: String, key: String, v: JSONObject?) = JSONObject().put("type", "event").put("epoch", snapshot.getString("epoch")).put("seq", snapshot.getLong("seq")).put("topic", "inbox").put("op", op).put("key", key).also { if (v != null) it.put("value", v) }
        assertTrue(model.apply(inboxEvent("upsert", done.getString("id"), done)))
        assertEquals(listOf("Claude Code finished", "Claude Code wants permission"), model.inbox().map { it.headline })
        assertTrue(model.inbox().first().canMarkSeen)
        assertTrue(model.apply(inboxEvent("delete", done.getString("id"), null)))
        assertEquals(1, model.inbox().size)
        assertNull(InboxItem.of(JSONObject().put("id", "ib1").put("ref", "x")))
        assertTrue(JSONObject(model.subscribe()).getJSONArray("topics").toString().contains("inbox"))
        // The notification service asks for the inbox only.
        assertEquals("[\"inbox\"]", JSONObject(SyncModel(listOf("inbox")).subscribe()).getJSONArray("topics").toString())
        // A real agent names itself `claude-code`.
        assertEquals("Claude Code wants permission", InboxItem.of(JSONObject(snapshot.getJSONArray("inbox").getJSONObject(0).toString()).put("app", "claude-code"))!!.headline)
        // Resuming names the cursor.
        assertEquals(snapshot.getLong("seq"), JSONObject(model.subscribe()).getJSONObject("since").getLong("seq"))

        // A machine's layout changed: its version is followed (its names are read again then).
        val layout = fixture("h2c-event.json")
        assertTrue(model.apply(layout))
        assertEquals(mapOf(layout.getString("key") to 8L), model.layouts())
        assertFalse("the same version again is no change", model.apply(layout))
        // Events this app does not list change nothing but move the cursor.
        val other = fixture("h2c-event-prefs.json")
        assertFalse(model.apply(other))
        assertEquals(other.getLong("seq"), model.cursor!!.seq)
        assertFalse(model.apply(fixture("h2c-heartbeat.json")))

        // A terminal changes, finishes (no longer listed), is deleted.
        val value = JSONObject(snapshot.getJSONArray("terminals").getJSONObject(0).toString())
        fun event(op: String, v: JSONObject?) = JSONObject().put("type", "event").put("epoch", "e").put("seq", 99).put("topic", "terminals").put("op", op).put("key", t.ref).also { if (v != null) it.put("value", v) }
        assertTrue(model.apply(event("upsert", value.put("name", "build"))))
        assertEquals("build", model.terminals().first { it.ref == t.ref }.label)
        assertTrue(model.apply(event("upsert", value.put("state", "finished"))))
        assertTrue(model.terminals().none { it.ref == t.ref })
        assertTrue(model.apply(event("delete", null)))
        assertFalse(model.apply(event("delete", null)))
        // A machine goes away.
        assertTrue(model.apply(JSONObject().put("type", "event").put("epoch", "e").put("seq", 100).put("topic", "machines").put("op", "delete").put("key", desk.id)))
        assertTrue(model.machines().none { it.id == desk.id })

        // The Hub cannot resume: the next subscribe asks for everything.
        assertFalse(model.apply(fixture("h2c-resync.json")))
        assertNull(model.cursor)
    }

    @Test
    fun hostileOrBrokenEntriesAreDroppedOrCleaned() {
        val t = Terminal.of(JSONObject().put("core_id", "0f1e2d3c4b5a69788796a5b4c3d2e1f0").put("address", "t9").put("machine_id", "mc_x")
            .put("title", "evil‮\u0007<b>x</b>" + "y".repeat(300)).put("cwd", "/tmp").put("state", "live").put("cols", 99999).put("rows", 0)
            .put("lease", JSONObject().put("holder", JSONObject().put("label", "Tab ‏· tablet").put("you", true))))!!
        assertTrue(t.label, t.label.startsWith("evil<b>x</b>") && t.label.length == 80)
        assertEquals(listOf(500, 2, "Tab · tablet", true), listOf(t.cols, t.rows, t.holder, t.holderIsMe))
        for (bad in listOf(JSONObject(), JSONObject().put("core_id", "short").put("address", "t1"), JSONObject().put("core_id", "0f1e2d3c4b5a69788796a5b4c3d2e1f0").put("address", "../x"))) {
            assertNull(Terminal.of(bad))
        }
        assertNull(Machine.of(JSONObject().put("machine_id", "dv_x")))
        assertEquals("Machine", Machine.of(JSONObject().put("machine_id", "mc_x").put("display_name", "\u0007"))!!.name)
        assertTrue(Regex("cl_[0-9a-hjkmnp-tv-z]{26}").matches(newClientId()))
    }
}
