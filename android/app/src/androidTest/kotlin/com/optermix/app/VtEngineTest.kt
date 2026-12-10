package com.optermix.app

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.optermix.app.core.Sgr
import com.optermix.vt.Vt
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The terminal engine (libghostty-vt behind JNI) on this device's own processor: what it reads
 * back from a known stream. It needs no Hub. The engine is built once per ABI, and a fault of one
 * build does not show on the other: on 32-bit ARM the first build read its options four bytes off
 * (plain text came back as HTML, and the app crashed), while the 64-bit one was right.
 */
@RunWith(AndroidJUnit4::class)
class VtEngineTest {
    private fun bytes(s: String) = s.toByteArray(Charsets.UTF_8)

    @Test
    fun theScreenReadsBackAsItWasWritten() {
        Vt(40, 5).use { vt ->
            vt.write(bytes("hello \u001b[1;32mOpTermix\u001b[0m\r\nline 2"))
            // Row 2, column 3: an X, a space and a wide character over "ne 2".
            vt.write(bytes("\u001b[2;3HX 😀"))

            // Plain: the characters only, rows separated by a line feed, nothing after the last one.
            assertEquals("hello OpTermix\nliX 😀", vt.text())

            // Styled: the same characters; the only escape sequences are SGR ones, and the name is bold green.
            val styled = vt.styled()
            assertFalse("styled text is not HTML: $styled", styled.contains('<'))
            val rows = Sgr.parse(styled)
            assertEquals(listOf("hello OpTermix", "liX 😀"), rows.map { row -> row.joinToString("") { it.text } })
            val name = rows[0].firstOrNull { it.text == "OpTermix" }
            assertNotNull("the name is one run of its own: ${rows[0]}", name)
            assertTrue("bold: $name", name!!.bold)
            assertEquals("green", Sgr.palette(2), name.fg)

            // The cursor stands after the wide character (two columns), on the second row.
            assertEquals(6 to 1, vt.cursor())

            // Application cursor keys (DECCKM): off at first, on after CSI ? 1 h.
            assertFalse(vt.appCursor())
            vt.write(bytes("\u001b[?1h"))
            assertTrue(vt.appCursor())

            // A smaller screen keeps what fits.
            vt.resize(20, 3)
            assertEquals("hello OpTermix\nliX 😀", vt.text())
        }
    }

    @Test
    fun manyScreensInARowLeaveTheEngineStanding() {
        // The crash was in making a formatter, which every read of the screen does: do it often,
        // with screens of different sizes, as an open terminal does while its program draws.
        repeat(40) { i ->
            Vt(20 + i, 4 + i % 9).use { vt ->
                repeat(25) { n ->
                    vt.write(bytes("\u001b[3${n % 8}mrow $n of screen $i\u001b[0m\r\n"))
                    assertTrue(vt.text().contains("screen $i"))
                    assertTrue(vt.styled().contains("screen $i"))
                }
            }
        }
    }
}
