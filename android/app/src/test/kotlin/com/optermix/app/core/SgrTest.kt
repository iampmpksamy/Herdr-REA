package com.optermix.app.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The styled screen text is what libghostty-vt's formatter wrote for a real sample (S8 spike). */
class SgrTest {
    private val e = "\u001b"

    @Test
    fun readsTheFormattersOutput() {
        val styled = "plain $e[0m$e[1m$e[38;5;2mbold green$e[0m $e[0m$e[4m$e[38;5;196mred256 ul$e[0m\r\n" +
            "$e[0m$e[38;2;10;20;30m$e[48;2;200;100;50mtruecolor$e[0m $e[0m$e[7mrev$e[0m $e[0m$e[2m$e[3mital dim$e[0m\r\n" +
            "$e[0m$e[38;5;9mbright$e[0m x 😀"
        val rows = Sgr.parse(styled)
        assertEquals(3, rows.size)
        assertEquals(listOf("plain ", "bold green", " ", "red256 ul"), rows[0].map { it.text })
        assertEquals(Span("bold green", fg = 0x0DBC79, bold = true), rows[0][1])
        assertEquals(Span("red256 ul", fg = 0xFF0000, underline = true), rows[0][3])
        assertEquals(Span("truecolor", fg = 0x0A141E, bg = 0xC86432), rows[1][0])
        assertEquals(Span("rev", inverse = true), rows[1][2])
        assertEquals(Span("ital dim", dim = true, italic = true), rows[1][4])
        assertEquals(Span("bright", fg = 0xF14C4C), rows[2][0])
        assertEquals(" x 😀", rows[2][1].text)
        assertEquals(rows.joinToString("\n") { r -> r.joinToString("") { it.text } }, "plain bold green red256 ul\ntruecolor rev ital dim\nbright x 😀")
    }

    @Test
    fun otherEscapesAndControlsAreNeverShownOrActedOn() {
        // An OSC title, a cursor move, a bell and a stray ESC from a hostile program: text only.
        val rows = Sgr.parse("a$e]0;evil\u0007b$e[2Jc$e[1;31md\u0007${e}e\n\nlast")
        assertEquals("a0;evilbcd", rows[0].joinToString("") { it.text })
        assertEquals(Span("d", fg = 0xCD3131, bold = true), rows[0].first { it.text == "d" })
        assertTrue(rows[1].isEmpty())
        assertEquals("last", rows[2].single().text)
        assertEquals(listOf(emptyList<Span>()), Sgr.parse(""))
        // Broken colour parameters change nothing they do not fully say.
        assertNull(Sgr.parse("$e[38;2;1mx")[0][0].fg)
        assertEquals(0x00005F, Sgr.palette(17))
        assertEquals(0x080808, Sgr.palette(232))
        assertEquals(0xEEEEEE, Sgr.palette(255))
    }

    @Test
    fun keys() {
        assertEquals("\u0003", Keys.ctrl('c'))
        assertEquals("\u0004", Keys.ctrl('D'))
        assertEquals("\u001b", Keys.ctrl('['))
        assertNull(Keys.ctrl('1'))
        assertEquals("\u001b[A", Keys.UP)
    }
}
