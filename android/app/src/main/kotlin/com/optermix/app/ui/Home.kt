package com.optermix.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.optermix.app.HomeState
import com.optermix.app.core.InboxItem
import com.optermix.app.core.Machine
import com.optermix.app.core.Spaces
import com.optermix.app.core.Terminal

/** The four places of the app, in the order of the tab bar. */
enum class Tab(val label: String, val tag: String, val icon: ImageVector) {
    Spaces("Spaces", "tab_spaces", Icons.Spaces),
    Agents("Agents", "tab_agents", Icons.Agents),
    Machines("Machines", "tab_machines", Icons.Machines),
    Settings("Settings", "hub_button", Icons.Settings),
}

/** How many agents wait, on the Agents tab. */
@Composable
private fun Badge(count: Int, modifier: Modifier = Modifier) {
    Box(modifier.defaultMinSize(minWidth = 18.dp, minHeight = 18.dp).background(Warn, CircleShape).padding(horizontal = 5.dp), contentAlignment = Alignment.Center) {
        Text(if (count > 9) "9+" else "$count", color = OnWarn, fontSize = 11.sp, lineHeight = 13.sp, fontWeight = FontWeight.Bold)
    }
}

/** The tab bar of a phone (and of a tablet held upright). */
@Composable
fun BottomTabs(tab: Tab, needs: Int, onTab: (Tab) -> Unit, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth().background(Raised)) {
        Hairline()
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp)) {
            for (t in Tab.entries) {
                val color = if (t == tab) Accent else Muted
                Box(Modifier.weight(1f).testTag(t.tag).clip(RoundedCornerShape(12.dp)).selectable(selected = t == tab, role = Role.Tab) { onTab(t) }.padding(vertical = 8.dp), contentAlignment = Alignment.TopCenter) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Icon(t.icon, null, Modifier.size(22.dp), tint = color)
                        Text(t.label, color = color, fontSize = 12.sp, lineHeight = 14.sp, maxLines = 1)
                    }
                    if (t == Tab.Agents && needs > 0) Badge(needs, Modifier.offset(x = 14.dp, y = (-4).dp))
                }
            }
        }
    }
}

/** The same four places down the left edge of a wide screen (a tablet in landscape). */
@Composable
fun NavRail(tab: Tab, needs: Int, onTab: (Tab) -> Unit, modifier: Modifier = Modifier) {
    Row(modifier.fillMaxHeight()) {
        Column(Modifier.width(88.dp).fillMaxHeight().background(Raised).padding(vertical = 16.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
            LogoTile(36.dp)
            Spacer(Modifier.size(10.dp))
            for (t in Tab.entries) {
                val selected = t == tab
                val color = if (selected) Ink else Muted
                Box(Modifier.width(72.dp).testTag(t.tag).clip(RoundedCornerShape(12.dp)).background(if (selected) Chip else Color.Transparent).selectable(selected = selected, role = Role.Tab) { onTab(t) }.padding(vertical = 10.dp), contentAlignment = Alignment.TopCenter) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Icon(t.icon, null, Modifier.size(22.dp), tint = if (selected) Accent else color)
                        Text(t.label, color = color, fontSize = 12.sp, lineHeight = 14.sp, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1)
                    }
                    if (t == Tab.Agents && needs > 0) Badge(needs, Modifier.offset(x = 14.dp, y = (-4).dp))
                }
            }
        }
        Box(Modifier.width(1.dp).fillMaxHeight().background(Line))
    }
}

/** One tab's page: its large title, what stands at the title's right, and its cards. */
@Composable
fun TabPage(title: String, modifier: Modifier = Modifier, sub: String? = null, actions: @Composable RowScope.() -> Unit = {}, content: @Composable ColumnScope.() -> Unit) {
    Box(modifier.fillMaxSize().background(Ground), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 640.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 20.dp, bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Column(Modifier.padding(start = 4.dp, end = 4.dp, bottom = 2.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(title, color = Ink, fontSize = 28.sp, lineHeight = 34.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.2).sp, maxLines = 1, modifier = Modifier.weight(1f))
                    actions()
                }
                if (sub != null) Text(sub, color = Muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
            }
            content()
        }
    }
}

/** Whether the lists are current: the Hub's event stream is open. */
@Composable
private fun LivePill(state: HomeState) {
    when {
        state.live -> Pill("Up to date", Tone.Ok, Modifier.testTag("live"))
        state.stopped != null -> Pill("Stopped", Tone.Warn, Modifier.testTag("live"))
        else -> Pill("Connecting…", Tone.Quiet, Modifier.testTag("live"))
    }
}

@Composable
private fun Note(text: String) = Text(text, color = Faint, fontSize = 13.sp, lineHeight = 19.sp, modifier = Modifier.padding(horizontal = 4.dp, vertical = 6.dp))

private fun stateColor(state: String?): Color? = when (state) {
    "needs" -> Warn
    "error" -> Bad
    "working" -> Info
    "done" -> Ok
    else -> null
}

/** Spaces: every machine's spaces and loose terminals; a tap opens the terminal. */
@Composable
fun SpacesTab(state: HomeState, onOpen: (Terminal) -> Unit, onAgents: () -> Unit, modifier: Modifier = Modifier, selected: String? = null) {
    // Who waits for an answer (a finished turn is in Needs You too, but it waits for nothing).
    val needs = state.inbox.filter { it.kind != "done" }.map { it.ref }.toSet()
    TabPage("Spaces", modifier, actions = { LivePill(state) }) {
        if (state.stopped != null) Text(state.stopped, color = WarnText, fontSize = 14.sp, lineHeight = 20.sp, modifier = Modifier.padding(horizontal = 4.dp).testTag("stopped"))
        state.inbox.firstOrNull()?.let { item ->
            // Needs You, in one line; the Agents tab has the whole of it.
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(WarnGround).border(1.dp, WarnLine, RoundedCornerShape(14.dp)).clickable(role = Role.Button, onClick = onAgents).padding(horizontal = 14.dp, vertical = 12.dp).testTag("needs_you"),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Dot(Warn)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(if (state.inbox.size == 1) item.headline else "${state.inbox.size} agents to look at", color = WarnText, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    val about = listOf(item.title, item.msg).filter { it.isNotBlank() }.joinToString(" · ")
                    if (about.isNotEmpty()) Text(about, color = WarnDim, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Icon(Icons.ChevronRight, null, Modifier.size(16.dp), tint = WarnText)
            }
        }
        if (state.live && state.machines.isEmpty()) Note("This Hub has no machines yet.")
        for (m in state.machines) {
            val rows = Spaces.rows(m.id, state.terminals, state.spaces[m.id])
            Column(Modifier.testTag("machine"), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                SectionLabel(if (m.online) m.name else "${m.name} · offline") { Dot(if (m.online) Ok else Faint, 7.dp) }
                Group {
                    if (rows.isEmpty()) Text(if (m.online) "No terminals." else "Not reachable now.", color = Muted, fontSize = 14.sp, modifier = Modifier.padding(horizontal = 14.dp, vertical = 16.dp))
                    rows.forEachIndexed { i, row ->
                        if (i > 0) Hairline()
                        val first = Spaces.first(row, needs)
                        val here = row.terminals.any { it.ref == selected }
                        Row(
                            Modifier.fillMaxWidth().background(if (here) Accent.copy(alpha = 0.10f) else Color.Transparent).clickable { onOpen(first) }.heightIn(min = 60.dp).padding(horizontal = 14.dp, vertical = 8.dp).testTag("terminal"),
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            LetterTile(row.name)
                            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                                Text(row.name, color = Ink, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                // What is going on in it, else who controls it, else where it is.
                                val doing = Spaces.words(first, needs)
                                val control = first.holder?.let { if (first.holderIsMe) "You control it" else "Controlled by $it" }
                                val count = if (row.terminals.size > 1) "${row.terminals.size} terminals" else null
                                Text(listOfNotNull(count, doing, control).joinToString(" · ").ifEmpty { first.cwd }, color = Muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            stateColor(Spaces.worst(row.terminals, needs))?.let { Dot(it) }
                        }
                    }
                }
            }
        }
    }
}

/** One Needs You item: who waits, for what, and the way to its terminal. */
@Composable
private fun NeedsCard(item: InboxItem, onOpen: () -> Unit, onSeen: () -> Unit) {
    Column(Modifier.fillMaxWidth().background(WarnGround, RoundedCornerShape(16.dp)).border(1.dp, WarnLine, RoundedCornerShape(16.dp)).padding(14.dp).testTag("inbox_item"), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Dot(Warn)
            Text(item.headline, color = Ink, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            Text(Spaces.ago(item.since, System.currentTimeMillis()), color = WarnDim, fontSize = 12.sp, maxLines = 1)
        }
        if (item.title.isNotBlank()) Text(item.title, color = WarnDim, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        // The agent's own words (its report's `msg`).
        if (item.msg.isNotBlank()) {
            Box(Modifier.fillMaxWidth().background(WarnDeep, RoundedCornerShape(10.dp)).padding(10.dp)) {
                Text(item.msg, color = WarnText, fontSize = 13.sp, lineHeight = 19.sp, fontFamily = FontFamily.Monospace, maxLines = 4, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag("inbox_msg"))
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PrimaryButton("Open terminal", onOpen, Modifier.weight(1f).testTag("open_item"), height = 44.dp, container = Warn, content = OnWarn)
            // Offered only when the Hub lists it (a finished turn nobody has seen).
            if (item.canMarkSeen) QuietButton("Mark seen", onSeen, Modifier.testTag("seen_button"), ink = WarnText, line = WarnLine, container = Color.Transparent)
        }
    }
}

/** Agents: those that wait for the person, then every other agent the Hub sees. */
@Composable
fun AgentsTab(state: HomeState, onOpen: (Terminal) -> Unit, onItem: (InboxItem) -> Unit, onSeen: (InboxItem) -> Unit, modifier: Modifier = Modifier) {
    val needs = state.inbox.map { it.ref }.toSet()
    val others = state.terminals.filter { it.agentState != null && it.ref !in needs }.sortedBy { listOf("error", "working", "done", "unreported", "idle").indexOf(it.agentState) }
    val machines = state.machines.associate { it.id to it.name }
    val running = others.count { it.agentState == "working" }
    val sub = listOfNotNull(
        if (state.inbox.isNotEmpty()) "${state.inbox.size} ${if (state.inbox.size == 1) "needs" else "need"} you" else null,
        if (running > 0) "$running working" else null,
    ).joinToString(" · ").ifEmpty { if (others.isEmpty()) "No agents right now" else "Nothing needs you" }
    TabPage("Agents", modifier, sub = sub) {
        if (state.inbox.isNotEmpty()) {
            SectionLabel("Needs you", color = WarnText)
            Column(Modifier.testTag("needs_you"), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                for (item in state.inbox) NeedsCard(item, { onItem(item) }, { onSeen(item) })
            }
            Note("To answer, open the terminal and take control: the answer is typed there. Nothing is answered from this list.")
        }
        if (others.isNotEmpty()) {
            SectionLabel("Agents")
            Group {
                others.forEachIndexed { i, t ->
                    if (i > 0) Hairline()
                    Row(Modifier.fillMaxWidth().clickable { onOpen(t) }.heightIn(min = 64.dp).padding(horizontal = 14.dp, vertical = 8.dp).testTag("agent"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Dot(stateColor(t.agentState) ?: Faint)
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                            Text(t.agent.ifBlank { "Agent" }, color = Ink, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(listOfNotNull(t.label, machines[t.machineId], t.statusMsg.takeIf { it.isNotBlank() }).joinToString(" · "), color = Muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        val (word, color) = when (t.agentState) {
                            "working" -> Spaces.elapsed(t.statusMs, System.currentTimeMillis()).ifEmpty { "working" } to InfoText
                            "done" -> "done" to OkText
                            "error" -> "error" to Bad
                            "unreported" -> "no status" to Muted
                            else -> "idle" to Muted
                        }
                        Text(word, color = color, fontSize = 12.sp, maxLines = 1)
                    }
                }
            }
        }
        if (state.inbox.isEmpty() && others.isEmpty()) {
            Group {
                Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 28.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    IconTile(Icons.Agents, Muted, 44.dp)
                    Text("No agents are running", color = Ink, fontSize = 15.sp, fontWeight = FontWeight.Medium)
                    Text("An agent that waits for you shows up here, and on the Agents tab's badge.", color = Muted, fontSize = 13.sp, lineHeight = 19.sp, textAlign = TextAlign.Center)
                }
            }
        }
    }
}

private fun machineIcon(m: Machine): ImageVector = when {
    m.role.startsWith("hub") -> Icons.Server
    m.role.contains("ssh") -> Icons.Machines
    m.os.startsWith("win", ignoreCase = true) -> Icons.Monitor
    else -> Icons.Laptop
}

/** Machines: what the Hub reaches, and this device. */
@Composable
fun MachinesTab(state: HomeState, deviceName: String, tablet: Boolean, modifier: Modifier = Modifier) {
    TabPage("Machines", modifier, sub = "Hub · ${state.hubName}", actions = { LivePill(state) }) {
        SectionLabel("Machines") { Text("${state.machines.size}", color = Faint, fontSize = 13.sp) }
        Group {
            if (state.machines.isEmpty()) Text(if (state.live) "This Hub has no machines yet." else "Connecting…", color = Muted, fontSize = 14.sp, modifier = Modifier.padding(horizontal = 14.dp, vertical = 16.dp))
            state.machines.forEachIndexed { i, m ->
                if (i > 0) Hairline()
                val count = state.terminals.count { it.machineId == m.id }
                Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 14.dp, vertical = 8.dp).testTag("machine_row"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(machineIcon(m), if (m.online) InkDim else Faint)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                        Text(m.name, color = if (m.online) Ink else InkDim, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        val what = if (m.online) listOf(m.os, "$count ${if (count == 1) "terminal" else "terminals"}") else listOf(m.os, "Not reachable now")
                        Text(what.filter { it.isNotBlank() }.joinToString(" · "), color = Muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    if (m.online) Pill("Online", Tone.Ok) else Pill(m.state.replace('_', ' ').replaceFirstChar { it.uppercase() }.ifBlank { "Offline" }, Tone.Quiet)
                }
            }
        }
        SectionLabel("This device")
        Group {
            Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 14.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                IconTile(if (tablet) Icons.Tablet else Icons.Phone)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                    Text(deviceName, color = Ink, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("Android · paired with this Hub", color = Muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (state.live) Pill("Connected", Tone.Ok) else Pill("Offline", Tone.Quiet)
            }
        }
        Note("Paired desktops only dial out to the Hub. Terminals keep running when this app is closed.")
    }
}
