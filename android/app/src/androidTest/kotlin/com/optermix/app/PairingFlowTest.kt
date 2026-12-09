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
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.optermix.app.device.DeviceKey
import com.optermix.app.device.HubStore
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
        scenario = ActivityScenario.launch(MainActivity::class.java)
    }

    @After
    fun stop() {
        scenario?.close()
        if (hub.isNotEmpty()) {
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

    private fun waitForStatus(text: String, ms: Long = 20_000) = rule.waitUntil(ms) {
        rule.onAllNodesWithTag("status").fetchSemanticsNodes().any { n -> n.config.getOrNull(SemanticsProperties.Text)?.any { it.text.contains(text) } == true }
    }

    private fun enter(code: String, name: String) {
        waitFor("hub_address")
        rule.onNodeWithTag("hub_address").performTextInput(hub)
        rule.onNodeWithTag("pairing_code").performTextInput(code)
        rule.onNodeWithTag("device_name").performTextClearance()
        rule.onNodeWithTag("device_name").performTextInput(name)
        rule.onNodeWithTag("pair_button").performClick()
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
        watchATerminalTheOwnerTypesInto(name)
        rule.onNodeWithTag("hub_button").performClick()
        waitFor("paired_title")
        rule.onNodeWithTag("paired_title").assertTextContains("Paired with", substring = true)
        waitForStatus("Connected")
        shot("App-Paired")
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

        // Forget this Hub: the key and what was stored are gone; the first screen is back.
        rule.onNodeWithTag("forget_button").performClick()
        rule.onNodeWithTag("forget_confirm").performClick()
        waitFor("hub_address")
        assertNull(DeviceKey.load())
        assertNull(HubStore(context).paired())
    }

    /**
     * Gates 7, 8 and 9 on the device: the lists are the Hub's, a terminal the owner types into
     * shows its live output here (observe), and this device types only after Take control. Needs the argument `workspace` (a folder under the
     * sandbox Hub's roots); without it this part is skipped.
     */
    private fun watchATerminalTheOwnerTypesInto(deviceName: String) {
        rule.waitUntil(20_000) { rule.onAllNodesWithTag("machine").fetchSemanticsNodes().isNotEmpty() }
        rule.waitUntil(10_000) { screen().contains("Live") }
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
        // More output arrives while watching.
        socket.send(okio.ByteString.of(*"echo TAB-\$((7*7))-more\r".toByteArray()))
        rule.waitUntil(20_000) { screen().contains("TAB-49-more") }

        // Gate 9: while watching there is nothing to type into; after Take control a typed line
        // runs in the terminal, and the Hub names this device as the holder.
        assertTrue(rule.onAllNodesWithTag("input_line").fetchSemanticsNodes().isEmpty())
        rule.onNodeWithTag("take_button").performClick()
        rule.waitUntil(15_000) { screen().contains("You control it") }
        waitFor("input_line")
        rule.onNodeWithTag("input_line").performTextInput("printf '\\033[1;32mGREEN\\033[0m TAB-%s-typed\\n' \$((8*8))")
        rule.onNodeWithTag("send_button").performClick()
        rule.waitUntil(20_000) { screen().contains("GREEN TAB-64-typed") }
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
        // Gate 12 (S9): a running agent's report (OSC 7501, never read from the screen) becomes a
        // Needs You card on the device; its finished turn offers Mark seen, which takes it off the
        // list. The fake agent asks for permission, finishes 12 s later, and stays running.
        rule.onNodeWithTag("input_line").performTextInput(
            "sh -c 'printf \"\\033]7501;state=working:app=claude\\033\\\\\\\\\"; sleep 1; printf \"\\033]7501;state=blocked:app=claude:kind=permission:msg=Run tests?\\033\\\\\\\\\"; sleep 12; printf \"\\033]7501;state=done:app=claude\\033\\\\\\\\\"; sleep 120'",
        )
        rule.onNodeWithTag("send_button").performClick()
        rule.onNodeWithTag("back_button").performClick()
        waitFor("needs_you", 10_000)
        // (This core keeps no message for this report form; the kind and the agent come through.)
        runCatching { rule.waitUntil(8_000) { screen().contains("Claude Code wants permission") } }
            .onFailure { throw AssertionError("the Needs You card is not as expected; the screen shows: ${screen()}") }
        assertTrue("no Mark seen and no answer buttons on a prompt", rule.onAllNodesWithTag("seen_button").fetchSemanticsNodes().isEmpty())
        shot("App-Needs-You")
        rule.waitUntil(30_000) { screen().contains("Claude Code finished") }
        rule.onNodeWithTag("seen_button").performClick()
        rule.waitUntil(20_000) { rule.onAllNodesWithTag("needs_you").fetchSemanticsNodes().isEmpty() }
        // A card opens its terminal; in control again, ^C ends the fake agent.
        rule.onNodeWithText(name, substring = true).performClick()
        waitFor("take_button")
        rule.onNodeWithTag("take_button").performClick()
        waitFor("input_line", 15_000)
        rule.onNodeWithTag("key_ctrl_c").performClick()
        // Release: watching again, nothing to type into, no holder on the Hub.
        rule.onNodeWithTag("release_button").performClick()
        rule.waitUntil(15_000) { rule.onAllNodesWithTag("input_line").fetchSemanticsNodes().isEmpty() && rule.onAllNodesWithTag("take_button").fetchSemanticsNodes().isNotEmpty() }
        rule.waitUntil(10_000) { owner.json("GET", "/api/v2/terminals/$core/$address").getJSONObject("lease").isNull("holder") }
        socket.close(1000, null)
        rule.onNodeWithTag("back_button").performClick()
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
        rule.onNodeWithTag("pair_button").performClick()
        val fingerprint = shownFingerprint()
        val request = owner.pending().objects().single { it.getString("fingerprint") == fingerprint }
        assertEquals(200, owner.call("POST", "/api/v2/pairing/requests/${request.getString("request_id")}/deny").first)
        waitFor("hub_address", 25_000)
        rule.onNodeWithText("denied on the Hub", substring = true).assertExists()
        assertNull(DeviceKey.load())
        assertFalse(owner.devices().objects().any { it.getString("pubkey_fpr") == fingerprint })
    }
}
