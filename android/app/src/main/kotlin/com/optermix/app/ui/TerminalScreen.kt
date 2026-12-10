package com.optermix.app.ui

import android.content.res.Configuration
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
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
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.optermix.app.OpenTerminal
import com.optermix.app.core.DirectTyping
import com.optermix.app.core.InboxItem
import com.optermix.app.core.KeyBytes
import com.optermix.app.core.Keys
import com.optermix.app.core.TermKey
import com.optermix.app.core.Terminal

/** The screen's rows as one styled text; the cursor's cell is drawn inverted. */
private fun screenText(open: OpenTerminal): AnnotatedString = buildAnnotatedString {
    open.screen.forEachIndexed { y, row ->
        if (y > 0) append('\n')
        val start = length
        for (s in row) {
            var fg = s.fg?.let { Color(0xFF000000 or it.toLong()) } ?: TermInk
            var bg = s.bg?.let { Color(0xFF000000 or it.toLong()) }
            if (s.inverse) {
                val f = fg
                fg = bg ?: TermGround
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
            addStyle(SpanStyle(color = TermGround, background = if (open.control) Accent else Faint), start + cursor.first, start + cursor.first + 1)
        }
    }
}

/** One key of the keys row: a button at least 48 dp wide, read out by its name (`spoken`). `lit`: the key is on. */
@Composable
private fun Key(label: String, tag: String, spoken: String = label, lit: Boolean = false, onClick: () -> Unit) {
    Box(
        Modifier.defaultMinSize(minWidth = 52.dp, minHeight = 48.dp).clip(RoundedCornerShape(9.dp)).background(if (lit) Accent else KeyFace).border(1.dp, if (lit) Accent else LineStrong, RoundedCornerShape(9.dp))
            .clickable(role = Role.Button, onClickLabel = spoken, onClick = onClick).semantics { contentDescription = spoken }.padding(horizontal = 12.dp, vertical = 10.dp).testTag(tag),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = if (lit) OnAccent else Ink, fontSize = 13.sp, fontWeight = if (lit) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1, softWrap = false)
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
            Box(Modifier.fillMaxWidth().height(48.dp).background(Card, RoundedCornerShape(12.dp)).border(1.dp, Accent.copy(alpha = 0.6f), RoundedCornerShape(12.dp)).padding(horizontal = 14.dp), contentAlignment = Alignment.CenterStart) {
                Box(Modifier.size(1.dp)) { field() }
                Text(if (ctrl) "Ctrl + the next key" else "Keys go straight to the terminal", color = Muted, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
 *
 * `siblings` are the terminals of the same space, shown as tabs (a tap watches that one);
 * `asking` is this terminal's Needs You item, shown above the keys.
 */
@Composable
fun TerminalScreen(
    open: OpenTerminal, onBack: () -> Unit, onTake: () -> Unit, onRelease: () -> Unit, onType: (String) -> Unit, modifier: Modifier = Modifier, pane: Boolean = false,
    siblings: List<Terminal> = emptyList(), tabNames: Map<String, String> = emptyMap(), onSwitch: (Terminal) -> Unit = {}, asking: InboxItem? = null,
) {
    BackHandler(onBack = onBack)
    val hardware = LocalConfiguration.current.keyboard == Configuration.KEYBOARD_QWERTY
    var line by rememberSaveable { mutableStateOf("") }
    var ctrl by rememberSaveable { mutableStateOf(false) }
    var direct by rememberSaveable(open.ref) { mutableStateOf(hardware) }
    val focus = remember { FocusRequester() }
    val typing = open.control && !open.ended
    // Direct typing takes the keys as soon as this device controls the terminal.
    LaunchedEffect(typing, direct) { if (typing && direct) runCatching { focus.requestFocus() } }
    Column(modifier.fillMaxSize().background(TermGround).safeDrawingPadding().imePadding().testTag("terminal_pane")) {
        // The header: the way back, the terminal's name over who controls it, and Release while
        // this device controls it. ("Take control" has its own bar at the bottom, so that it
        // never fights the name for room on a phone.)
        val note = if (!open.control && !open.ended && open.holder != null) "${open.note} · ${open.holder} controls it" else open.note
        val noteColor = if (open.ended) WarnText else if (open.control) Accent else Muted
        Row(Modifier.fillMaxWidth().background(Ground).padding(start = 6.dp, end = 12.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            SquareButton(if (pane) Icons.Close else Icons.ChevronLeft, if (pane) "Close" else "Back", onBack, Modifier.testTag("back_button"), container = Color.Transparent)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(open.label, color = Ink, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag("terminal_label"))
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(note, color = noteColor, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false).testTag("terminal_note"))
                    Text("${open.cols}×${open.rows}", color = Faint, fontSize = 11.sp, fontFamily = FontFamily.Monospace, maxLines = 1, softWrap = false)
                }
            }
            if (typing) QuietButton("Release", onRelease, Modifier.testTag("release_button"))
        }
        // The other terminals of the same space, as tabs.
        if (siblings.size > 1) {
            Row(Modifier.fillMaxWidth().background(Ground).horizontalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (t in siblings) {
                    val here = t.ref == open.ref
                    val dot = when (t.agentState) {
                        "needs" -> Warn
                        "error" -> Bad
                        "working" -> Info
                        "done" -> Ok
                        else -> null
                    }
                    Row(
                        Modifier.height(40.dp).clip(RoundedCornerShape(9.dp)).background(if (here) KeyFace else Color.Transparent).border(1.dp, if (here) LineStrong else Color.Transparent, RoundedCornerShape(9.dp))
                            .selectable(selected = here, role = Role.Tab) { if (!here) onSwitch(t) }.padding(horizontal = 12.dp).testTag("terminal_tab"),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        if (dot != null) Dot(dot, 7.dp)
                        Text(t.tabId?.let { tabNames[it] }?.takeIf { it.isNotBlank() } ?: t.label, color = if (here) Ink else Color(0xFFB4B6BC), fontSize = 14.sp, maxLines = 1, softWrap = false)
                    }
                }
            }
        }
        Hairline()
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            // A monospace cell is about 0.6 em wide: the size at which `cols` cells fill the width.
            val fit = with(LocalDensity.current) { ((maxWidth - 24.dp).toPx() / (open.cols * 0.602f)).toSp() }
            val size = fit.value.coerceIn(7f, 15f).sp
            // A tap on the screen brings the keys here (and the on-screen keyboard, if there is no other).
            // (A plain tap detector: `clickable` would fold the screen's text into one button for accessibility.)
            Box(Modifier.fillMaxSize().pointerInput(typing, direct) { if (typing && direct) detectTapGestures { runCatching { focus.requestFocus() } } }
                .verticalScroll(rememberScrollState()).horizontalScroll(rememberScrollState()).padding(12.dp)) {
                Text(screenText(open), fontFamily = FontFamily.Monospace, fontSize = size, lineHeight = size * 1.35f, softWrap = false,
                    modifier = Modifier.testTag("terminal_text").semantics { contentDescription = open.text })
            }
        }
        // The agent in this terminal waits for the person: its own words, and where the answer goes.
        if (asking != null && !open.ended) {
            Column(Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, bottom = 10.dp).background(WarnGround, RoundedCornerShape(14.dp)).border(1.dp, WarnLine, RoundedCornerShape(14.dp)).padding(12.dp).testTag("asking"), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(asking.headline, color = WarnText, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (asking.msg.isNotBlank()) Text(asking.msg, color = Ink, fontSize = 13.sp, lineHeight = 19.sp, fontFamily = FontFamily.Monospace, maxLines = 3, overflow = TextOverflow.Ellipsis)
                Text(if (typing) "Answer it here: what you type goes to the terminal." else "Take control, then answer it in the terminal.", color = WarnDim, fontSize = 12.sp)
            }
        }
        if (!typing && !open.ended) {
            // Watching: typing is off until this device takes control.
            Column(Modifier.fillMaxWidth().background(KeysBar)) {
                Box(Modifier.fillMaxWidth().height(1.dp).background(KeysLine))
                Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Icon(Icons.Eye, null, Modifier.size(18.dp), tint = Muted)
                    Text("Typing is off while you watch. Nothing you type is queued.", color = Muted, fontSize = 13.sp, lineHeight = 18.sp, modifier = Modifier.weight(1f))
                    // Off until the stream is open: before that there is nothing to ask control on.
                    PrimaryButton("Take control", onTake, Modifier.testTag("take_button"), enabled = open.live, height = 44.dp)
                }
            }
        }
        if (typing) {
            Column(Modifier.fillMaxWidth().background(KeysBar)) {
                Box(Modifier.fillMaxWidth().height(1.dp).background(KeysLine))
                Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 10.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    fun key(k: TermKey) = onType(KeyBytes.special(k, appCursor = open.appCursor))
                    Key(if (direct) "Direct ●" else "Line", "key_mode", if (direct) "Typing key by key. Switch to a line at a time" else "Typing a line at a time. Switch to key by key", lit = direct) { direct = !direct; ctrl = false }
                    Key("Esc", "key_esc", "Escape") { key(TermKey.ESC) }
                    Key("Tab", "key_tab") { key(TermKey.TAB) }
                    Key(if (ctrl) "Ctrl ●" else "Ctrl", "key_ctrl", if (ctrl) "Control, on for the next key" else "Control", lit = ctrl) { ctrl = !ctrl }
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
                Row(Modifier.fillMaxWidth().padding(start = 10.dp, end = 10.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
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
                        OutlinedTextField(
                            line, { line = it.take(2000) }, Modifier.weight(1f).testTag("input_line"), singleLine = true, shape = RoundedCornerShape(12.dp),
                            placeholder = { Text(if (ctrl) "Ctrl + a letter" else "Type a line; Send adds Enter", color = Faint, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                            textStyle = TextStyle(color = Ink, fontSize = 14.sp, fontFamily = FontFamily.Monospace),
                            colors = OutlinedTextFieldDefaults.colors(focusedContainerColor = Card, unfocusedContainerColor = Card, focusedBorderColor = Accent, unfocusedBorderColor = LineStrong, cursorColor = Accent, focusedTextColor = Ink, unfocusedTextColor = Ink),
                            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii, imeAction = ImeAction.Send),
                            keyboardActions = KeyboardActions(onSend = { send() }),
                        )
                        PrimaryButton("Send", { send() }, Modifier.testTag("send_button"), height = 52.dp)
                    }
                }
            }
        }
    }
}

/** The right half of the two-pane layout while no terminal is open. */
@Composable
fun EmptyPane(modifier: Modifier = Modifier) {
    Box(modifier.background(TermGround).testTag("empty_pane"), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            IconTile(Icons.Prompt, Accent, 52.dp)
            Text("Pick a space on the left to watch its terminal here.", color = Muted, fontSize = 15.sp)
        }
    }
}
