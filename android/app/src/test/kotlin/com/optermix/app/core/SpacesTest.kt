package com.optermix.app.core

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** Spaces, tabs and agent states as the lists show them, fed with the contract's own fixtures. */
class SpacesTest {
    private fun fixture(path: String) = JSONObject(File("../../protocol/rea-protocol/fixtures/$path").readText())
    private val space = "sp1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a"
    private val tab = "tb3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c"

    private fun terminal(address: String, label: String, spaceId: String?, state: String? = null, machine: String = "mc_a") =
        Terminal("${"a".repeat(32)}/$address", machine, "a".repeat(32), address, label, "/src", "live", 80, 24, null, false, spaceId, null, if (state == null) "" else "Codex", state)

    @Test
    fun theSnapshotsTerminalIsAnAgentInItsSpace() {
        val model = SyncModel()
        model.apply(fixture("sync/h2c-snapshot.json"))
        val t = model.terminals().first { it.address == "t1" }
        assertEquals(listOf("Claude Code", "needs", "Run tests?", space, tab), listOf(t.agent, t.agentState, t.statusMsg, t.spaceId, t.tabId))
        // The layout's version comes with the snapshot: a change of it is when the names are read again.
        assertEquals(mapOf(t.machineId to 7L), model.layouts())
        assertTrue(JSONObject(model.subscribe()).getJSONArray("topics").toString().contains("workspaces"))
    }

    @Test
    fun anAgentsStateIsReadAsTheWebAppReadsIt() {
        val base = fixture("sync/h2c-snapshot.json").getJSONArray("terminals").getJSONObject(0)
        fun with(change: (JSONObject) -> Unit) = Terminal.of(JSONObject(base.toString()).also(change))!!
        // A finished turn the person has not seen is "done"; seen, it is "idle".
        assertEquals("done", with { it.getJSONObject("status").put("state", "done") }.agentState)
        assertEquals("idle", with { it.getJSONObject("status").put("state", "done"); it.getJSONObject("labels").put("herdr.seen", "3") }.agentState)
        assertEquals("working", with { it.getJSONObject("status").put("state", "working") }.agentState)
        // No report, but the program is a known agent: it runs, and says nothing.
        val quiet = with { it.put("status", JSONObject.NULL); it.put("foreground", JSONObject().put("pid", 1).put("name", "codex.exe")) }
        assertEquals("unreported" to "Codex", quiet.agentState to quiet.agent)
        // A plain program is no agent.
        val shell = with { it.put("status", JSONObject.NULL); it.put("foreground", JSONObject().put("pid", 1).put("name", "bash")); it.put("argv0", "/bin/bash") }
        assertNull(shell.agentState)
        assertEquals("", shell.agent)
        // A terminal the desktop has not placed has no space.
        assertNull(with { it.put("space_id", JSONObject.NULL) }.spaceId)
    }

    @Test
    fun aLayoutDocumentGivesTheNamesOfSpacesAndTabs() {
        val names = SpaceInfo.parse(JSONObject().put("value", fixture("herdr-app/desktop-basic.json")))
        assertEquals("api", names.getValue(space).name)
        assertEquals(setOf(tab), names.getValue(space).tabs.keys)
        // Anything that is not a document gives no names, and no error.
        assertTrue(SpaceInfo.parse(JSONObject()).isEmpty())
        assertTrue(SpaceInfo.parse(JSONObject().put("value", JSONObject().put("spaces", "x"))).isEmpty())
        assertTrue(SpaceInfo.parse(JSONObject().put("value", JSONObject().put("spaces", org.json.JSONArray().put(7).put(JSONObject().put("name", "no id"))))).isEmpty())
    }

    @Test
    fun aMachinesRowsAreItsSpacesThenItsLooseTerminals() {
        val terminals = listOf(terminal("t1", "claude", space), terminal("t2", "bash", space, "working"), terminal("t3", "logs", null), terminal("t4", "other", space, machine = "mc_b"))
        val named = Spaces.rows("mc_a", terminals, mapOf(space to SpaceInfo(space, "api", emptyMap())))
        assertEquals(listOf("api" to 2, "logs" to 1), named.map { it.name to it.terminals.size })
        // Without the names a space is called by its first terminal.
        assertEquals(listOf("claude", "logs"), Spaces.rows("mc_a", terminals, null).map { it.name })
        // A tap opens the terminal that needs the person most; the row's dot is that state.
        val needs = setOf(terminals[0].ref)
        assertEquals("t1", Spaces.first(named[0], needs).address)
        assertEquals("needs", Spaces.worst(named[0].terminals, needs))
        assertEquals("t2", Spaces.first(named[0], emptySet()).address)
        assertEquals("Codex working", Spaces.words(terminals[1], emptySet()))
        assertNull(Spaces.words(terminals[2], emptySet()))
        // The tabs above an open terminal: its space's terminals on its machine; a loose one stands alone.
        assertEquals(listOf("t1", "t2"), Spaces.siblings(terminals[0], terminals).map { it.address })
        assertEquals(listOf("t3"), Spaces.siblings(terminals[2], terminals).map { it.address })
    }

    @Test
    fun timesAreSaidShortly() {
        val now = 1_764_000_000_000
        assertEquals(listOf("now", "5 min ago", "2 h ago", "3 d ago", ""), listOf(now - 20_000, now - 5 * 60_000, now - 2 * 3_600_000, now - 3 * 86_400_000L, 0L).map { Spaces.ago(it, now) })
        assertEquals(listOf("now", "4m", "2h"), listOf(now + 5_000, now - 4 * 60_000, now - 2 * 3_600_000).map { Spaces.elapsed(it, now) })
    }
}
