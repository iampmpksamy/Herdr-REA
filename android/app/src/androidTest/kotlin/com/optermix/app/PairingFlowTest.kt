package com.optermix.app

import android.content.Context
import android.os.Build
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.withKeyDown
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.optermix.app.device.DeviceKey
import com.optermix.app.device.HubStore
import com.optermix.app.notify.Notifier
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * M10 S5 on a real phone or tablet (gates 2 and 6): the app pairs with a sandbox Hub using a key
 * made in this device's Keystore, only after the owner approves the request whose fingerprint
 * this screen shows; then the Hub proves its pinned key, a Hub with another key is refused, a
 * revoked device is told so, and "Forget this Hub" removes the key.
 *
 * The test also plays the owner's browser (sign-in, step-up, window, approve, revoke) over the
 * same address. Arguments (`-Pandroid.testInstrumentationRunnerArguments.<name>=<value>`):
 * `hub` (for example http://127.0.0.1:18960 through `adb reverse`), `ownerPassword`. Without
 * `hub` the tests are skipped.
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class PairingFlowTest {
    @get:Rule
    val rule = createEmptyComposeRule()

    private val args = InstrumentationRegistry.getArguments()
    private val hub: String = args.getString("hub").orEmpty()
    private val context: Context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private lateinit var owner: Owner
    private var scenario: ActivityScenario<MainActivity>? = null

    /** The owner's browser: cookie session, Origin and CSRF token, as the web app sends them. */
    private class Owner(private val base: String, password: String) {
        private val http = OkHttpClient()
        private var cookie = ""
        private var csrf = ""

        init {
            val res = http.newCall(Request.Builder().url("$base/api/v1/auth/login").header("Origin", base)
                .post(JSONObject().put("username", "owner").put("password", password).toString().toRequestBody(JSON)).build()).execute()
            res.use {
                check(it.isSuccessful) { "owner sign-in: ${it.code}" }
                cookie = it.header("Set-Cookie").orEmpty().substringBefore(';')
                csrf = JSONObject(it.body.string()).getString("csrf")
            }
            call("POST", "/api/v2/auth/reauth", JSONObject().put("password", password))
        }

        fun call(method: String, path: String, body: JSONObject? = null): Pair<Int, String> {
            val request = Request.Builder().url(base + path).header("Origin", base).header("Cookie", cookie).header("x-csrf-token", csrf)
                .method(method, if (method == "GET") null else (body?.toString() ?: "{}").toRequestBody(JSON)).build()
            return http.newCall(request).execute().use { it.code to it.body.string() }
        }

        fun json(method: String, path: String, body: JSONObject? = null) = JSONObject(call(method, path, body).second)

        /** A fresh pairing window; its code. */
        fun openWindow(): String {
            call("DELETE", "/api/v2/pairing/windows/current")
            return json("POST", "/api/v2/pairing/windows").getString("code")
        }

        fun pending(): JSONArray = json("GET", "/api/v2/pairing/requests").getJSONArray("requests")

        /** A terminal socket as the owner's browser opens one (cookie and Origin). */
        fun socket(target: String, protocol: String, onHello: (okhttp3.WebSocket) -> Unit): okhttp3.WebSocket {
            val request = Request.Builder().url(base + target).header("Origin", base).header("Cookie", cookie).header("Sec-WebSocket-Protocol", protocol).build()
            return http.newWebSocket(request, object : okhttp3.WebSocketListener() {
                override fun onMessage(webSocket: okhttp3.WebSocket, text: String) {
                    if (JSONObject(text).optString("type") == "hello") onHello(webSocket)
                }
            })
        }

        fun devices(): JSONArray = JSONArray(call("GET", "/api/v2/devices").second)

        companion object {
            val JSON = "application/json".toMediaType()
        }
    }

    private fun JSONArray.objects() = (0 until length()).map { getJSONObject(it) }

    @Before
    fun start() {
        assumeTrue("no sandbox Hub given (argument hub)", hub.isNotEmpty())
        owner = Owner(hub, args.getString("ownerPassword").orEmpty())
        assertEquals(200, owner.call("PUT", "/api/v2/settings/ecosystem", JSONObject().put("mobile_enabled", true)).first)
        // A clean device: no key and nothing stored from an earlier run.
        DeviceKey.delete()
        HubStore(context).clear()
        Notifier.setEnabled(context, false)
        scenario = ActivityScenario.launch(MainActivity::class.java)
    }

    @After
    fun stop() {
        scenario?.close()
        if (hub.isNotEmpty()) {
            Notifier.setEnabled(context, false)
            DeviceKey.delete()
            HubStore(context).clear()
        }
    }

    /**
     * A picture of the app's own window (no status bar) for the evidence folder: written where the
     * Android Gradle plugin collects test output (`additionalTestOutputDir`), nowhere else.
     */
    private fun shot(name: String) {
        val dir = args.getString("additionalTestOutputDir") ?: return
        runCatching {
            val image = rule.onAllNodes(androidx.compose.ui.test.isRoot()).onFirst().captureToImage().asAndroidBitmap()
            java.io.File(dir, "$name.png").outputStream().use { image.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        }
    }

    /** Every text on the screen now: what a failed wait reports. */
    private fun screen(): String = runCatching {
        rule.onAllNodes(androidx.compose.ui.test.isRoot()).fetchSemanticsNodes().flatMap { root ->
            fun texts(n: androidx.compose.ui.semantics.SemanticsNode): List<String> =
                (n.config.getOrNull(SemanticsProperties.Text)?.map { it.text } ?: emptyList()) + n.children.flatMap(::texts)
            texts(root)
        }.joinToString(" | ")
    }.getOrElse { "(no screen: ${it.message})" }

    private fun waitFor(tag: String, ms: Long = 20_000) = try {
        rule.waitUntil(ms) { rule.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty() }
    } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
        throw AssertionError("no '$tag' after $ms ms; the screen shows: ${screen()}", e)
    }

    /**
     * Presses Take control once it can be pressed: the button is off until the terminal's stream
     * is open (a press before that had nowhere to go and was lost; seen on both test devices).
     */
    private fun take() {
        try {
            rule.waitUntil(20_000) { rule.onAllNodes(hasTestTag("take_button") and isEnabled()).fetchSemanticsNodes().isNotEmpty() }
        } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
            throw AssertionError("Take control did not become available; the screen shows: ${screen()}", e)
        }
        rule.onNodeWithTag("take_button").performClick()
    }

    private fun waitForStatus(text: String, ms: Long = 20_000) = rule.waitUntil(ms) {
        rule.onAllNodesWithTag("status").fetchSemanticsNodes().any { n -> n.config.getOrNull(SemanticsProperties.Text)?.any { it.text.contains(text) } == true }
    }

    private fun enter(code: String, name: String) {
        waitFor("hub_address")
        rule.onNodeWithTag("hub_address").performTextInput(hub)
        rule.onNodeWithTag("pairing_code").performTextInput(code)
        rule.onNodeWithTag("device_name").performTextClearance()
        rule.onNodeWithTag("device_name").performTextInput(name)
        // (Scrolled to first: with the on-screen keyboard up, the button may be under it.)
        rule.onNodeWithTag("pair_button").performScrollTo().performClick()
    }

    /** The fingerprint this screen shows while it waits. */
    private fun shownFingerprint(): String {
        waitFor("fingerprint")
        val text = rule.onNodeWithTag("fingerprint").fetchSemanticsNode().config.getOrNull(SemanticsProperties.ContentDescription)?.firstOrNull().orEmpty()
        return text.removePrefix("Fingerprint ")
    }

    @Test
    fun pairsOnlyAfterTheOwnerApprovesThenProvesTheHubAndCanBeRevokedAndForgotten() {
        val name = "Device test ${System.currentTimeMillis() % 100000}"
        enter(owner.openWindow(), name)
        val fingerprint = shownFingerprint()
        assertTrue(fingerprint, Regex("([0-9A-F]{4}-){3}[0-9A-F]{4}").matches(fingerprint))
        shot("App-Waiting")

        // The owner sees this device's request: the same fingerprint, what it is, a hardware key.
        val request = owner.pending().objects().single { it.getString("fingerprint") == fingerprint }
        assertEquals("mobile", request.getString("kind"))
        assertEquals(name, request.getString("name"))
        assertEquals(Build.MODEL, request.getString("model"))
        assertEquals(Build.VERSION.RELEASE, request.getString("os_version"))
        assertTrue(request.getString("form") in listOf("phone", "tablet"))
        assertTrue(request.getString("key_store") in listOf("android-tee", "android-strongbox"))
        val key = DeviceKey.load()!!
        assertEquals(fingerprint, key.fingerprint)
        // Not approved yet: no device on the Hub, and this screen keeps waiting.
        assertTrue(owner.devices().objects().none { it.getString("pubkey_fpr") == fingerprint })
        rule.onNodeWithTag("waiting_title").assertExists()
        assertNull(HubStore(context).paired())

        assertEquals(200, owner.call("POST", "/api/v2/pairing/requests/${request.getString("request_id")}/approve", JSONObject().put("fingerprint_confirmed", true)).first)
        // Paired: the Hub's machines come first; the Hub panel is one tap away.
        waitFor("home", 25_000)
        turnNotificationsOn()
        watchATerminalTheOwnerTypesInto(name)
        rule.onNodeWithTag("hub_button").performClick()
        waitFor("paired_title")
        rule.onNodeWithTag("paired_title").assertExists()
        waitForStatus("Connected")
        shot("App-Paired")
        // Synchronization (0.11.0): "Sync now" reads everything from the Hub anew, and the lists
        // are current again.
        rule.onNodeWithTag("sync_row").performScrollTo().performClick()
        waitFor("sync_now")
        rule.waitUntil(15_000) { screen().contains("Up to date") }
        rule.onNodeWithTag("sync_now").performClick()
        runCatching { rule.waitUntil(3_000) { screen().contains("Connecting") } }
        rule.waitUntil(20_000) { screen().contains("Up to date") && screen().contains("Last change from the Hub at") }
        shot("App-Sync")
        rule.onNodeWithTag("settings_back").performClick()
        waitFor("paired_title")
        val device = owner.devices().objects().single { it.getString("pubkey_fpr") == fingerprint }
        assertEquals(listOf("mobile", name, true), listOf(device.getString("kind"), device.getString("name"), device.getBoolean("online")))
        val deviceId = device.getString("device_id")
        assertEquals(deviceId, HubStore(context).paired()?.deviceId)

        // Gate 6: the Hub at this address shows another key than the pinned one: refused.
        val prefs = context.getSharedPreferences("hub", Context.MODE_PRIVATE)
        val pinned = prefs.getString("hub_pubkey", "")!!
        prefs.edit().putString("hub_pubkey", "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8").commit()
        rule.onNodeWithTag("check_button").performClick()
        waitForStatus("not the Hub this device was paired with")
        shot("App-Not-My-Hub")
        prefs.edit().putString("hub_pubkey", pinned).commit()
        rule.onNodeWithTag("check_button").performClick()
        waitForStatus("Connected")

        // Revoked by the owner: the device is told so at its next request.
        assertEquals(200, owner.call("POST", "/api/v2/devices/$deviceId/revoke").first)
        rule.onNodeWithTag("check_button").performClick()
        waitForStatus("removed from the Hub")
        shot("App-Revoked")
        // The notification service learns it too: it ends, turns the choice off and says why, once.
        rule.waitUntil(30_000) { notices().none { it.id == Notifier.SERVICE_ID } && !Notifier.enabled(context) }
        assertTrue(notices().single().notification.extras.getCharSequence(android.app.Notification.EXTRA_TEXT).toString().contains("was removed from"))

        // Forget this Hub: the key and what was stored are gone; the first screen is back.
        // (The button is the last thing on the page: below the fold on a phone.)
        rule.onNodeWithTag("forget_button").performScrollTo().performClick()
        rule.onNodeWithTag("forget_confirm").performClick()
        waitFor("hub_address")
        assertNull(DeviceKey.load())
        assertNull(HubStore(context).paired())
        assertTrue("forgetting the Hub leaves no notification", notices().isEmpty())
    }

    /**
     * Gate 14: how much the app sends and receives while nothing happens. The test only holds
     * the two states for `idleSeconds` each (the list on screen with notifications on, then the
     * app off screen with only the notification service connected) and marks them in the log;
     * the bytes are counted outside, on the Hub's side of the connections
     * (docs/MILESTONE-10-PLAN.md, S11). Skipped unless `idleSeconds` is given.
     */
    @Test
    fun idleDataUseIsHeldForMeasuring() {
        val seconds = args.getString("idleSeconds")?.toLongOrNull()
        assumeTrue("not asked for (argument idleSeconds)", seconds != null)
        enter(owner.openWindow(), "Idle test ${System.currentTimeMillis() % 100000}")
        val fingerprint = shownFingerprint()
        val request = owner.pending().objects().single { it.getString("fingerprint") == fingerprint }
        assertEquals(200, owner.call("POST", "/api/v2/pairing/requests/${request.getString("request_id")}/approve", JSONObject().put("fingerprint_confirmed", true)).first)
        waitFor("home", 25_000)
        turnNotificationsOn()
        rule.waitUntil(20_000) { screen().contains("Up to date") }
        Thread.sleep(5_000)
        android.util.Log.i("OpTermixIdle", "list start")
        Thread.sleep(seconds!! * 1000)
        android.util.Log.i("OpTermixIdle", "list end")
        scenario!!.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        Thread.sleep(5_000)
        android.util.Log.i("OpTermixIdle", "background start")
        Thread.sleep(seconds * 1000)
        android.util.Log.i("OpTermixIdle", "background end")
        scenario!!.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        waitFor("hub_button")
        rule.onNodeWithTag("hub_button").performClick()
        waitFor("forget_button")
        rule.onNodeWithTag("forget_button").performScrollTo().performClick()
        rule.onNodeWithTag("forget_confirm").performClick()
        waitFor("hub_address")
    }

    private fun widthDp(): Int {
        var w = 0
        scenario!!.onActivity { w = it.resources.configuration.screenWidthDp }
        return w
    }

    /** The app's rule: the list beside the terminal on a screen 840 dp wide or more that is wider than tall. */
    private fun twoPanes(): Boolean = widthDp() >= 840 && widthDp() > heightDp() && heightDp() >= 480

    private fun heightDp(): Int {
        var h = 0
        scenario!!.onActivity { h = it.resources.configuration.screenHeightDp }
        return h
    }

    private fun notices(): List<android.service.notification.StatusBarNotification> = context.getSystemService(android.app.NotificationManager::class.java).activeNotifications.toList()

    /**
     * Notifications are off until the person turns them on in the Hub panel; then Android shows
     * that the app keeps a connection open (the service's own notification).
     */
    private fun turnNotificationsOn() {
        assertTrue("off by default", !Notifier.enabled(context) && notices().isEmpty())
        // Android's own permission dialog is not part of this app: granted as the person would.
        // (Before Android 13 there is no such permission to grant.)
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().uiAutomation.grantRuntimePermission(context.packageName, android.Manifest.permission.POST_NOTIFICATIONS)
        }
        rule.onNodeWithTag("hub_button").performClick()
        waitFor("notify_switch")
        rule.onNodeWithTag("notify_switch").performScrollTo().performClick()
        rule.waitUntil(15_000) { notices().any { it.id == Notifier.SERVICE_ID && it.notification.channelId == Notifier.CHANNEL_LINK } }
        rule.waitUntil(15_000) { notices().any { it.id == Notifier.SERVICE_ID && it.notification.extras.getCharSequence(android.app.Notification.EXTRA_TEXT).toString() == "Connected" } }
        waitFor("battery_button")
        shot("App-Notify-On")
        rule.onNodeWithTag("tab_spaces").performClick()
        waitFor("home")
    }

    /**
     * Gates 7, 8 and 9 on the device: the lists are the Hub's, a terminal the owner types into
     * shows its live output here (observe), and this device types only after Take control. Needs the argument `workspace` (a folder under the
     * sandbox Hub's roots); without it this part is skipped.
     */
    private fun watchATerminalTheOwnerTypesInto(deviceName: String) {
        rule.waitUntil(20_000) { rule.onAllNodesWithTag("machine").fetchSemanticsNodes().isNotEmpty() }
        rule.waitUntil(10_000) { screen().contains("Up to date") }
        shot("App-Home")
        val workspace = args.getString("workspace") ?: return
        val name = "tabterm${System.currentTimeMillis() % 100000}"
        val started = owner.json("POST", "/api/v1/terminals", JSONObject().put("kind", "shell").put("cwd", workspace).put("name", name))
        val address = started.getString("address")
        val core = JSONArray(owner.call("GET", "/api/v2/machines").second).objects().first { it.getString("role") == "hub-container" }.getString("core_id")
        // It appears in the list without a refresh (the event stream).
        rule.waitUntil(15_000) { screen().contains(name) }
        // The owner takes control in a browser-like socket and types.
        val typed = java.util.concurrent.CountDownLatch(1)
        val socket = owner.socket("/api/v2/attach/$core/$address?cols=80&rows=24&mode=take&fit=keep&client_id=${com.optermix.app.core.newClientId()}", "rea-terminal.v2") { ws ->
            ws.send(okio.ByteString.of(*"echo TAB-\$((6*7))-seen\r".toByteArray()))
            typed.countDown()
        }
        assertTrue("the owner's terminal socket opened", typed.await(15, java.util.concurrent.TimeUnit.SECONDS))
        rule.onNodeWithText(name, substring = true).performClick()
        waitFor("terminal_text")
        try {
            rule.waitUntil(20_000) { screen().contains("TAB-42-seen") }
        } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
            throw AssertionError("the terminal's output did not reach this screen; it shows: ${screen()}", e)
        }
        rule.onNodeWithTag("terminal_note").assertTextContains("Watching", substring = true)
        shot("App-Terminal")
        // Gate 13 (S10): on a wide screen (a tablet in landscape) the list stays beside the
        // terminal; on a narrow one the terminal takes the screen.
        assertEquals("two panes exactly on a wide screen in landscape (now ${widthDp()} x ${heightDp()} dp)", twoPanes(), rule.onAllNodesWithTag("home").fetchSemanticsNodes().isNotEmpty())
        // More output arrives while watching.
        socket.send(okio.ByteString.of(*"echo TAB-\$((7*7))-more\r".toByteArray()))
        rule.waitUntil(20_000) { screen().contains("TAB-49-more") }

        // Gate 9: while watching there is nothing to type into; after Take control a typed line
        // runs in the terminal, and the Hub names this device as the holder.
        assertTrue(rule.onAllNodesWithTag("input_line").fetchSemanticsNodes().isEmpty())
        take()
        rule.waitUntil(15_000) { screen().contains("You control it") }
        waitFor("input_line")
        rule.onNodeWithTag("input_line").performTextInput("printf '\\033[1;32mGREEN\\033[0m TAB-%s-typed\\n' \$((8*8))")
        rule.onNodeWithTag("send_button").performClick()
        runCatching { rule.waitUntil(20_000) { screen().contains("GREEN TAB-64-typed") } }.onFailure { throw AssertionError("the typed line's output did not appear; the screen shows: ${screen()}") }
        shot("App-Terminal-Control")
        val holder = owner.json("GET", "/api/v2/terminals/$core/$address").getJSONObject("lease").optJSONObject("holder")
        assertTrue("the lease names this device: $holder", holder?.optString("label").orEmpty().contains(deviceName))
        // A key from the keys row: Ctrl+C ends a running command.
        rule.onNodeWithTag("input_line").performTextInput("sleep 300")
        rule.onNodeWithTag("send_button").performClick()
        rule.onNodeWithTag("key_ctrl_c").performClick()
        rule.onNodeWithTag("input_line").performTextInput("echo TAB-\$((9*9))-after-ctrl-c")
        rule.onNodeWithTag("send_button").performClick()
        rule.waitUntil(20_000) { screen().contains("TAB-81-after-ctrl-c") }
        // S10: Direct typing. Every key goes to the terminal as it is pressed: the shell echoes
        // the text before Enter; Enter, an arrow and Ctrl+C come as a hardware keyboard sends them.
        rule.onNodeWithTag("key_mode").performClick()
        waitFor("direct_input")
        assertTrue("Direct has no line field", rule.onAllNodesWithTag("input_line").fetchSemanticsNodes().isEmpty())
        rule.onNodeWithTag("direct_input").performTextInput("echo TAB-\$((5*5))-direkt")
        rule.waitUntil(15_000) { screen().contains("echo TAB-\$((5*5))-direkt") }
        assertFalse("not run before Enter", screen().contains("TAB-25-direkt"))
        // A correction: Backspace twice, then the right letters.
        rule.onNodeWithTag("direct_input").performKeyInput { pressKey(Key.Backspace); pressKey(Key.Backspace) }
        rule.onNodeWithTag("direct_input").performTextInput("ct")
        rule.onNodeWithTag("direct_input").performKeyInput { pressKey(Key.Enter) }
        rule.waitUntil(20_000) { screen().contains("TAB-25-direct") }
        // Up recalls the line (the shell's history), Enter runs it again.
        rule.onNodeWithTag("direct_input").performKeyInput { pressKey(Key.DirectionUp); pressKey(Key.Enter) }
        runCatching { rule.waitUntil(20_000) { Regex("TAB-25-direct").findAll(screen()).count() >= 2 } }.onFailure { throw AssertionError("Up and Enter did not run the line again; the screen shows: ${screen()}") }
        // Ctrl+C from the keyboard ends a running command.
        rule.onNodeWithTag("direct_input").performTextInput("sleep 300")
        rule.onNodeWithTag("direct_input").performKeyInput { pressKey(Key.Enter) }
        rule.onNodeWithTag("direct_input").performKeyInput { withKeyDown(Key.CtrlLeft) { pressKey(Key.C) } }
        rule.onNodeWithTag("direct_input").performTextInput("echo TAB-\$((6*6))-after-keyboard-ctrl-c")
        rule.onNodeWithTag("direct_input").performKeyInput { pressKey(Key.Enter) }
        rule.waitUntil(20_000) { screen().contains("TAB-36-after-keyboard-ctrl-c") }
        // The keys row's Ctrl with a typed letter: Ctrl+L clears the screen.
        rule.onNodeWithTag("key_ctrl").performClick()
        rule.onNodeWithTag("direct_input").performTextInput("l")
        rule.waitUntil(15_000) { !screen().contains("TAB-36-after-keyboard-ctrl-c") }
        shot("App-Terminal-Direct")
        // Back to a line at a time for what follows.
        rule.onNodeWithTag("key_mode").performClick()
        waitFor("input_line")
        // Gate 12 (S9): a running agent's report (OSC 7501, never read from the screen; its `msg`
        // is base64 in the report, as the real agents send it) becomes a notification and a Needs
        // You card with the agent's own words; its finished turn offers Mark seen. The fake agent
        // asks for permission after 3 s, finishes 20 s later, and stays running.
        rule.onNodeWithTag("input_line").performTextInput(
            "sh -c 'printf \"\\033]7501;state=working:app=claude-code\\033\\\\\\\\\"; sleep 3; printf \"\\033]7501;state=blocked:app=claude-code:kind=permission:msg=UnVuIHRlc3RzPw==\\033\\\\\\\\\"; sleep 20; printf \"\\033]7501;state=done:app=claude-code\\033\\\\\\\\\"; sleep 120'",
        )
        rule.onNodeWithTag("send_button").performClick()
        // Away from the list (the Hub panel): the prompt is announced by a notification that
        // carries the agent's own words, shows nothing of them on a locked screen, and has no
        // buttons.
        rule.onNodeWithTag("back_button").performClick()
        waitFor("home")
        rule.onNodeWithTag("hub_button").performClick()
        waitFor("paired_title")
        val ref = "$core/$address"
        runCatching { rule.waitUntil(20_000) { notices().any { it.tag == ref } } }.onFailure { throw AssertionError("no notification for $ref; active: ${notices().map { "${it.tag}:${it.id}" }}") }
        val notice = notices().single { it.tag == ref }.notification
        assertEquals(
            listOf("Claude Code wants permission", "Run tests?", Notifier.CHANNEL_NEEDS, android.app.Notification.VISIBILITY_PRIVATE, "An agent needs you"),
            listOf(
                notice.extras.getCharSequence(android.app.Notification.EXTRA_TITLE).toString(), notice.extras.getCharSequence(android.app.Notification.EXTRA_TEXT).toString(), notice.channelId, notice.visibility,
                notice.publicVersion.extras.getCharSequence(android.app.Notification.EXTRA_TITLE).toString(),
            ),
        )
        assertTrue("a notification has no buttons: answering is done in the terminal", notice.actions.isNullOrEmpty())
        // Tapping it opens that terminal, watching.
        notice.contentIntent.send()
        waitFor("take_button", 15_000)
        rule.waitUntil(10_000) { screen().contains(name) }
        // Back from it, the Agents tab shows the same words on its card.
        rule.onNodeWithTag("back_button").performClick()
        waitFor("needs_you", 10_000)
        runCatching { rule.waitUntil(8_000) { screen().contains("Claude Code wants permission") && screen().contains("Run tests?") } }
            .onFailure { throw AssertionError("the Needs You card is not as expected; the screen shows: ${screen()}") }
        rule.onNodeWithTag("inbox_msg", useUnmergedTree = true).assertTextContains("Run tests?")
        assertTrue("no Mark seen and no answer buttons on a prompt", rule.onAllNodesWithTag("seen_button").fetchSemanticsNodes().isEmpty())
        shot("App-Needs-You")
        // The turn finishes while the list is on screen: the card changes, and the notification
        // of the prompt that is no longer there is taken away (none is posted for what is seen).
        rule.waitUntil(40_000) { screen().contains("Claude Code finished") }
        rule.waitUntil(10_000) { notices().none { it.tag == ref } }
        rule.onNodeWithTag("seen_button").performClick()
        rule.waitUntil(20_000) { rule.onAllNodesWithTag("needs_you").fetchSemanticsNodes().isEmpty() }
        // The app leaves the screen (its own streams close): the service still announces a new
        // prompt, here a question in Tamil from a second terminal.
        val words = "கோப்பை அழிக்கலாமா?"
        val coded = java.util.Base64.getEncoder().encodeToString(words.toByteArray())
        // (On the Spaces tab, which lists every terminal and says in one line who waits.)
        rule.onNodeWithTag("tab_spaces").performClick()
        waitFor("home")
        val other = owner.json("POST", "/api/v1/terminals", JSONObject().put("kind", "shell").put("cwd", workspace).put("name", "side${name.removePrefix("tabterm")}")).getString("address")
        rule.waitUntil(15_000) { screen().contains("side${name.removePrefix("tabterm")}") }
        scenario!!.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        val asked = owner.socket("/api/v2/attach/$core/$other?cols=80&rows=24&mode=take&fit=keep&client_id=${com.optermix.app.core.newClientId()}", "rea-terminal.v2") { ws ->
            val line = "sh -c 'printf \"\\033]7501;state=working:app=claude-code\\033\\\\\\\\\"; sleep 2; printf \"\\033]7501;state=blocked:app=claude-code:kind=question:msg=$coded\\033\\\\\\\\\"; sleep 120'\r"
            ws.send(okio.ByteString.of(*line.toByteArray()))
        }
        val deadline = System.currentTimeMillis() + 25_000
        while (notices().none { it.tag == "$core/$other" } && System.currentTimeMillis() < deadline) Thread.sleep(250)
        val offScreen = notices().singleOrNull { it.tag == "$core/$other" }?.notification ?: throw AssertionError("no notification while the app was off screen; active: ${notices().map { "${it.tag}:${it.id}" }}")
        assertEquals("Claude Code has a question" to words, offScreen.extras.getCharSequence(android.app.Notification.EXTRA_TITLE).toString() to offScreen.extras.getCharSequence(android.app.Notification.EXTRA_TEXT).toString())
        // Back on screen at the list: the card shows the same words, and its notification is
        // taken away (what it said is on screen now).
        scenario!!.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        rule.waitUntil(20_000) { screen().contains(words) }
        rule.waitUntil(10_000) { notices().none { it.tag == "$core/$other" } }
        shot("App-Needs-You-Tamil")
        // ^C ends that fake agent: its status clears and the card goes.
        asked.send(okio.ByteString.of(3))
        rule.waitUntil(20_000) { rule.onAllNodesWithTag("needs_you").fetchSemanticsNodes().isEmpty() }
        asked.close(1000, null)
        // In control again, ^C ends the first fake agent.
        rule.onNodeWithText(name, substring = true).performClick()
        waitFor("take_button")
        take()
        waitFor("input_line", 15_000)
        rule.onNodeWithTag("key_ctrl_c").performClick()
        // Release: watching again, nothing to type into, no holder on the Hub.
        rule.onNodeWithTag("release_button").performClick()
        rule.waitUntil(15_000) { rule.onAllNodesWithTag("input_line").fetchSemanticsNodes().isEmpty() && rule.onAllNodesWithTag("take_button").fetchSemanticsNodes().isNotEmpty() }
        rule.waitUntil(10_000) { owner.json("GET", "/api/v2/terminals/$core/$address").getJSONObject("lease").isNull("holder") }
        // Rotation (S10): the screen turns without the stream starting again: this device keeps
        // control through both turns. Upright the terminal has the screen (one pane); in
        // landscape on a tablet the list is beside it (two panes); a phone held sideways is wide
        // but low and keeps one pane.
        take()
        waitFor("release_button", 15_000)
        for (orientation in listOf(android.content.pm.ActivityInfo.SCREEN_ORIENTATION_PORTRAIT, android.content.pm.ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE)) {
            val portrait = orientation == android.content.pm.ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
            scenario!!.onActivity { it.requestedOrientation = orientation }
            rule.waitUntil(15_000) { (widthDp() < heightDp()) == portrait }
            rule.waitUntil(10_000) { rule.onAllNodesWithTag("terminal_text").fetchSemanticsNodes().isNotEmpty() }
            rule.waitUntil(10_000) { twoPanes() == rule.onAllNodesWithTag("home").fetchSemanticsNodes().isNotEmpty() }
            assertEquals("two panes exactly on a screen wide and high enough, in landscape (now ${widthDp()} x ${heightDp()} dp)", twoPanes(), rule.onAllNodesWithTag("home").fetchSemanticsNodes().isNotEmpty())
            assertTrue("control is kept through the turn: the same stream", rule.onAllNodesWithTag("release_button").fetchSemanticsNodes().isNotEmpty())
            shot(if (portrait) "App-Portrait" else if (twoPanes()) "App-Two-Pane" else "App-Landscape-One-Pane")
        }
        scenario!!.onActivity { it.requestedOrientation = android.content.pm.ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
        // Gate 10: the app leaves the screen and returns. Its streams were closed (the Hub took
        // the lease back); the terminal is watched again by itself, its last screen still there,
        // and it is live: taking control anew, a typed line runs.
        scenario!!.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        val gone = System.currentTimeMillis() + 10_000
        while (!owner.json("GET", "/api/v2/terminals/$core/$address").getJSONObject("lease").isNull("holder") && System.currentTimeMillis() < gone) Thread.sleep(200)
        assertTrue("leaving the screen gives the lease back", owner.json("GET", "/api/v2/terminals/$core/$address").getJSONObject("lease").isNull("holder"))
        scenario!!.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        runCatching { rule.waitUntil(20_000) { rule.onAllNodesWithTag("take_button").fetchSemanticsNodes().isNotEmpty() && screen().contains("Watching") } }
            .onFailure { throw AssertionError("the terminal was not watched again after the return; the screen shows: ${screen()}") }
        assertTrue("never controlled again by itself", rule.onAllNodesWithTag("release_button").fetchSemanticsNodes().isEmpty())
        take()
        waitFor("input_line", 15_000)
        rule.onNodeWithTag("input_line").performTextInput("echo TAB-\$((4*4))-resumed")
        rule.onNodeWithTag("send_button").performClick()
        rule.waitUntil(20_000) { screen().contains("TAB-16-resumed") }
        rule.onNodeWithTag("release_button").performClick()
        rule.waitUntil(15_000) { rule.onAllNodesWithTag("take_button").fetchSemanticsNodes().isNotEmpty() }
        socket.close(1000, null)
        rule.onNodeWithTag("back_button").performClick()
        waitFor("home")
    }

    /**
     * The pairing QR code (0.11.0). Its text, handed to the app as a QR scanner hands it over,
     * fills the form; the request goes only to a Hub whose key has the fingerprint the code names.
     */
    @Test
    fun aScannedCodeFillsTheFormAndPairsOnlyWithTheHubItNames() {
        val code = owner.openWindow()
        val fpr = owner.json("GET", "/api/v2/hub").getString("hub_fpr")
        fun link(k: String) = "optermix://pair?v=1&h=${java.net.URLEncoder.encode(hub, "UTF-8")}&c=$code&k=$k"
        fun scan(text: String) {
            val view = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(text)).setPackage(context.packageName).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
            assertTrue("the app takes pairing links", context.packageManager.queryIntentActivities(view, 0).any { it.activityInfo.name == MainActivity::class.java.name })
            context.startActivity(view)
        }
        waitFor("hub_address")
        // A code that names another key: the form is filled, and nothing is sent to this Hub.
        val other = if (fpr.startsWith("0")) "1" + fpr.drop(1) else "0" + fpr.drop(1)
        scan(link(other))
        waitFor("scanned_note")
        rule.onNodeWithTag("pair_button").performScrollTo().performClick()
        rule.waitUntil(20_000) { screen().contains("another key") }
        assertEquals("nothing reached the Hub", 0, owner.pending().length())
        assertNull(DeviceKey.load())
        // The Hub's own code: the request appears with this device's fingerprint; the owner approves.
        scan(link(fpr))
        rule.waitUntil(10_000) { screen().contains(fpr) }
        shot("App-Setup-Scanned")
        rule.onNodeWithTag("pair_button").performScrollTo().performClick()
        val fingerprint = shownFingerprint()
        val request = owner.pending().objects().single { it.getString("fingerprint") == fingerprint }
        assertEquals(200, owner.call("POST", "/api/v2/pairing/requests/${request.getString("request_id")}/approve", JSONObject().put("fingerprint_confirmed", true)).first)
        waitFor("home", 25_000)
        // A link that arrives while this device is paired changes nothing.
        scan(link(fpr))
        Thread.sleep(1500)
        waitFor("home")
    }

    @Test
    fun aWrongCodePairsNothingAndADeniedRequestEnds() {
        val code = owner.openWindow()
        val wrong = if (code.startsWith("0")) "1" + code.drop(1) else "0" + code.drop(1)
        enter(wrong, "Wrong code")
        rule.waitUntil(20_000) { rule.onAllNodesWithTag("fingerprint").fetchSemanticsNodes().isEmpty() && runCatching { rule.onNodeWithText("Wrong pairing code", substring = true).assertExists() }.isSuccess }
        shot("App-Setup-Wrong-Code")
        assertNull("no key is kept for a refused request", DeviceKey.load())
        assertEquals(0, owner.pending().length())

        // The right code: the request appears; the owner denies it; this device stops waiting.
        rule.onNodeWithTag("pairing_code").performTextClearance()
        rule.onNodeWithTag("pairing_code").performTextInput(code)
        rule.onNodeWithTag("pair_button").performScrollTo().performClick()
        val fingerprint = shownFingerprint()
        val request = owner.pending().objects().single { it.getString("fingerprint") == fingerprint }
        assertEquals(200, owner.call("POST", "/api/v2/pairing/requests/${request.getString("request_id")}/deny").first)
        waitFor("hub_address", 25_000)
        rule.onNodeWithText("denied on the Hub", substring = true).assertExists()
        assertNull(DeviceKey.load())
        assertFalse(owner.devices().objects().any { it.getString("pubkey_fpr") == fingerprint })
    }
}
