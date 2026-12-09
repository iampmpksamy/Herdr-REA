package com.optermix.app.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class KeyBytesTest {
    private val esc = "\u001b"

    @Test
    fun specialKeysAreXtermSequences() {
        assertEquals(listOf("\r", "\t", esc, "\u007f"), listOf(TermKey.ENTER, TermKey.TAB, TermKey.ESC, TermKey.BACKSPACE).map { KeyBytes.special(it) })
        assertEquals(listOf("$esc[A", "$esc[B", "$esc[C", "$esc[D", "$esc[H", "$esc[F"), listOf(TermKey.UP, TermKey.DOWN, TermKey.RIGHT, TermKey.LEFT, TermKey.HOME, TermKey.END).map { KeyBytes.special(it) })
        // A full-screen program (vim, less) asks for application cursor keys: SS3, not CSI.
        assertEquals(listOf("${esc}OA", "${esc}OD", "${esc}OH"), listOf(TermKey.UP, TermKey.LEFT, TermKey.HOME).map { KeyBytes.special(it, appCursor = true) })
        assertEquals(listOf("$esc[2~", "$esc[3~", "$esc[5~", "$esc[6~"), listOf(TermKey.INSERT, TermKey.DELETE, TermKey.PAGE_UP, TermKey.PAGE_DOWN).map { KeyBytes.special(it) })
        assertEquals(listOf("${esc}OP", "${esc}OS", "$esc[15~", "$esc[24~"), listOf(TermKey.F1, TermKey.F4, TermKey.F5, TermKey.F12).map { KeyBytes.special(it) })
    }

    @Test
    fun modifiersUseXtermsNumbers() {
        // Ctrl+Right (a word forward in a shell), Shift+Up, Ctrl+Alt+Left; modifiers win over application mode.
        assertEquals("$esc[1;5C", KeyBytes.special(TermKey.RIGHT, ctrl = true))
        assertEquals("$esc[1;2A", KeyBytes.special(TermKey.UP, shift = true, appCursor = true))
        assertEquals("$esc[1;7D", KeyBytes.special(TermKey.LEFT, ctrl = true, alt = true))
        assertEquals("$esc[3;5~", KeyBytes.special(TermKey.DELETE, ctrl = true))
        assertEquals("$esc[1;2P", KeyBytes.special(TermKey.F1, shift = true))
        assertEquals("$esc[Z", KeyBytes.special(TermKey.TAB, shift = true))
        assertEquals(listOf("\b", "$esc\u007f"), listOf(KeyBytes.special(TermKey.BACKSPACE, ctrl = true), KeyBytes.special(TermKey.BACKSPACE, alt = true)))
    }

    @Test
    fun ctrlAndAltWithACharacter() {
        assertEquals(listOf("\u0003", "\u0003", "\u0004", "\u001a"), listOf(KeyBytes.modified('c', true, false), KeyBytes.modified('C', true, false), KeyBytes.modified('d', true, false), KeyBytes.modified('z', true, false)))
        assertEquals(listOf("\u0000", esc, "\u001c", "\u001d", "\u001f", "\u007f"), listOf(' ', '[', '\\', ']', '_', '?').map { KeyBytes.modified(it, true, false) })
        // Alt+b (a word back in a shell), Ctrl+Alt+c.
        assertEquals(listOf("${esc}b", "$esc\u0003"), listOf(KeyBytes.modified('b', false, true), KeyBytes.modified('c', true, true)))
        // Ctrl with a character it has no meaning for sends nothing (never the bare character).
        assertNull(KeyBytes.modified('é', true, false))
        assertEquals("ls -la\r", KeyBytes.typed("ls -la\n"))
    }

    @Test
    fun directTypingSendsTheDifferenceOfTheField() {
        val rest = " ".repeat(DirectTyping.CUSHION)
        fun bytes(old: String, new: String, ctrl: Boolean = false) = DirectTyping.change(rest + old, if (new == "\u0000") "" else rest + new).let { DirectTyping.bytes(it, ctrl) to it.reset }
        val del = "\u007f"
        // A character at a time, as it is pressed; a line break is Enter and puts the cushion back.
        assertEquals("l" to false, bytes("", "l"))
        assertEquals("s" to false, bytes("l", "ls"))
        assertEquals("\r" to true, bytes("ls", "ls\n"))
        // Backspace over what was typed, and at the start (into the cushion): one DEL each.
        assertEquals(del to false, bytes("ls", "l"))
        assertEquals(del to false, DirectTyping.change(rest, rest.dropLast(1)).let { DirectTyping.bytes(it, false) to it.reset })
        assertEquals(true, DirectTyping.change(" ".repeat(16), " ".repeat(15)).reset)
        // The keyboard "corrects" a word: the terminal's line is corrected the same way.
        assertEquals("$del${del}he" to false, bytes("teh", "the"))
        // The keys row's Ctrl applies to the one next character.
        assertEquals("\u0003" to false, bytes("", "c", ctrl = true))
        // A keyboard that replaces the whole field takes back only what was typed, never the shell's line beyond it.
        assertEquals(DirectTyping.Change(3, "foo", true), DirectTyping.change(rest + "abc", "foo"))
        assertEquals(DirectTyping.Change(0, "", false), DirectTyping.change(rest, rest))
    }
}
