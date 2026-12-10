package com.optermix.app

import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.optermix.app.ui.OpTermixTheme
import com.optermix.app.ui.TerminalScreen
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The terminal screen at a phone's width, drawn on whatever device runs the tests (no Hub is
 * needed): 360 dp is a small phone. On one header line the note ("Watching · … controls it") was
 * measured first and left "Take control" a sliver, one letter per line. The header now has the
 * name over the note, and "Take control" has its own bar above the bottom edge.
 */
@RunWith(AndroidJUnit4::class)
class PhoneLayoutTest {
    @get:Rule
    val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private val args = InstrumentationRegistry.getArguments()

    @After
    fun stop() {
        scenario?.close()
    }

    private fun show(open: OpenTerminal) {
        scenario = ActivityScenario.launch(MainActivity::class.java).also { s ->
            s.onActivity { it.setContent { OpTermixTheme { Box(Modifier.width(360.dp).height(700.dp)) { TerminalScreen(open, {}, {}, {}, {}) } } } }
        }
    }

    private fun shot(name: String) {
        val dir = args.getString("additionalTestOutputDir") ?: return
        runCatching {
            val image = rule.onNodeWithTag("terminal_pane").captureToImage().asAndroidBitmap()
            java.io.File(dir, "$name.png").outputStream().use { image.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        }
    }

    private val lines = "$ cargo test\r\n\u001b[32mtest result: ok.\u001b[0m 3 passed"
    private val terminal = OpenTerminal(
        ref = "c".repeat(32) + "/t1", label = "herdr-core-with-a-long-name", text = "$ cargo test\ntest result: ok. 3 passed", cols = 60, rows = 40,
        screen = com.optermix.app.core.Sgr.parse(lines), cursor = 0 to 2, live = true,
    )

    @Test
    fun watchingWhileAnotherDeviceControlsItTheButtonKeepsItsRoom() {
        show(terminal.copy(note = "Watching", holder = "Chrome · Windows"))
        val button = rule.onNodeWithTag("take_button").assertIsDisplayed().getUnclippedBoundsInRoot()
        assertTrue("Take control is a button of one line, not a sliver: ${button.width} x ${button.height}", button.width >= 90.dp && button.height <= 56.dp)
        rule.onNodeWithTag("terminal_note").assertIsDisplayed().assertTextContains("Watching · Chrome · Windows controls it")
        // The note has the header's width under the name; "Take control" has its own bar at the bottom.
        val note = rule.onNodeWithTag("terminal_note").getUnclippedBoundsInRoot()
        assertTrue("the note is not cut short (${note.width}) and the button is below it", note.width >= 170.dp && button.top >= note.bottom)
        rule.onNodeWithTag("back_button").assertIsDisplayed()
        rule.onNodeWithTag("terminal_label").assertIsDisplayed()
        rule.onNodeWithTag("terminal_text").assertIsDisplayed()
        shot("App-Phone-Width-Watching")
    }

    @Test
    fun inControlTheKeysRowAndTheLineFieldFit() {
        show(terminal.copy(note = "You control it", control = true))
        val release = rule.onNodeWithTag("release_button").assertIsDisplayed().getUnclippedBoundsInRoot()
        assertTrue("Release is a button of one line: ${release.width} x ${release.height}", release.width >= 64.dp && release.height <= 56.dp)
        rule.onNodeWithTag("terminal_note").assertIsDisplayed().assertTextContains("You control it")
        rule.onNodeWithTag("key_mode").assertIsDisplayed()
        rule.onNodeWithTag("input_line").assertIsDisplayed()
        val send = rule.onNodeWithTag("send_button").assertIsDisplayed().getUnclippedBoundsInRoot()
        assertTrue("Send stays on screen: right edge at ${send.right}", send.right <= 360.dp && send.width >= 60.dp)
        shot("App-Phone-Width-Control")
    }
}
