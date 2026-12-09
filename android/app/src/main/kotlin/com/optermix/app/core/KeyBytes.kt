package com.optermix.app.core

/** A key that is not a character. */
enum class TermKey { ENTER, TAB, ESC, BACKSPACE, DELETE, INSERT, UP, DOWN, RIGHT, LEFT, HOME, END, PAGE_UP, PAGE_DOWN, F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12 }

/**
 * The bytes a terminal sends for a key, as xterm does (what programs expect from
 * `TERM=xterm-256color`). Plain Kotlin: the same for a hardware keyboard, the keys row and a
 * typed character. `appCursor` is the program's DECCKM mode, read from the terminal engine.
 */
object KeyBytes {
    private const val ESC = "\u001b"

    /** xterm's modifier number: 1 + shift 1 + alt 2 + ctrl 4; 1 means none. */
    private fun mod(shift: Boolean, alt: Boolean, ctrl: Boolean) = 1 + (if (shift) 1 else 0) + (if (alt) 2 else 0) + (if (ctrl) 4 else 0)

    /** `CSI 1 ; m X` with modifiers, else `SS3 X` (application mode) or `CSI X`. */
    private fun letter(final: Char, m: Int, ss3: Boolean) = if (m > 1) "$ESC[1;$m$final" else if (ss3) "${ESC}O$final" else "$ESC[$final"

    private fun tilde(n: Int, m: Int) = if (m > 1) "$ESC[$n;$m~" else "$ESC[$n~"

    fun special(key: TermKey, shift: Boolean = false, alt: Boolean = false, ctrl: Boolean = false, appCursor: Boolean = false): String {
        val m = mod(shift, alt, ctrl)
        return when (key) {
            TermKey.ENTER -> if (alt) "$ESC\r" else "\r"
            TermKey.TAB -> if (shift) "$ESC[Z" else "\t"
            TermKey.ESC -> ESC
            // Backspace is DEL; with Ctrl it is BS, with Alt it deletes a word in a shell (ESC DEL).
            TermKey.BACKSPACE -> (if (alt) ESC else "") + (if (ctrl) "\b" else "\u007f")
            TermKey.UP -> letter('A', m, appCursor)
            TermKey.DOWN -> letter('B', m, appCursor)
            TermKey.RIGHT -> letter('C', m, appCursor)
            TermKey.LEFT -> letter('D', m, appCursor)
            TermKey.HOME -> letter('H', m, appCursor)
            TermKey.END -> letter('F', m, appCursor)
            TermKey.INSERT -> tilde(2, m)
            TermKey.DELETE -> tilde(3, m)
            TermKey.PAGE_UP -> tilde(5, m)
            TermKey.PAGE_DOWN -> tilde(6, m)
            TermKey.F1 -> letter('P', m, true)
            TermKey.F2 -> letter('Q', m, true)
            TermKey.F3 -> letter('R', m, true)
            TermKey.F4 -> letter('S', m, true)
            TermKey.F5 -> tilde(15, m)
            TermKey.F6 -> tilde(17, m)
            TermKey.F7 -> tilde(18, m)
            TermKey.F8 -> tilde(19, m)
            TermKey.F9 -> tilde(20, m)
            TermKey.F10 -> tilde(21, m)
            TermKey.F11 -> tilde(23, m)
            TermKey.F12 -> tilde(24, m)
        }
    }

    /**
     * A character with Ctrl and/or Alt held: Ctrl gives its control character (`c` to 0x03),
     * Alt puts ESC before it. Null when Ctrl has no meaning for this character (nothing is sent).
     */
    fun modified(c: Char, ctrl: Boolean, alt: Boolean): String? {
        val base = if (!ctrl) c.toString() else when (c) {
            in 'a'..'z' -> (c.code - 'a'.code + 1).toChar().toString()
            in 'A'..'Z' -> (c.code - 'A'.code + 1).toChar().toString()
            ' ', '@', '2' -> "\u0000"
            '[', '3' -> ESC
            '\\', '4' -> "\u001c"
            ']', '5' -> "\u001d"
            '^', '6' -> "\u001e"
            '_', '/', '7', '-' -> "\u001f"
            '?', '8' -> "\u007f"
            else -> return null
        }
        return if (alt) ESC + base else base
    }

    /** Text from a keyboard as terminal input: a line break is Enter. */
    fun typed(text: String): String = text.replace("\r\n", "\r").replace('\n', '\r')
}

/**
 * Direct typing through a text field (the on-screen keyboard only talks to one). The field
 * starts with a cushion of spaces, so Backspace always has something to take; each change of the
 * field is turned into terminal input: a DEL for every character taken from its end, then what
 * was put there. A keyboard that replaces a word it "corrected" therefore corrects the line in
 * the terminal as well. Plain Kotlin (tested on the JVM).
 */
object DirectTyping {
    const val CUSHION = 32

    /** `deletes` DELs, then `added` (before Enter and Ctrl are applied); `reset`: put the cushion back. */
    data class Change(val deletes: Int, val added: String, val reset: Boolean)

    fun change(old: String, new: String): Change {
        if (new == old) return Change(0, "", false)
        val same = old.commonPrefixWith(new).length
        val change = if (same >= CUSHION || old.startsWith(new)) {
            Change(old.length - same, new.substring(same), false)
        } else {
            // The keyboard replaced the whole field: only what was typed after the cushion is
            // taken back (never more), and the cushion is put back.
            Change((old.length - CUSHION).coerceAtLeast(0), new.trimStart(' '), true)
        }
        // Put back when it runs low, after a line, and before the field grows long.
        return change.copy(reset = change.reset || new.length < CUSHION / 2 || new.length > 400 || new.contains('\n'))
    }

    /** The bytes of a change; `ctrl` (the keys row's Ctrl) applies to one typed character. */
    fun bytes(change: Change, ctrl: Boolean): String {
        val typed = (if (ctrl && change.added.length == 1) KeyBytes.modified(change.added[0], ctrl = true, alt = false) else null) ?: KeyBytes.typed(change.added)
        return "\u007f".repeat(change.deletes) + typed
    }
}
