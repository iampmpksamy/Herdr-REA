package com.optermix.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.layout.defaultMinSize
import android.content.res.Configuration
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isAltPressed
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.TextFieldValue
import com.optermix.app.core.DirectTyping
import com.optermix.app.core.KeyBytes
import com.optermix.app.core.TermKey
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
fun HomeScreen(
    state: HomeState, onOpen: (Terminal) -> Unit, onHub: () -> Unit, onItem: (InboxItem) -> Unit, onSeen: (InboxItem) -> Unit,
    modifier: Modifier = Modifier,
    /** The terminal shown beside the list (two-pane layout): its row is marked. */
    selected: String? = null,
) {
    Box(modifier.fillMaxSize().background(Ground).safeDrawingPadding().testTag("home"), contentAlignment = Alignment.TopCenter) {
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
                        Row(Modifier.fillMaxWidth().background(if (t.ref == selected) Accent.copy(alpha = 0.12f) else Color.Transparent).clickable { onOpen(t) }.padding(horizontal = 16.dp, vertical = 12.dp).testTag("terminal"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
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

/** One key of the keys row: a button at least 48 dp each way, read out by its name (`spoken`). */
@Composable
private fun Key(label: String, tag: String, spoken: String = label, onClick: () -> Unit) {
    Box(
        Modifier.defaultMinSize(minWidth = 48.dp, minHeight = 48.dp).background(Card, RoundedCornerShape(8.dp)).border(1.dp, Line, RoundedCornerShape(8.dp))
            .clickable(role = Role.Button, onClickLabel = spoken, onClick = onClick).semantics { contentDescription = spoken }.padding(horizontal = 14.dp, vertical = 10.dp).testTag(tag),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = Color.White, fontFamily = FontFamily.Monospace, fontSize = 14.sp)
    }
}

/** A hardware key that is not a character, as the terminal knows it. */
private fun termKey(key: Key): TermKey? = when (key) {
    Key.Enter, Key.NumPadEnter -> TermKey.ENTER
    Key.Tab -> TermKey.TAB
    Key.Escape -> TermKey.ESC
    Key.Backspace -> TermKey.BACKSPACE
    Key.Delete -> TermKey.DELETE
    Key.Insert -> TermKey.INSERT
    Key.DirectionUp -> TermKey.UP
    Key.DirectionDown -> TermKey.DOWN
    Key.DirectionRight -> TermKey.RIGHT
    Key.DirectionLeft -> TermKey.LEFT
    Key.MoveHome -> TermKey.HOME
    Key.MoveEnd -> TermKey.END
    Key.PageUp -> TermKey.PAGE_UP
    Key.PageDown -> TermKey.PAGE_DOWN
    Key.F1 -> TermKey.F1
    Key.F2 -> TermKey.F2
    Key.F3 -> TermKey.F3
    Key.F4 -> TermKey.F4
    Key.F5 -> TermKey.F5
    Key.F6 -> TermKey.F6
    Key.F7 -> TermKey.F7
    Key.F8 -> TermKey.F8
    Key.F9 -> TermKey.F9
    Key.F10 -> TermKey.F10
    Key.F11 -> TermKey.F11
    Key.F12 -> TermKey.F12
    else -> null
}

/**
 * A key of a hardware keyboard as terminal input, or null when it is a plain character (the
 * text field takes that, and its change is sent as text) or not a key for the terminal (Back).
 */
private fun hardwareBytes(e: KeyEvent, appCursor: Boolean): String? {
    termKey(e.key)?.let { return KeyBytes.special(it, e.isShiftPressed, e.isAltPressed, e.isCtrlPressed, appCursor) }
    if (!e.isCtrlPressed && !e.isAltPressed) return null
    // The character this key gives without Ctrl and Alt (Ctrl+C is "c" with Ctrl).
    val native = e.nativeKeyEvent
    val c = native.getUnicodeChar(native.metaState and (android.view.KeyEvent.META_CTRL_MASK or android.view.KeyEvent.META_ALT_MASK).inv())
    if (c <= 0 || c > 0xFFFF) return null
    // Ctrl with a character it has no meaning for sends nothing, and types nothing either.
    return KeyBytes.modified(c.toChar(), e.isCtrlPressed, e.isAltPressed) ?: ""
}

/**
 * Direct typing: every key goes to the terminal as it is pressed, from the on-screen keyboard or
 * a hardware one (core/KeyBytes.kt, `DirectTyping`). Nothing typed is shown here: the terminal
 * echoes it.
 */
@Composable
private fun DirectInput(open: OpenTerminal, ctrl: Boolean, onCtrlUsed: () -> Unit, onType: (String) -> Unit, focus: FocusRequester, modifier: Modifier = Modifier) {
    val rest = remember { TextFieldValue(" ".repeat(DirectTyping.CUSHION), TextRange(DirectTyping.CUSHION)) }
    var value by remember { mutableStateOf(rest) }
    BasicTextField(
        value = value,
        onValueChange = { new ->
            val change = DirectTyping.change(value.text, new.text)
            val bytes = DirectTyping.bytes(change, ctrl)
            if (ctrl && change.added.isNotEmpty()) onCtrlUsed()
            if (bytes.isNotEmpty()) onType(bytes)
            value = if (change.reset) rest else new
        },
        modifier = modifier.focusRequester(focus).testTag("direct_input").semantics { contentDescription = "Keys typed here go straight to the terminal" }.onPreviewKeyEvent { e ->
            if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
            val bytes = hardwareBytes(e, open.appCursor) ?: return@onPreviewKeyEvent false
            if (bytes.isNotEmpty()) onType(bytes)
            true
        },
        // A password field: the keyboard does not predict, correct or remember what is typed.
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.None),
        textStyle = TextStyle(color = Color.Transparent, fontSize = 14.sp),
        cursorBrush = SolidColor(Color.Transparent),
        decorationBox = { field ->
            Box(Modifier.fillMaxWidth().background(Card, RoundedCornerShape(8.dp)).border(1.dp, Accent.copy(alpha = 0.6f), RoundedCornerShape(8.dp)).padding(horizontal = 14.dp, vertical = 12.dp), contentAlignment = Alignment.CenterStart) {
                Box(Modifier.size(1.dp)) { field() }
                Text(if (ctrl) "Ctrl + the next key" else "Keys go straight to the terminal", color = Muted, fontSize = 14.sp)
            }
        },
    )
}

/**
 * One terminal. Watched until "Take control"; then it is typed into, either key by key (Direct:
 * the default with a hardware keyboard) or a line at a time (Line: Send adds Enter), and the
 * keys row sends single keys. Nothing is sent while this device only watches (the Hub refuses it
 * too). The text is sized so the terminal's columns fit the width where it can. `pane` is the
 * right half of the two-pane layout: the list stays beside it.
 */
@Composable
fun TerminalScreen(open: OpenTerminal, onBack: () -> Unit, onTake: () -> Unit, onRelease: () -> Unit, onType: (String) -> Unit, modifier: Modifier = Modifier, pane: Boolean = false) {
    BackHandler(onBack = onBack)
    val hardware = LocalConfiguration.current.keyboard == Configuration.KEYBOARD_QWERTY
    var line by rememberSaveable { mutableStateOf("") }
    var ctrl by rememberSaveable { mutableStateOf(false) }
    var direct by rememberSaveable(open.ref) { mutableStateOf(hardware) }
    val focus = remember { FocusRequester() }
    val typing = open.control && !open.ended
    // Direct typing takes the keys as soon as this device controls the terminal.
    LaunchedEffect(typing, direct) { if (typing && direct) runCatching { focus.requestFocus() } }
    Column(modifier.fillMaxSize().background(Color(0xFF05080D)).safeDrawingPadding().imePadding().testTag("terminal_pane")) {
        // The header. On a narrow screen (a phone) it takes two lines, so that the button always
        // has its room: the name and the button, then who controls the terminal and its size.
        // (On one line the note was measured first and left the button a sliver.)
        BoxWithConstraints(Modifier.fillMaxWidth().background(Ground)) {
            val narrow = maxWidth < 600.dp
            val note = if (!open.control && !open.ended && open.holder != null) "${open.note} · ${open.holder} controls it" else open.note
            val noteColor = if (open.ended) Warn else if (open.control) Accent else Muted

            @Composable
            fun Action() {
                if (!open.ended) {
                    if (open.control) OutlinedButton(onRelease, Modifier.testTag("release_button")) { Text("Release", maxLines = 1, softWrap = false) }
                    else Button(onTake, Modifier.testTag("take_button")) { Text("Take control", maxLines = 1, softWrap = false) }
                }
            }
            if (narrow) {
                Column(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        TextButton(onBack, Modifier.testTag("back_button")) { Text(if (pane) "✕ Close" else "‹ Back") }
                        Text(open.label, color = Color.White, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).testTag("terminal_label"))
                        Action()
                    }
                    Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(note, color = noteColor, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).testTag("terminal_note"))
                        Text("${open.cols}×${open.rows}", color = Muted, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
                    }
                }
            } else {
                Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TextButton(onBack, Modifier.testTag("back_button")) { Text(if (pane) "✕ Close" else "‹ Back") }
                    Text(open.label, color = Color.White, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).testTag("terminal_label"))
                    // The note gives way before the button does.
                    Text(note, color = noteColor, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false).testTag("terminal_note"))
                    Text("${open.cols}×${open.rows}", color = Muted, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
                    Action()
                }
            }
        }
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            // A monospace cell is about 0.6 em wide: the size at which `cols` cells fill the width.
            val fit = with(LocalDensity.current) { ((maxWidth - 20.dp).toPx() / (open.cols * 0.602f)).toSp() }
            val size = fit.value.coerceIn(7f, 15f).sp
            // A tap on the screen brings the keys here (and the on-screen keyboard, if there is no other).
            // (A plain tap detector: `clickable` would fold the screen's text into one button for accessibility.)
            Box(Modifier.fillMaxSize().pointerInput(typing, direct) { if (typing && direct) detectTapGestures { runCatching { focus.requestFocus() } } }
                .verticalScroll(rememberScrollState()).horizontalScroll(rememberScrollState()).padding(10.dp)) {
                Text(screenText(open), fontFamily = FontFamily.Monospace, fontSize = size, lineHeight = size * 1.3f, softWrap = false,
                    modifier = Modifier.testTag("terminal_text").semantics { contentDescription = open.text })
            }
        }
        if (typing) {
            Row(Modifier.fillMaxWidth().background(Ground).horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                fun key(k: TermKey) = onType(KeyBytes.special(k, appCursor = open.appCursor))
                Key(if (direct) "Direct ●" else "Line", "key_mode", if (direct) "Typing key by key. Switch to a line at a time" else "Typing a line at a time. Switch to key by key") { direct = !direct; ctrl = false }
                Key("Esc", "key_esc", "Escape") { key(TermKey.ESC) }
                Key("Tab", "key_tab") { key(TermKey.TAB) }
                Key(if (ctrl) "Ctrl ●" else "Ctrl", "key_ctrl", if (ctrl) "Control, on for the next key" else "Control") { ctrl = !ctrl }
                Key("^C", "key_ctrl_c", "Control C") { onType(Keys.ctrl('c')!!) }
                Key("^D", "key_ctrl_d", "Control D") { onType(Keys.ctrl('d')!!) }
                Key("←", "key_left", "Left") { key(TermKey.LEFT) }
                Key("↑", "key_up", "Up") { key(TermKey.UP) }
                Key("↓", "key_down", "Down") { key(TermKey.DOWN) }
                Key("→", "key_right", "Right") { key(TermKey.RIGHT) }
                Key("Home", "key_home") { key(TermKey.HOME) }
                Key("End", "key_end") { key(TermKey.END) }
                Key("PgUp", "key_pgup", "Page up") { key(TermKey.PAGE_UP) }
                Key("PgDn", "key_pgdn", "Page down") { key(TermKey.PAGE_DOWN) }
                Key("⌫", "key_backspace", "Backspace") { key(TermKey.BACKSPACE) }
                Key("⏎", "key_enter", "Enter") { key(TermKey.ENTER) }
            }
            Row(Modifier.fillMaxWidth().background(Ground).padding(horizontal = 8.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (direct) {
                    DirectInput(open, ctrl, { ctrl = false }, onType, focus, Modifier.weight(1f))
                } else {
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
}

/** The right half of the two-pane layout while no terminal is open. */
@Composable
fun EmptyPane(modifier: Modifier = Modifier) {
    Box(modifier.background(Color(0xFF05080D)).testTag("empty_pane"), contentAlignment = Alignment.Center) {
        Text("Pick a terminal on the left to watch it here.", color = Muted, fontSize = 15.sp)
    }
}
