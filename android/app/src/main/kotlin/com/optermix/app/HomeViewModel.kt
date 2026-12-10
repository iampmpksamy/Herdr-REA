package com.optermix.app

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.optermix.app.core.HubClient
import com.optermix.app.core.Machine
import com.optermix.app.core.SyncModel
import com.optermix.app.core.Terminal
import com.optermix.app.core.newClientId
import com.optermix.app.device.DeviceKey
import com.optermix.app.device.HubStore
import com.optermix.vt.Vt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.json.JSONObject

/** The Hub's lists as this device shows them. */
data class HomeState(
    val hubName: String = "",
    val machines: List<Machine> = emptyList(),
    val terminals: List<Terminal> = emptyList(),
    /** Needs You: agents that wait for the person, newest first. */
    val inbox: List<com.optermix.app.core.InboxItem> = emptyList(),
    /** `live` once the first snapshot arrived; false while (re)connecting. */
    val live: Boolean = false,
    /** Why the stream is down for good (the device was removed, phones were turned off), else null. */
    val stopped: String? = null,
    val open: OpenTerminal? = null,
    /** The names of each machine's spaces and tabs (by machine id, then space id), where the Hub gave them. */
    val spaces: Map<String, Map<String, com.optermix.app.core.SpaceInfo>> = emptyMap(),
    /** When the Hub last sent a change that was applied here (this device's clock, Unix ms; 0: not yet). */
    val synced: Long = 0,
)

/** The terminal on screen: its text as libghostty-vt read the stream. */
data class OpenTerminal(
    val ref: String, val label: String, val text: String = "", val cols: Int = 80, val rows: Int = 24, val note: String = "Connecting…", val ended: Boolean = false,
    /** The screen as rows of styled spans (what is drawn); `text` is the same without styles. */
    val screen: List<List<com.optermix.app.core.Span>> = emptyList(),
    /** The cursor's column and row, when it is shown. */
    val cursor: Pair<Int, Int>? = null,
    /** True while this device holds the terminal's control lease: only then is typing sent. */
    val control: Boolean = false,
    /** Who controls it when this device does not. */
    val holder: String? = null,
    /** The program asked for application cursor keys (vim, less): arrows are sent as `ESC O A`. */
    val appCursor: Boolean = false,
    /**
     * The stream is open and the Hub said who may type: only then can control be asked for.
     * Before that there is no connection to ask on, and a press of Take control would be lost.
     */
    val live: Boolean = false,
)

/**
 * After pairing (S6 to S8): the Hub's machines and terminals through `rea-sync.v1`, and one
 * terminal at a time through `rea-terminal.v2`: watched (observe) until the person takes
 * control, and typed into only while this device holds the lease. Both sockets are signed
 * upgrades. They exist only while the app is on screen ([start], [stop]): nothing runs in the
 * background, and a return resumes the event stream from its cursor.
 */
class HomeViewModel(app: Application) : AndroidViewModel(app) {
    private val store = HubStore(app)
    private val model = SyncModel()
    private val _state = MutableStateFlow(HomeState())
    val state: StateFlow<HomeState> = _state
    private var events: WebSocket? = null
    private var loop: Job? = null
    private var terminal: WebSocket? = null

    /** Goes up with every attach and detach: a stream that is no longer the current one changes nothing. */
    @Volatile
    private var attach = 0

    /** When the Hub last proved its key to this process (elapsed time; 0: not yet). */
    @Volatile
    private var provenAt = 0L

    /** The terminal that was on screen when the app left it: watched again on return. */
    private var resume: Terminal? = null

    /** The layout version whose names were last asked for, by machine id. */
    private val named = HashMap<String, Long>()
    private var naming: Job? = null

    /** The app came to the screen: connect (or reconnect) the event stream. */
    fun start() {
        val paired = store.paired() ?: return
        val key = DeviceKey.load() ?: return
        // Back on screen: the terminal that was open is watched again (never controlled again by
        // itself: the person takes control anew).
        resume?.let { t ->
            resume = null
            openTerminal(t)
        }
        if (loop?.isActive == true) return
        _state.update { it.copy(hubName = paired.hub.hubName.ifEmpty { "OpTermix Hub" }, stopped = null) }
        loop = viewModelScope.launch {
            val client = HubClient(paired.hub.url)
            var wait = 1_000L
            while (true) {
                // First the Hub proves the key pinned at pairing over a fresh nonce (this also reads
                // its clock, so this device's signatures carry an acceptable time). No stream before that.
                val reachable = runCatching { withContext(Dispatchers.IO) { client.proves(key::sign, paired.hub.hubId, paired.hub.hubPubkey, paired.deviceId) } }
                if (reachable.getOrNull() == false) return@launch _state.update { it.copy(live = false, stopped = "This is not the Hub this device was paired with.") }
                // Refused before any stream (removed from the Hub, or phones turned off there).
                (reachable.exceptionOrNull() as? com.optermix.app.core.HubError)?.takeIf { it.status == 401 || it.status == 403 }?.let {
                    return@launch _state.update { it.copy(live = false, stopped = "The Hub ended this device's connection. Open Settings to check it.") }
                }
                if (reachable.isSuccess) {
                    provenAt = android.os.SystemClock.elapsedRealtime()
                    val closed = kotlinx.coroutines.CompletableDeferred<Int>()
                    events = client.socket(key::sign, paired.hub.hubId, paired.deviceId, "/api/v2/events", "rea-sync.v1", object : WebSocketListener() {
                        override fun onOpen(webSocket: WebSocket, response: Response) {
                            webSocket.send(model.subscribe())
                        }

                        override fun onMessage(webSocket: WebSocket, text: String) {
                            val msg = runCatching { JSONObject(text) }.getOrNull() ?: return
                            val changed = synchronized(model) { model.apply(msg) }
                            if (changed || msg.optString("type") == "snapshot") publish(live = true)
                            if (msg.optString("type") == "snapshot" || msg.optString("type") == "event") wait = 1_000L
                        }

                        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                            webSocket.close(1000, null)
                            closed.complete(code)
                        }

                        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                            closed.complete(code)
                        }

                        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                            // A refused upgrade: 401/403 say the device may not connect any more.
                            closed.complete(response?.code ?: 0)
                        }
                    })
                    val code = closed.await()
                    _state.update { it.copy(live = false) }
                    // 4401: the Hub ended this device's stream (revoked, or phones turned off). 401/403: refused.
                    if (code == 4401 || code == 401 || code == 403) {
                        return@launch _state.update { it.copy(stopped = "The Hub ended this device's connection. Open Settings to check it.") }
                    }
                }
                delay(wait)
                wait = (wait * 2).coerceAtMost(30_000)
            }
        }
    }

    /**
     * The app left the screen: no socket of the app stays open. The lists stay as they were, and
     * so does the open terminal's last screen, marked paused (its stream is closed, and a lease
     * this device held is given back).
     */
    fun stop() {
        loop?.cancel()
        loop = null
        naming?.cancel()
        naming = null
        events?.cancel()
        events = null
        val s = _state.value
        resume = s.open?.takeIf { !it.ended }?.let { o -> s.terminals.firstOrNull { it.ref == o.ref } }
        detach()
        _state.update { it.copy(live = false, open = if (resume != null) it.open?.copy(control = false, holder = null, note = "Paused") else null) }
    }

    /**
     * Ends the open terminal's stream. A lease this device holds is given back first: the Hub
     * would otherwise keep it for its 30 s grace (meant for a reload), and nobody types from a
     * screen that is gone. The close is the orderly one, so the release is sent before it.
     */
    private fun detach() {
        attach++
        val socket = terminal ?: return
        terminal = null
        if (_state.value.open?.control == true) socket.send("""{"type":"release"}""")
        if (!socket.close(1000, null)) socket.cancel()
    }

    /**
     * Reads the names of spaces and tabs of the machines whose layout changed (one signed GET a
     * machine, only while the app is on screen). Without them the lists still work: a space is
     * then shown under its first terminal's name.
     */
    private fun nameSpaces(machines: List<Machine>, layouts: Map<String, Long>) {
        val paired = store.paired() ?: return
        val key = DeviceKey.load() ?: return
        val stale = synchronized(named) { machines.filter { it.online && layouts[it.id] != null && named[it.id] != layouts[it.id] }.map { it.id to layouts.getValue(it.id) } }
        if (stale.isEmpty() || naming?.isActive == true) return
        naming = viewModelScope.launch(Dispatchers.IO) {
            // A burst of layout changes (someone drags a pane) is read once, after it settles.
            delay(400)
            val client = HubClient(paired.hub.url)
            runCatching { client.identity() }
            for ((machine, version) in stale) {
                val names = runCatching { com.optermix.app.core.SpaceInfo.parse(client.workspace(key::sign, paired.hub.hubId, paired.deviceId, machine)) }.getOrNull()
                synchronized(named) { named[machine] = version }
                if (names != null) _state.update { it.copy(spaces = it.spaces + (machine to names)) }
            }
            // What changed while this ran is read next.
            val (now, versions) = synchronized(model) { model.machines() to model.layouts() }
            naming = null
            nameSpaces(now, versions)
        }
    }

    private fun publish(live: Boolean) {
        val (machines, terminals, inbox) = synchronized(model) { Triple(model.machines(), model.terminals(), model.inbox()) }
        nameSpaces(machines, synchronized(model) { model.layouts() })
        _state.update { s ->
            // A terminal on screen that ended elsewhere says so.
            val open = s.open?.let { o -> if (!o.ended && terminals.none { it.ref == o.ref }) o.copy(note = "This terminal ended.", ended = true) else o }
            s.copy(machines = machines, terminals = terminals, inbox = inbox, live = live, open = open, synced = System.currentTimeMillis())
        }
    }

    /**
     * "Sync now": everything is read from the Hub anew (machines, terminals, Needs You and the
     * names of spaces), instead of only what changed since the last message. The open terminal's
     * own stream is not touched.
     */
    fun syncNow() {
        synchronized(model) { model.reset() }
        synchronized(named) { named.clear() }
        _state.update { it.copy(live = false) }
        // The stream ends here; the loop connects again within a second and gets a snapshot.
        events?.cancel()
    }

    /** "Mark seen" on a Needs You item (the Hub's event stream then takes it off the list). */
    fun markSeen(item: com.optermix.app.core.InboxItem) {
        val paired = store.paired() ?: return
        val key = DeviceKey.load() ?: return
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val client = HubClient(paired.hub.url)
                runCatching { client.identity() }
                client.inboxSeen(key::sign, paired.hub.hubId, paired.deviceId, item.id)
            }
        }
    }

    /** Opens the terminal a Needs You item is about. */
    fun openItem(item: com.optermix.app.core.InboxItem) {
        _state.value.terminals.firstOrNull { it.ref == item.ref }?.let(::openTerminal)
    }

    /** Watches one terminal (observe: nothing typed here is sent). */
    fun openTerminal(t: Terminal) {
        val paired = store.paired() ?: return
        val key = DeviceKey.load() ?: return
        // The same terminal again (a return to the app): its last screen stays until the new stream draws.
        val before = _state.value.open?.takeIf { it.ref == t.ref }
        detach()
        resume = null
        val mine = attach
        _state.update { it.copy(open = before?.copy(note = "Reconnecting…", ended = false, control = false, holder = null, live = false) ?: OpenTerminal(t.ref, t.label, cols = t.cols, rows = t.rows)) }
        val target = "/api/v2/attach/${t.coreId}/${t.address}?cols=${t.cols}&rows=${t.rows}&mode=observe&fit=keep&client_id=${newClientId()}"
        viewModelScope.launch(Dispatchers.IO) {
            val client = HubClient(paired.hub.url)
            // A terminal is opened only on a Hub that proved its key in the last ten minutes;
            // otherwise it proves it now.
            val proven = if (provenAt != 0L && android.os.SystemClock.elapsedRealtime() - provenAt < PROOF_MS) runCatching { client.identity() }.map { true }
            else runCatching { client.proves(key::sign, paired.hub.hubId, paired.hub.hubPubkey, paired.deviceId) }
            if (mine != attach) return@launch
            if (proven.getOrNull() != true) {
                val why = if (proven.isSuccess) "This is not the Hub this device was paired with." else "The Hub could not be reached."
                return@launch _state.update { s -> s.open?.takeIf { it.ref == t.ref }?.let { o -> s.copy(open = o.copy(note = why, ended = true, control = false)) } ?: s }
            }
            if (proven.getOrNull() == true && (provenAt == 0L || android.os.SystemClock.elapsedRealtime() - provenAt >= PROOF_MS)) provenAt = android.os.SystemClock.elapsedRealtime()
            val socket = client.socket(key::sign, paired.hub.hubId, paired.deviceId, target, "rea-terminal.v2", object : WebSocketListener() {
                // The terminal engine is used under this lock: by this socket's reader thread, and
                // by the one late refresh that shows the last bytes of a burst.
                private val lock = Any()
                private var vt: Vt? = null
                private var shown = 0L
                private var late: Job? = null

                private fun show(note: String? = null, ended: Boolean = false, force: Boolean = false) {
                    if (mine != attach) return
                    val now = System.currentTimeMillis()
                    if (!force && note == null && now - shown < FRAME_MS) {
                        // Output still streaming in: one refresh a frame later shows where it stopped.
                        if (late?.isActive != true) {
                            late = viewModelScope.launch(Dispatchers.IO) {
                                delay(FRAME_MS)
                                show(force = true)
                            }
                        }
                        return
                    }
                    shown = now
                    // No engine (not started yet, or ended): the screen stays as it was.
                    val read = synchronized(lock) { vt?.let { Triple(it.text() to it.styled(), it.cursor(), it.appCursor()) } }
                    val screen = read?.let { com.optermix.app.core.Sgr.parse(it.first.second) }
                    _state.update { s ->
                        s.open?.takeIf { it.ref == t.ref }?.let { o ->
                            val drawn = if (read != null && screen != null) o.copy(text = read.first.first, screen = screen, cursor = read.second, appCursor = read.third) else o
                            s.copy(open = drawn.copy(note = note ?: o.note, ended = ended || o.ended, control = o.control && !ended))
                        } ?: s
                    }
                }

                /** Who may type now: from `hello` and every `control` message of the Hub. */
                private fun mode(msg: JSONObject) {
                    if (mine != attach) return
                    val control = msg.optString("mode") == "control"
                    val holder = msg.optJSONObject("lease")?.optJSONObject("holder")
                    val who = holder?.takeIf { !it.optBoolean("you", false) }?.let { com.optermix.app.core.clean(it.optString("label"), 64) }
                    _state.update { s -> s.open?.takeIf { it.ref == t.ref }?.let { o -> s.copy(open = o.copy(control = control, holder = who, note = if (control) "You control it" else "Watching", live = true)) } ?: s }
                }

                private fun end(note: String) {
                    show(note, ended = true, force = true)
                    late?.cancel()
                    synchronized(lock) {
                        vt?.close()
                        vt = null
                    }
                }

                override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                    synchronized(lock) { vt?.write(bytes.toByteArray()) }
                    show()
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    val msg = runCatching { JSONObject(text) }.getOrNull() ?: return
                    when (msg.optString("type")) {
                        "hello" -> {
                            val info = msg.optJSONObject("terminal")
                            val cols = (info?.optInt("cols", t.cols) ?: t.cols).coerceIn(10, 500)
                            val rows = (info?.optInt("rows", t.rows) ?: t.rows).coerceIn(2, 300)
                            synchronized(lock) { vt = runCatching { Vt(cols, rows) }.getOrNull() }
                            _state.update { s -> s.open?.takeIf { it.ref == t.ref }?.let { o -> s.copy(open = o.copy(cols = cols, rows = rows)) } ?: s }
                            mode(msg)
                            show(if (synchronized(lock) { vt } == null) "The terminal engine could not start." else null, force = true)
                        }
                        "control" -> {
                            mode(msg)
                            show(force = true)
                        }
                        "size" -> {
                            val cols = msg.optInt("cols", 0)
                            val rows = msg.optInt("rows", 0)
                            if (cols in 10..500 && rows in 2..300) {
                                synchronized(lock) { vt?.resize(cols, rows) }
                                _state.update { s -> s.open?.takeIf { it.ref == t.ref }?.let { o -> s.copy(open = o.copy(cols = cols, rows = rows)) } ?: s }
                                show(force = true)
                            }
                        }
                        "exit" -> end("The program ended.")
                        "lost" -> end(if (msg.optString("reason") == "machine_offline") "Its machine went offline." else "The connection to this terminal was lost.")
                        "error" -> show(com.optermix.app.core.clean(msg.optString("message"), 160).ifEmpty { "The Hub refused this terminal." }, force = true)
                    }
                }

                override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                    webSocket.close(1000, null)
                }

                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                    end(if (code == 4401) "The Hub ended this device's connection." else "Closed.")
                }

                override fun onFailure(webSocket: WebSocket, e: Throwable, response: Response?) {
                    end(if (response != null) "The Hub refused this terminal (${response.code})." else "The connection was lost.")
                }
            })
            // Closed or replaced while this one was connecting: it is not kept.
            if (mine == attach) terminal = socket else socket.cancel()
        }
    }

    /** "Take control": asks the Hub for this terminal's lease (the Hub's `control` answer decides). */
    fun takeControl() {
        val open = _state.value.open ?: return
        if (open.live && !open.ended) terminal?.send("""{"type":"take"}""")
    }

    /** Gives the lease back; this device watches again. */
    fun releaseControl() {
        if (_state.value.open?.control == true) terminal?.send("""{"type":"release"}""")
    }

    /**
     * Types into the terminal: sent only while this device holds control (the Hub drops it
     * otherwise too). Never queued: with no open stream it is not sent, now or later.
     */
    fun type(text: String) {
        val open = _state.value.open ?: return
        if (!open.control || open.ended || text.isEmpty()) return
        val bytes = text.toByteArray()
        if (bytes.size <= MAX_INPUT) terminal?.send(ByteString.of(*bytes))
    }

    fun closeTerminal() {
        detach()
        resume = null
        _state.update { it.copy(open = null) }
    }

    override fun onCleared() = stop()

    private companion object {
        /** The screen text is re-read at most this often while output streams in. */
        const val FRAME_MS = 50L

        /** How long a proof of the Hub's key stands before a terminal asks for a new one. */
        const val PROOF_MS = 10 * 60_000L

        /** One message of typed input (`limits::CLIENT_INPUT_MAX` is 64 KiB; a line is far less). */
        const val MAX_INPUT = 16 * 1024
    }
}
