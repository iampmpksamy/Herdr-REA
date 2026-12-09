package com.optermix.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.optermix.app.HomeState
import com.optermix.app.OpenTerminal
import com.optermix.app.core.Terminal

private val Card = Color(0xFF121B28)
private val Line = Color(0xFF233145)
private val Muted = Color(0xFF9FB0C3)
private val Warn = Color(0xFFF5B458)

@Composable
private fun Dot(color: Color) = Box(Modifier.size(9.dp).background(color, CircleShape))

/** The Hub's machines and their terminals, live. */
@Composable
fun HomeScreen(state: HomeState, onOpen: (Terminal) -> Unit, onHub: () -> Unit) {
    Box(Modifier.fillMaxSize().background(Ground).safeDrawingPadding().testTag("home"), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 720.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("OpTermix", color = Accent, fontSize = 24.sp, fontWeight = FontWeight.Bold)
                Text(state.hubName, color = Color.White, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Dot(if (state.live) Accent else Warn)
                Text(if (state.live) "Live" else if (state.stopped != null) "Stopped" else "Connecting…", color = Muted, fontSize = 13.sp, modifier = Modifier.testTag("live"))
                TextButton(onHub, Modifier.testTag("hub_button")) { Text("Hub") }
            }
            if (state.stopped != null) Text(state.stopped, color = Warn, fontSize = 14.sp, modifier = Modifier.testTag("stopped"))
            if (state.live && state.machines.isEmpty()) Text("This Hub has no machines yet.", color = Muted, fontSize = 14.sp)
            for (m in state.machines) {
                val terminals = state.terminals.filter { it.machineId == m.id }
                Column(Modifier.fillMaxWidth().background(Card, RoundedCornerShape(14.dp)).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(vertical = 10.dp).testTag("machine")) {
                    Row(Modifier.padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Dot(if (m.online) Accent else Muted)
                        Text(m.name, color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(listOf(m.os, if (m.online) "online" else m.state.replace('_', ' ')).filter { it.isNotBlank() }.joinToString(" · "), color = Muted, fontSize = 13.sp)
                    }
                    if (terminals.isEmpty()) Text(if (m.online) "No terminals." else "Not reachable now.", color = Muted, fontSize = 14.sp, modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp))
                    for (t in terminals) {
                        Row(Modifier.fillMaxWidth().clickable { onOpen(t) }.padding(horizontal = 16.dp, vertical = 12.dp).testTag("terminal"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text(">_", color = Accent, fontFamily = FontFamily.Monospace, fontSize = 14.sp)
                            Column(Modifier.weight(1f)) {
                                Text(t.label, color = Color.White, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(t.cwd, color = Muted, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            if (t.holder != null) Text(if (t.holderIsMe) "You control it" else "Controlled by ${t.holder}", color = Muted, fontSize = 12.sp, maxLines = 1)
                        }
                    }
                }
            }
        }
    }
}

/** One terminal, watched: its screen as text, scrolling both ways. Nothing is typed from here yet. */
@Composable
fun TerminalScreen(open: OpenTerminal, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    Column(Modifier.fillMaxSize().background(Color(0xFF05080D)).safeDrawingPadding()) {
        Row(Modifier.fillMaxWidth().background(Ground).padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(onBack, Modifier.testTag("back_button")) { Text("‹ Back") }
            Text(open.label, color = Color.White, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            Text(open.note, color = if (open.ended) Warn else Muted, fontSize = 13.sp, maxLines = 1, modifier = Modifier.testTag("terminal_note"))
            Text("${open.cols}×${open.rows}", color = Muted, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
        }
        Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).horizontalScroll(rememberScrollState()).padding(10.dp)) {
            Text(open.text, color = Color(0xFFE6EDF5), fontFamily = FontFamily.Monospace, fontSize = 13.sp, lineHeight = 17.sp, softWrap = false, modifier = Modifier.testTag("terminal_text"))
        }
    }
}
