package com.optermix.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.Dispatchers
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.testTag
import com.optermix.app.core.Spaces
import com.optermix.app.ui.AgentsTab
import com.optermix.app.ui.BottomTabs
import com.optermix.app.ui.EmptyPane
import com.optermix.app.ui.Line
import com.optermix.app.ui.MachinesTab
import com.optermix.app.ui.NavRail
import com.optermix.app.ui.SettingsTab
import com.optermix.app.ui.SpacesTab
import com.optermix.app.ui.Tab
import com.optermix.app.ui.Ground
import android.content.Intent
import androidx.compose.runtime.SideEffect
import com.optermix.app.notify.Notifier
import com.optermix.app.notify.Presence
import com.optermix.app.ui.OpTermixTheme
import com.optermix.app.ui.SetupScreen
import com.optermix.app.ui.TerminalScreen
import com.optermix.app.ui.WaitingScreen

/**
 * OpTermix for Android (M10): pair with a Hub (S5), then its spaces, agents and machines on four
 * tabs (S6, S7; the look is design/uiux-v1); on a wide screen a rail, the lists and the open
 * terminal side by side (S10).
 * The app's own streams are open only between onStart and onStop. The one thing that may run in
 * the background is the notification service, when the person turned it on (notify/).
 */
class MainActivity : ComponentActivity() {
    private val pairing: PairViewModel by viewModels()
    private val home: HomeViewModel by viewModels()

    /** The terminal a tapped notification asks for, until it is opened. */
    private val wanted = mutableStateOf<String?>(null)

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        Notifier.ref(intent)?.let { wanted.value = it }
        pairingLink(intent)
    }

    /**
     * A pairing link another app handed over (what the Hub's QR code says, read by a QR scanner):
     * it fills the form like a scan in this app, and only while this device is not paired.
     */
    private fun pairingLink(intent: Intent?) {
        if (intent?.action == Intent.ACTION_VIEW) intent.dataString?.let { pairing.offer(it) }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // The list of recent apps shows no picture of a terminal. Before Android 13 the only way
        // to say so is to mark the window secure, which also keeps it out of screenshots (a debug
        // build leaves it, so that the device tests can take their pictures).
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) setRecentsScreenshotEnabled(false)
        else if (!BuildConfig.DEBUG) window.setFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE, android.view.WindowManager.LayoutParams.FLAG_SECURE)
        if (savedInstanceState == null) {
            wanted.value = Notifier.ref(intent)
            pairingLink(intent)
        }
        setContent {
            OpTermixTheme {
                // The view models change their state on network threads. It is handed to the screen
                // on the main thread, said here outright: left to the composition's own context, a
                // change resumes the collector wherever it was made when that context has no
                // dispatcher of its own, as under the UI test rule (there a frame then ran on a
                // network thread and the test stopped; seen on the Galaxy J8).
                val onMain = Dispatchers.Main.immediate
                val pair by pairing.state.collectAsStateWithLifecycle(context = onMain)
                when (val s = pair) {
                    is PairState.Setup -> {
                        val scanned by pairing.scanned.collectAsStateWithLifecycle(context = onMain)
                        SetupScreen(s, pairing.defaultName, pairing::pair, scanned, pairing::offer, pairing::taken)
                    }
                    is PairState.Waiting -> WaitingScreen(s, pairing::cancel)
                    is PairState.Paired -> {
                        // The four places of the app; Spaces is where it opens.
                        var tab by rememberSaveable { mutableStateOf(Tab.Spaces) }
                        val h by home.state.collectAsStateWithLifecycle(context = onMain)
                        var started by remember { mutableStateOf(false) }
                        LifecycleStartEffect(Unit) {
                            home.start()
                            Presence.started = true
                            started = true
                            // The service runs again if the person had notifications on.
                            Notifier.start(applicationContext)
                            onStopOrDispose {
                                Presence.started = false
                                started = false
                                home.stop()
                            }
                        }
                        // A check that found the Hub refusing this device ends the streams too.
                        LaunchedEffect(s.status) { if (s.status is Status.Connected) home.start() }
                        val open = h.open
                        // A tapped notification: its terminal opens once the Hub's list has it.
                        LaunchedEffect(wanted.value, h.terminals, h.live) {
                            val ref = wanted.value ?: return@LaunchedEffect
                            val t = h.terminals.firstOrNull { it.ref == ref }
                            if (t != null) {
                                // Back from that terminal is the Agents tab, where its card is.
                                tab = Tab.Agents
                                home.openTerminal(t)
                            }
                            if (t != null || h.live) wanted.value = null
                        }
                        BoxWithConstraints(Modifier.fillMaxSize().background(Ground)) {
                            // A tablet in landscape (840 dp and wider, and wider than tall): the lists stay
                            // beside the terminal. Upright, and on a phone, the terminal gets the whole screen.
                            // (A phone held sideways is wide but low: it keeps one pane.)
                            val wide = maxWidth >= 840.dp && maxWidth > maxHeight && maxHeight >= 480.dp
                            val tablet = minOf(maxWidth, maxHeight) >= 600.dp
                            // The lists that show Needs You are on screen.
                            val onList = (tab == Tab.Spaces || tab == Tab.Agents) && (wide || open == null)
                            SideEffect { Presence.onList = onList }
                            // Their cards say what the notifications said.
                            LaunchedEffect(started, onList, h.inbox) { if (started && onList) Notifier.onScreen(applicationContext) }
                            val pick: (Tab) -> Unit = { t ->
                                tab = t
                                // Settings shows whether the Hub proves its key right now.
                                if (t == Tab.Settings) pairing.check()
                            }
                            // What stands around an open terminal: the other terminals of its space, and its Needs You item.
                            val current = open?.let { o -> h.terminals.firstOrNull { it.ref == o.ref } }
                            val siblings = current?.let { Spaces.siblings(it, h.terminals) }.orEmpty()
                            val tabNames = current?.spaceId?.let { h.spaces[current.machineId]?.get(it)?.tabs }.orEmpty()
                            val asking = open?.let { o -> h.inbox.firstOrNull { it.ref == o.ref } }
                            val page: @Composable (Modifier) -> Unit = { m ->
                                when (tab) {
                                    Tab.Spaces -> SpacesTab(h, home::openTerminal, { pick(Tab.Agents) }, m.testTag("home"), selected = open?.ref)
                                    Tab.Agents -> AgentsTab(h, home::openTerminal, home::openItem, home::markSeen, m.testTag("home"))
                                    Tab.Machines -> MachinesTab(h, s.deviceName, tablet, m.testTag("home"))
                                    Tab.Settings -> SettingsTab(s, h, pairing::check, { Notifier.setEnabled(applicationContext, false); home.stop(); pairing.forget() }, home::syncNow, m)
                                }
                            }
                            // Back from another tab goes to Spaces first (an open terminal closes before that).
                            BackHandler(enabled = tab != Tab.Spaces && open == null) { tab = Tab.Spaces }
                            when {
                                wide -> Row(Modifier.fillMaxSize().safeDrawingPadding()) {
                                    NavRail(tab, h.inbox.size, pick)
                                    page(Modifier.width(380.dp).fillMaxHeight())
                                    Box(Modifier.width(1.dp).fillMaxHeight().background(Line))
                                    if (open != null) {
                                        TerminalScreen(open, home::closeTerminal, home::takeControl, home::releaseControl, home::type, Modifier.weight(1f).fillMaxHeight(), pane = true,
                                            siblings = siblings, tabNames = tabNames, onSwitch = home::openTerminal, asking = asking)
                                    } else {
                                        EmptyPane(Modifier.weight(1f).fillMaxHeight())
                                    }
                                }
                                open != null -> TerminalScreen(open, home::closeTerminal, home::takeControl, home::releaseControl, home::type,
                                    siblings = siblings, tabNames = tabNames, onSwitch = home::openTerminal, asking = asking)
                                else -> Column(Modifier.fillMaxSize().safeDrawingPadding()) {
                                    Box(Modifier.weight(1f).fillMaxWidth()) { page(Modifier) }
                                    BottomTabs(tab, h.inbox.size, pick)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
