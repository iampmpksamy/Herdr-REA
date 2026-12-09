package com.optermix.app.core

/**
 * One row of the Spaces list: a space of a machine with the terminals placed in it, or a single
 * terminal that sits in no space (the Hub's own terminals, a terminal the desktop has not placed).
 */
data class SpaceRow(val key: String, val name: String, val terminals: List<Terminal>, val tabs: Map<String, String> = emptyMap())

object Spaces {
    /** For dots and order: what needs the person first (as the web app ranks agent states). */
    private val RANK = mapOf("needs" to 0, "error" to 1, "working" to 2, "done" to 3, "unreported" to 4, "idle" to 5)

    /** A terminal's state for the lists: "needs" while it is in Needs You, else its agent's state. */
    fun state(t: Terminal, needs: Set<String>): String? = if (t.ref in needs) "needs" else t.agentState

    /** The most urgent state among a row's terminals, or null when none runs an agent. */
    fun worst(terminals: List<Terminal>, needs: Set<String>): String? = terminals.mapNotNull { state(it, needs) }.minByOrNull { RANK[it] ?: 9 }

    /** The terminal a tap on a row opens: the one that needs the person most, else its first. */
    fun first(row: SpaceRow, needs: Set<String>): Terminal = row.terminals.minByOrNull { RANK[state(it, needs)] ?: 9 } ?: row.terminals.first()

    /**
     * A machine's rows: its spaces in the order their first terminal has, then the terminals in
     * no space. A space whose name the Hub has not given yet is called by its first terminal.
     */
    fun rows(machineId: String, terminals: List<Terminal>, names: Map<String, SpaceInfo>?): List<SpaceRow> {
        val placed = LinkedHashMap<String, MutableList<Terminal>>()
        val loose = ArrayList<SpaceRow>()
        for (t in terminals) {
            if (t.machineId != machineId) continue
            val space = t.spaceId
            if (space == null) loose.add(SpaceRow(t.ref, t.label, listOf(t))) else placed.getOrPut(space) { ArrayList() }.add(t)
        }
        return placed.map { (id, ts) -> SpaceRow(id, names?.get(id)?.name?.takeIf { it.isNotBlank() } ?: ts.first().label, ts, names?.get(id)?.tabs.orEmpty()) } + loose
    }

    /** The terminals shown as tabs above an open terminal: those of its space, or only itself. */
    fun siblings(open: Terminal, terminals: List<Terminal>): List<Terminal> =
        if (open.spaceId == null) listOf(open) else terminals.filter { it.machineId == open.machineId && it.spaceId == open.spaceId }

    /** What a terminal's agent is doing, in words ("Codex working"), or null without an agent. */
    fun words(t: Terminal, needs: Set<String>): String? {
        val who = t.agent.ifBlank { "An agent" }
        return when (state(t, needs)) {
            "needs" -> "$who needs you"
            "error" -> "$who stopped with an error"
            "working" -> "$who working"
            "done" -> "$who finished"
            "idle" -> "$who idle"
            "unreported" -> who
            else -> null
        }
    }

    /** "now", "5 min ago", "2 h ago", "3 d ago": how long since `ms` (Unix ms); "" when unknown. */
    fun ago(ms: Long, now: Long): String {
        if (ms <= 0) return ""
        val s = (now - ms) / 1000
        return when {
            s < 60 -> "now"
            s < 3600 -> "${s / 60} min ago"
            s < 86_400 -> "${s / 3600} h ago"
            else -> "${s / 86_400} d ago"
        }
    }

    /** The same, short, for a running agent: "now", "4m", "2h", "3d". */
    fun elapsed(ms: Long, now: Long): String {
        if (ms <= 0) return ""
        val s = (now - ms) / 1000
        return when {
            s < 60 -> "now"
            s < 3600 -> "${s / 60}m"
            s < 86_400 -> "${s / 3600}h"
            else -> "${s / 86_400}d"
        }
    }
}
