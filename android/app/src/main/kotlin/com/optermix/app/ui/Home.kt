package com.optermix.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import com.optermix.app.core.Keys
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
import com.optermix.app.core.InboxItem
import com.optermix.app.core.Terminal

private val Card = Color(0xFF121B28)
private val Line = Color(0xFF233145)
private val Muted = Color(0xFF9FB0C3)
private val Warn = Color(0xFFF5B458)

@Composable
private fun Dot(color: Color) = Box(Modifier.size(9.dp).background(color, CircleShape))

/** The Hub's machines and their terminals, live. */
@Composable
fun HomeScreen(state: HomeState, onOpen: (Terminal) -> Unit, onHub: () -> Unit, onItem: (InboxItem) -> Unit, onSeen: (InboxItem) -> Unit) {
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
            if (state.inbox.isNotEmpty()) {
                // Needs You: who waits, and for what. Answering is typing in its terminal (Take control).
                Column(Modifier.fillMaxWidth().background(Card, RoundedCornerShape(14.dp)).border(1.dp, Warn.copy(alpha = 0.5f), RoundedCornerShape(14.dp)).padding(vertical = 10.dp).testTag("needs_you")) {
                    Text("Needs you · ${state.inbox.size}", color = Warn, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp))
                    for (item in state.inbox) {
                        Row(Modifier.fillMaxWidth().clickable { onItem(item) }.padding(horizontal = 16.dp, vertical = 10.dp).testTag("inbox_item"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Dot(Warn)
                            Column(Modifier.weight(1f)) {
                                Text(item.headline, color = Color.White, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                // The agent's own words (its report's `msg`), then which terminal.
                                if (item.msg.isNotBlank()) Text(item.msg, color = Color(0xFFE6EDF5), fontSize = 14.sp, fontFamily = FontFamily.Monospace, maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag("inbox_msg"))
                                if (item.title.isNotBlank()) Text(item.title, color = Muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            if (item.canMarkSeen) TextButton({ onSeen(item) }, Modifier.testTag("seen_button")) { Text("Mark seen") }
                        }
                    }
                }
            }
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

/** The screen's rows as one styled text; the cursor's cell is drawn inverted. */
private fun screenText(open: OpenTerminal): AnnotatedString = buildAnnotatedString {
    val fgDefault = Color(0xFFE6EDF5)
    val bgDefault = Color(0xFF05080D)
    open.screen.forEachIndexed { y, row ->
        if (y > 0) append('\n')
        val start = length
        for (s in row) {
            var fg = s.fg?.let { Color(0xFF000000 or it.toLong()) } ?: fgDefault
            var bg = s.bg?.let { Color(0xFF000000 or it.toLong()) }
            if (s.inverse) {
                val f = fg
                fg = bg ?: bgDefault
                bg = f
            }
            if (s.dim) fg = fg.copy(alpha = 0.6f)
            val decoration = listOfNotNull(TextDecoration.Underline.takeIf { s.underline }, TextDecoration.LineThrough.takeIf { s.strike })
            withStyle(SpanStyle(color = fg, background = bg ?: Color.Unspecified, fontWeight = if (s.bold) FontWeight.Bold else null, fontStyle = if (s.italic) FontStyle.Italic else null,
                textDecoration = if (decoration.isEmpty()) null else TextDecoration.combine(decoration))) { append(s.text) }
        }
        // The cursor (one cell; a wide character before it shifts it by a cell: good enough to see where typing goes).
        val cursor = open.cursor
        if (cursor != null && cursor.second == y && !open.ended) {
            while (length - start <= cursor.first) append(' ')
            addStyle(SpanStyle(color = bgDefault, background = if (open.control) Accent else Color(0xFF8493A6)), start + cursor.first, start + cursor.first + 1)
        }
    }
}

@Composable
private fun Key(label: String, tag: String, onClick: () -> Unit) {
    Box(Modifier.background(Card, RoundedCornerShape(8.dp)).border(1.dp, Line, RoundedCornerShape(8.dp)).clickable(onClick = onClick).padding(horizontal = 14.dp, vertical = 10.dp).testTag(tag), contentAlignment = Alignment.Center) {
        Text(label, color = Color.White, fontFamily = FontFamily.Monospace, fontSize = 14.sp)
    }
}

/**
 * One terminal. Watched until "Take control"; then a line typed below is sent with Enter, and the
 * keys row sends single keys. Nothing is sent while this device only watches (the Hub refuses it
 * too). The text is sized so the terminal's columns fit the screen's width where it can.
 */
@Composable
fun TerminalScreen(open: OpenTerminal, onBack: () -> Unit, onTake: () -> Unit, onRelease: () -> Unit, onType: (String) -> Unit) {
    BackHandler(onBack = onBack)
    var line by rememberSaveable { mutableStateOf("") }
    var ctrl by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().background(Color(0xFF05080D)).safeDrawingPadding().imePadding()) {
        Row(Modifier.fillMaxWidth().background(Ground).padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(onBack, Modifier.testTag("back_button")) { Text("‹ Back") }
            Text(open.label, color = Color.White, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            Text(if (!open.control && !open.ended && open.holder != null) "${open.note} · ${open.holder} controls it" else open.note, color = if (open.ended) Warn else if (open.control) Accent else Muted,
                fontSize = 13.sp, maxLines = 1, modifier = Modifier.testTag("terminal_note"))
            Text("${open.cols}×${open.rows}", color = Muted, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
            if (!open.ended) {
                if (open.control) OutlinedButton(onRelease, Modifier.testTag("release_button")) { Text("Release") }
                else Button(onTake, Modifier.testTag("take_button")) { Text("Take control") }
            }
        }
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            // A monospace cell is about 0.6 em wide: the size at which `cols` cells fill the width.
            val fit = with(LocalDensity.current) { ((maxWidth - 20.dp).toPx() / (open.cols * 0.602f)).toSp() }
            val size = fit.value.coerceIn(7f, 15f).sp
            Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).horizontalScroll(rememberScrollState()).padding(10.dp)) {
                Text(screenText(open), fontFamily = FontFamily.Monospace, fontSize = size, lineHeight = size * 1.3f, softWrap = false,
                    modifier = Modifier.testTag("terminal_text").semantics { contentDescription = open.text })
            }
        }
        if (open.control && !open.ended) {
            Row(Modifier.fillMaxWidth().background(Ground).horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Key("Esc", "key_esc") { onType(Keys.ESC) }
                Key("Tab", "key_tab") { onType(Keys.TAB) }
                Key(if (ctrl) "Ctrl ●" else "Ctrl", "key_ctrl") { ctrl = !ctrl }
                Key("^C", "key_ctrl_c") { onType(Keys.ctrl('c')!!) }
                Key("^D", "key_ctrl_d") { onType(Keys.ctrl('d')!!) }
                Key("←", "key_left") { onType(Keys.LEFT) }
                Key("↑", "key_up") { onType(Keys.UP) }
                Key("↓", "key_down") { onType(Keys.DOWN) }
                Key("→", "key_right") { onType(Keys.RIGHT) }
                Key("⌫", "key_backspace") { onType(Keys.BACKSPACE) }
                Key("⏎", "key_enter") { onType(Keys.ENTER) }
            }
            Row(Modifier.fillMaxWidth().background(Ground).padding(horizontal = 8.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                fun send() {
                    // With Ctrl on, a single letter is sent as its control character and nothing else.
                    val sent = if (ctrl && line.length == 1) Keys.ctrl(line[0]) else null
                    onType(sent ?: (line + Keys.ENTER))
                    line = ""
                    ctrl = false
                }
                OutlinedTextField(line, { line = it.take(2000) }, Modifier.weight(1f).testTag("input_line"), singleLine = true, placeholder = { Text(if (ctrl) "Ctrl + a letter" else "Type a line; Send adds Enter") },
                    textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii, imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(onSend = { send() }))
                Button({ send() }, Modifier.testTag("send_button")) { Text("Send") }
            }
        }
    }
}
