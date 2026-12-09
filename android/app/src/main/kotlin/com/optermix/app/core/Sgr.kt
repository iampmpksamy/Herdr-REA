package com.optermix.app.core

/** A run of screen text with one look. Colours are 0xRRGGBB, null for the terminal's default. */
data class Span(
    val text: String, val fg: Int? = null, val bg: Int? = null, val bold: Boolean = false, val dim: Boolean = false,
    val italic: Boolean = false, val underline: Boolean = false, val inverse: Boolean = false, val strike: Boolean = false,
)

/**
 * Reads the styled screen text libghostty-vt's formatter writes (`Vt.styled`): text, rows
 * separated by CR LF, and SGR sequences (`ESC [ ... m`) only. Anything else that starts with ESC
 * is dropped, never shown and never acted on: the bytes came from a program on some machine.
 */
object Sgr {
    private val BASE = intArrayOf(0x000000, 0xCD3131, 0x0DBC79, 0xE5E510, 0x2472C8, 0xBC3FBC, 0x11A8CD, 0xE5E5E5, 0x666666, 0xF14C4C, 0x23D18B, 0xF5F543, 0x3B8EEA, 0xD670D6, 0x29B8DB, 0xFFFFFF)

    /** The xterm 256-colour palette. */
    fun palette(n: Int): Int = when (n) {
        in 0..15 -> BASE[n]
        in 16..231 -> {
            val i = n - 16
            fun level(v: Int) = if (v == 0) 0 else 55 + 40 * v
            (level(i / 36) shl 16) or (level(i / 6 % 6) shl 8) or level(i % 6)
        }
        in 232..255 -> (8 + 10 * (n - 232)).let { (it shl 16) or (it shl 8) or it }
        else -> 0xE5E5E5
    }

    /** The screen as rows of spans. */
    fun parse(styled: String): List<List<Span>> {
        val rows = ArrayList<List<Span>>()
        var row = ArrayList<Span>()
        var look = Span("")
        val text = StringBuilder()
        fun flush() {
            if (text.isNotEmpty()) {
                row.add(look.copy(text = text.toString()))
                text.clear()
            }
        }
        var i = 0
        while (i < styled.length) {
            val c = styled[i]
            when {
                c == '\u001b' -> {
                    flush()
                    if (i + 1 < styled.length && styled[i + 1] == '[') {
                        // CSI: parameters up to the final byte (0x40..0x7e). Only 'm' is read.
                        var j = i + 2
                        while (j < styled.length && styled[j].code !in 0x40..0x7e) j++
                        if (j < styled.length && styled[j] == 'm') look = apply(look, styled.substring(i + 2, j))
                        i = j
                    } else {
                        // Another escape sequence: skip its introducer (the formatter emits none).
                        i++
                    }
                }
                c == '\r' -> {}
                c == '\n' -> {
                    flush()
                    rows.add(row)
                    row = ArrayList()
                }
                c.code < 0x20 || c.code == 0x7f -> {}
                else -> text.append(c)
            }
            i++
        }
        flush()
        if (row.isNotEmpty() || rows.isEmpty()) rows.add(row)
        return rows
    }

    private fun apply(from: Span, params: String): Span {
        val p = params.split(';', ':').map { it.toIntOrNull() ?: 0 }.ifEmpty { listOf(0) }
        var s = from
        var k = 0
        while (k < p.size) {
            when (val n = p[k]) {
                0 -> s = Span("")
                1 -> s = s.copy(bold = true)
                2 -> s = s.copy(dim = true)
                3 -> s = s.copy(italic = true)
                4 -> s = s.copy(underline = true)
                7 -> s = s.copy(inverse = true)
                9 -> s = s.copy(strike = true)
                22 -> s = s.copy(bold = false, dim = false)
                23 -> s = s.copy(italic = false)
                24 -> s = s.copy(underline = false)
                27 -> s = s.copy(inverse = false)
                29 -> s = s.copy(strike = false)
                in 30..37 -> s = s.copy(fg = palette(n - 30))
                39 -> s = s.copy(fg = null)
                in 40..47 -> s = s.copy(bg = palette(n - 40))
                49 -> s = s.copy(bg = null)
                in 90..97 -> s = s.copy(fg = palette(n - 90 + 8))
                in 100..107 -> s = s.copy(bg = palette(n - 100 + 8))
                38, 48 -> {
                    val colour = when (p.getOrNull(k + 1)) {
                        5 -> p.getOrNull(k + 2)?.let { palette(it.coerceIn(0, 255)) }.also { k += 2 }
                        2 -> if (k + 4 < p.size) ((p[k + 2].coerceIn(0, 255) shl 16) or (p[k + 3].coerceIn(0, 255) shl 8) or p[k + 4].coerceIn(0, 255)).also { k += 4 } else null.also { k = p.size }
                        else -> null
                    }
                    if (colour != null) s = if (n == 38) s.copy(fg = colour) else s.copy(bg = colour)
                }
            }
            k++
        }
        return s
    }
}

/** What the keys row sends: the bytes a terminal expects for each key. */
object Keys {
    const val ENTER = "\r"
    const val ESC = "\u001b"
    const val TAB = "\t"
    const val UP = "\u001b[A"
    const val DOWN = "\u001b[B"
    const val RIGHT = "\u001b[C"
    const val LEFT = "\u001b[D"
    const val BACKSPACE = "\u007f"

    /** Ctrl with a letter (or `@ [ \ ] ^ _`): the control character, or null for anything else. */
    fun ctrl(c: Char): String? = c.uppercaseChar().takeIf { it in '@'..'_' }?.let { (it.code - 64).toChar().toString() }
}
