package com.optermix.app

import android.content.pm.ActivityInfo
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.optermix.app.core.InboxItem
import com.optermix.app.core.Machine
import com.optermix.app.core.PairLink
import com.optermix.app.core.Sgr
import com.optermix.app.core.SpaceInfo
import com.optermix.app.core.Spaces
import com.optermix.app.core.Terminal
import com.optermix.app.ui.AgentsTab
import com.optermix.app.ui.BottomTabs
import com.optermix.app.ui.EmptyPane
import com.optermix.app.ui.Ground
import com.optermix.app.ui.MachinesTab
import com.optermix.app.ui.NavRail
import com.optermix.app.ui.OpTermixTheme
import com.optermix.app.ui.SettingsTab
import com.optermix.app.ui.SetupScreen
import com.optermix.app.ui.SpacesTab
import com.optermix.app.ui.Tab
import com.optermix.app.ui.TerminalScreen
import com.optermix.app.ui.WaitingScreen
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The app's screens drawn with sample data, at a phone's size and as a tablet in landscape (no
 * Hub is needed). Each is checked for what must be on it, and its picture is saved next to the
 * test results: the pictures are what the design (design/uiux-v1) is compared with.
 */
@RunWith(AndroidJUnit4::class)
class ScreensTest {
    @get:Rule
    val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private val args = InstrumentationRegistry.getArguments()

    @After
    fun stop() {
        scenario?.onActivity { it.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
        scenario?.close()
    }

    /** A phone: 390 by 800 dp, whatever the device is. */
    private fun phone(content: @Composable () -> Unit) {
        scenario = ActivityScenario.launch(MainActivity::class.java).also { s ->
            s.onActivity { it.setContent { OpTermixTheme { Box(Modifier.width(390.dp).height(800.dp).background(Ground).testTag("frame")) { content() } } } }
        }
    }

    private fun shot(name: String) {
        val dir = args.getString("additionalTestOutputDir") ?: return
        runCatching {
            val image = rule.onNodeWithTag("frame").captureToImage().asAndroidBitmap()
            java.io.File(dir, "$name.png").outputStream().use { image.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        }
    }

    private val now = System.currentTimeMillis()
    private val core = "c".repeat(32)
    private val nas = "d".repeat(32)
    private val hub = "e".repeat(32)
    private val api = "sp" + "1".repeat(32)
    private val site = "sp" + "2".repeat(32)
    private val nod = "sp" + "3".repeat(32)

    private fun terminal(coreId: String, machine: String, address: String, label: String, cwd: String, space: String?, tab: String? = null, agent: String = "", state: String? = null, msg: String = "", ms: Long = 0, holder: String? = null, mine: Boolean = false) =
        Terminal("$coreId/$address", machine, coreId, address, label, cwd, "live", 60, 40, holder, mine, space, tab, agent, state, msg, ms)

    private val machines = listOf(
        Machine("mc_hub", "Hub container", "hub-local", "online", "linux", hub),
        Machine("mc_nas", "nas-test", "ssh-server", "offline", "linux", nas),
        Machine("mc_win", "PMPK-WIN11", "desktop", "online", "windows", core),
        Machine("mc_dev", "ubuntu-dev", "desktop", "online", "linux", nas),
    )
    private val terminals = listOf(
        terminal(core, "mc_win", "t1", "claude", "C:\\src\\herdr-core", api, "tb" + "1".repeat(32), "Claude Code", "needs", "Run cargo test -p herdr-core?", now - 60_000, "Chrome · Windows"),
        terminal(core, "mc_win", "t2", "bash", "C:\\src\\herdr-core", api, "tb" + "2".repeat(32)),
        terminal(core, "mc_win", "t3", "opencode", "C:\\src\\website", site, null, "OpenCode", "done", "3 files changed", now - 12 * 60_000),
        terminal(nas, "mc_dev", "t1", "codex", "/home/pmpksamy/nod", nod, null, "Codex", "working", "building client bundle", now - 4 * 60_000),
        terminal(hub, "mc_hub", "t1", "casaos-apps", "/workspace/casaos-apps", null),
    )
    private val spaces = mapOf(
        "mc_win" to mapOf(api to SpaceInfo(api, "herdr-core", mapOf("tb" + "1".repeat(32) to "claude", "tb" + "2".repeat(32) to "bash")), site to SpaceInfo(site, "website", emptyMap())),
        "mc_dev" to mapOf(nod to SpaceInfo(nod, "nod", emptyMap())),
    )
    private val asks = InboxItem("ib" + "0".repeat(32), "$core/t1", "Claude Code", "permission", "Run cargo test -p herdr-core session::reconnect?", "herdr-core", now - 60_000, listOf("open"))
    private val done = InboxItem("ib" + "1".repeat(32), "$core/t3", "OpenCode", "done", "Website build passes. 3 files changed.", "website", now - 12 * 60_000, listOf("open", "mark_seen"))
    private val home = HomeState("OpTermix Hub", machines, terminals, listOf(asks, done), live = true, spaces = spaces)
    private val paired = PairState.Paired("OpTermix Hub", "https://hub.example.com", "3F2A-91C0-7B4E-D815", "Galaxy S24", Status.Connected)
    private val lines = "> Fix the flaky reconnect test\r\n\r\n\u001b[36m●\u001b[0m Read src/session/mod.rs\r\n\u001b[36m●\u001b[0m Edit src/session/mod.rs\r\n  \u001b[32m+18\u001b[0m \u001b[31m-6\u001b[0m\r\n\r\n\u001b[33m? Run this command?\u001b[0m\r\n  cargo test -p herdr-core\r\n    session::reconnect"
    private val open = OpenTerminal("$core/t1", "claude", text = "Run this command?", cols = 60, rows = 40, note = "Watching", screen = Sgr.parse(lines), cursor = 0 to 9, holder = "Chrome · Windows", live = true)

    @Composable
    private fun Tabs(tab: Tab, content: @Composable () -> Unit) {
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f).fillMaxWidth()) { content() }
            BottomTabs(tab, home.inbox.size, {})
        }
    }

    @Test
    fun pairingScreensAtAPhonesSize() {
        phone { SetupScreen(PairState.Setup(), "Galaxy S24", { _, _, _, _ -> }) }
        rule.onNodeWithTag("hub_address").assertIsDisplayed()
        rule.onNodeWithTag("pairing_code").assertIsDisplayed()
        val pair = rule.onNodeWithTag("pair_button").assertIsDisplayed().getUnclippedBoundsInRoot()
        assertTrue("Pair this device spans the column: ${pair.width}", pair.width >= 300.dp)
        shot("App-Phone-Connect")
        scenario?.onActivity { it.setContent { OpTermixTheme { Box(Modifier.width(390.dp).height(800.dp).background(Ground).testTag("frame")) { WaitingScreen(PairState.Waiting("OpTermix Hub", "3F2A-91C0-7B4E-D815", now + 600_000)) {} } } } }
        rule.onNodeWithTag("waiting_title").assertTextContains("Approve on OpTermix Hub")
        // The four groups of the fingerprint share one line.
        val grid = rule.onNodeWithTag("fingerprint").assertIsDisplayed().getUnclippedBoundsInRoot()
        assertTrue("the fingerprint is one line: ${grid.height}", grid.height <= 56.dp && grid.width >= 300.dp)
        shot("App-Phone-Approve")
    }

    @Test
    fun aScannedCodeFillsThePairingFormAndNamesTheHubsKey() {
        var sent: List<String?>? = null
        phone { SetupScreen(PairState.Setup(), "Galaxy S24", { a, c, n, k -> sent = listOf(a, c, n, k) }, scanned = PairLink("https://hub.example.com", "K7QP2-M9XRD", "3F2A-91C0-7B4E-D815")) }
        // The scan card is offered where there is a camera; the form below it is filled.
        if (InstrumentationRegistry.getInstrumentation().targetContext.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_CAMERA_ANY)) rule.onNodeWithTag("scan_button").assertIsDisplayed()
        rule.onNodeWithTag("hub_address").assertTextContains("hub.example.com")
        rule.onNodeWithTag("pairing_code").assertTextContains("K7QP2-M9XRD")
        rule.onNodeWithTag("scanned_note").performScrollTo().assertIsDisplayed()
        shot("App-Phone-Connect-Scanned")
        rule.onNodeWithTag("pair_button").performScrollTo().performClick()
        rule.waitForIdle()
        assertEquals("the Hub key's fingerprint goes with the request", listOf("hub.example.com", "K7QP2-M9XRD", "Galaxy S24", "3F2A-91C0-7B4E-D815"), sent)
        // An address typed over the scanned one is not the Hub the code named: no fingerprint goes with it.
        rule.onNodeWithTag("hub_address").performScrollTo().performTextReplacement("other.example.com")
        rule.onNodeWithTag("hub_address").assertTextContains("other.example.com")
        rule.waitUntil(5_000) { rule.onAllNodesWithTag("scanned_note").fetchSemanticsNodes().isEmpty() }
        sent = null
        // Typing opened the keyboard, and on a real phone the form moves while it slides in: a
        // press aimed at where the button was can miss it. Press until one arrives (it only records).
        rule.waitUntil(10_000) {
            rule.onNodeWithTag("pair_button").performScrollTo().performClick()
            rule.waitForIdle()
            sent != null
        }
        assertEquals(listOf("other.example.com", "K7QP2-M9XRD", "Galaxy S24", null), sent)
    }

    @Test
    fun theFourTabsAtAPhonesSize() {
        var tab = Tab.Spaces
        phone { Tabs(Tab.Spaces) { SpacesTab(home, {}, {}) } }
        assertEquals("a row a space and a row a loose terminal", 4, rule.onAllNodesWithTag("terminal").fetchSemanticsNodes().size)
        rule.onNodeWithTag("needs_you").assertIsDisplayed()
        for (t in Tab.entries) rule.onNodeWithTag(t.tag).assertIsDisplayed()
        shot("App-Phone-Spaces")
        fun show(next: Tab, content: @Composable () -> Unit) {
            tab = next
            scenario?.onActivity { it.setContent { OpTermixTheme { Box(Modifier.width(390.dp).height(800.dp).background(Ground).testTag("frame")) { Tabs(tab, content) } } } }
        }
        show(Tab.Agents) { AgentsTab(home, {}, {}, {}) }
        // A prompt has no Mark seen; a finished turn has.
        assertEquals(2, rule.onAllNodesWithTag("inbox_item").fetchSemanticsNodes().size)
        assertEquals(1, rule.onAllNodesWithTag("seen_button").fetchSemanticsNodes().size)
        assertEquals("the agents that do not wait", 1, rule.onAllNodesWithTag("agent").fetchSemanticsNodes().size)
        shot("App-Phone-Agents")
        show(Tab.Machines) { MachinesTab(home, "Galaxy S24", false) }
        assertEquals(4, rule.onAllNodesWithTag("machine_row").fetchSemanticsNodes().size)
        shot("App-Phone-Machines")
        show(Tab.Settings) { SettingsTab(paired, home, {}, {}, {}) }
        rule.onNodeWithTag("paired_title").assertTextContains("OpTermix Hub")
        rule.onNodeWithTag("status").assertTextContains("Connected. The Hub proved its key.")
        rule.onNodeWithTag("check_button").assertIsDisplayed()
        rule.onNodeWithTag("notify_switch").assertIsDisplayed()
        shot("App-Phone-Settings")
        // Under Settings: synchronization (what syncs, what never does, Sync now) and the other apps.
        var syncs = 0
        show(Tab.Settings) { SettingsTab(paired, home.copy(synced = now), {}, {}, { syncs++ }) }
        rule.onNodeWithTag("sync_row").performScrollTo().performClick()
        rule.onNodeWithTag("settings_page").assertTextContains("Synchronization")
        rule.onNodeWithTag("sync_state").assertTextContains("Up to date")
        rule.onNodeWithTag("sync_now").performClick()
        rule.waitForIdle()
        assertEquals(1, syncs)
        shot("App-Phone-Sync")
        rule.onNodeWithTag("settings_back").performClick()
        rule.onNodeWithTag("apps_row").performScrollTo().performClick()
        rule.onNodeWithTag("settings_page").assertTextContains("Get the apps")
        assertEquals("Windows, Linux, Android and the web app", 4, rule.onAllNodesWithTag("app_row").fetchSemanticsNodes().size)
        shot("App-Phone-Apps")
        rule.onNodeWithTag("settings_back").performClick()
        // About: the software inside the app, with its licences.
        rule.onNodeWithTag("about_row").performScrollTo().performClick()
        rule.onNodeWithTag("settings_page").assertTextContains("Open-source licences")
        rule.onNodeWithText("OpTermix for Android: third-party software", substring = true).assertExists()
        rule.onNodeWithTag("settings_back").performClick()
        rule.onNodeWithTag("paired_title").assertExists()
    }

    @Test
    fun theTerminalAtAPhonesSize() {
        val siblings = Spaces.siblings(terminals[0], terminals)
        val names = spaces.getValue("mc_win").getValue(api).tabs
        var picked: Terminal? = null
        phone { TerminalScreen(open, {}, {}, {}, {}, siblings = siblings, tabNames = names, onSwitch = { picked = it }, asking = asks) }
        rule.onNodeWithTag("terminal_note").assertIsDisplayed().assertTextContains("Watching · Chrome · Windows controls it")
        val note = rule.onNodeWithTag("terminal_note").getUnclippedBoundsInRoot()
        assertTrue("the note is not cut short: ${note.width}", note.width >= 170.dp)
        val take = rule.onNodeWithTag("take_button").assertIsDisplayed().assertIsEnabled().getUnclippedBoundsInRoot()
        assertTrue("Take control is a button of one line: ${take.width} x ${take.height}", take.width >= 90.dp && take.height <= 56.dp && take.right <= 390.dp)
        rule.onNodeWithTag("asking").assertIsDisplayed()
        // The space's two terminals are tabs; a tap on the other one asks for it.
        assertEquals(2, rule.onAllNodesWithTag("terminal_tab").fetchSemanticsNodes().size)
        rule.onAllNodesWithTag("terminal_tab")[1].performClick()
        rule.waitForIdle()
        assertEquals("$core/t2", picked?.ref)
        shot("App-Phone-Terminal-Watching")
        scenario?.onActivity {
            it.setContent { OpTermixTheme { Box(Modifier.width(390.dp).height(800.dp).background(Ground).testTag("frame")) { TerminalScreen(open.copy(note = "You control it", control = true, holder = null), {}, {}, {}, {}, siblings = siblings, tabNames = names, asking = asks) } } }
        }
        rule.onNodeWithTag("release_button").assertIsDisplayed()
        rule.onNodeWithTag("key_mode").assertIsDisplayed()
        assertTrue("no Take control while this device controls it", rule.onAllNodesWithTag("take_button").fetchSemanticsNodes().isEmpty())
        shot("App-Phone-Terminal-Control")
        // Before the stream is open there is no connection to ask control on: the button is
        // there, and off (a press then was lost, and nothing said so).
        scenario?.onActivity {
            it.setContent { OpTermixTheme { Box(Modifier.width(390.dp).height(800.dp).background(Ground).testTag("frame")) { TerminalScreen(open.copy(note = "Connecting…", holder = null, live = false), {}, {}, {}, {}, siblings = siblings, tabNames = names, asking = null) } } }
        }
        rule.onNodeWithTag("take_button").assertIsDisplayed().assertIsNotEnabled()
    }

    @Test
    fun aTabletInLandscapeShowsTheRailTheListAndTheTerminal() {
        org.junit.Assume.assumeTrue("a tablet's layout: not drawn on a phone", InstrumentationRegistry.getInstrumentation().targetContext.resources.configuration.smallestScreenWidthDp >= 600)
        scenario = ActivityScenario.launch(MainActivity::class.java).also { s ->
            s.onActivity {
                it.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
                it.setContent {
                    OpTermixTheme {
                        Row(Modifier.fillMaxSize().background(Ground).safeDrawingPadding().testTag("frame")) {
                            NavRail(Tab.Spaces, home.inbox.size, {})
                            SpacesTab(home, {}, {}, Modifier.width(380.dp).fillMaxHeight(), selected = open.ref)
                            TerminalScreen(open.copy(cols = 100), {}, {}, {}, {}, Modifier.weight(1f).fillMaxHeight(), pane = true, siblings = Spaces.siblings(terminals[0], terminals), tabNames = spaces.getValue("mc_win").getValue(api).tabs, asking = asks)
                        }
                    }
                }
            }
        }
        rule.waitForIdle()
        for (t in Tab.entries) rule.onNodeWithTag(t.tag).assertIsDisplayed()
        rule.onNodeWithTag("terminal_pane").assertIsDisplayed()
        rule.onNodeWithTag("take_button").assertIsDisplayed()
        shot("App-Tablet-Spaces-Terminal")
        scenario?.onActivity {
            it.setContent {
                OpTermixTheme {
                    Row(Modifier.fillMaxSize().background(Ground).safeDrawingPadding().testTag("frame")) {
                        NavRail(Tab.Agents, home.inbox.size, {})
                        AgentsTab(home, {}, {}, {}, Modifier.width(380.dp).fillMaxHeight())
                        EmptyPane(Modifier.weight(1f).fillMaxHeight())
                    }
                }
            }
        }
        rule.onNodeWithTag("empty_pane").assertIsDisplayed()
        shot("App-Tablet-Agents")
    }
}
