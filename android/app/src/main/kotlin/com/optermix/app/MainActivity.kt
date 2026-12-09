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
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.optermix.app.ui.EmptyPane
import com.optermix.app.ui.Ground
import android.content.Intent
import androidx.compose.runtime.SideEffect
import com.optermix.app.notify.Notifier
import com.optermix.app.notify.Presence
import com.optermix.app.ui.HomeScreen
import com.optermix.app.ui.OpTermixTheme
import com.optermix.app.ui.PairedScreen
import com.optermix.app.ui.SetupScreen
import com.optermix.app.ui.TerminalScreen
import com.optermix.app.ui.WaitingScreen

/**
 * OpTermix for Android (M10): pair with a Hub (S5), then its machines and terminals (S6, S7); on
 * a wide screen the list and the open terminal side by side (S10).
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
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // The list of recent apps shows no picture of a terminal.
        setRecentsScreenshotEnabled(false)
        if (savedInstanceState == null) wanted.value = Notifier.ref(intent)
        setContent {
            OpTermixTheme {
                val pair by pairing.state.collectAsStateWithLifecycle()
                when (val s = pair) {
                    is PairState.Setup -> SetupScreen(s, pairing.defaultName, pairing::pair)
                    is PairState.Waiting -> WaitingScreen(s, pairing::cancel)
                    is PairState.Paired -> {
                        // The Hub panel (connection check, Forget) is one tap away from the lists.
                        var hubPanel by rememberSaveable { mutableStateOf(false) }
                        val h by home.state.collectAsStateWithLifecycle()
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
                                hubPanel = false
                                home.openTerminal(t)
                            }
                            if (t != null || h.live) wanted.value = null
                        }
                        BoxWithConstraints(Modifier.fillMaxSize().background(Ground)) {
                            // A tablet in landscape (840 dp and wider, and wider than tall): the list stays
                            // beside the terminal. Upright, the terminal gets the whole width.
                            val wide = maxWidth >= 840.dp && maxWidth > maxHeight
                            val onList = !hubPanel && (wide || open == null)
                            SideEffect { Presence.onList = onList }
                            // The list is on screen: its cards say what the notifications said.
                            LaunchedEffect(started, onList, h.inbox) { if (started && onList) Notifier.onScreen(applicationContext) }
                            val showHub = { hubPanel = true; pairing.check() }
                            when {
                                hubPanel -> {
                                    BackHandler { hubPanel = false }
                                    PairedScreen(s, pairing::check, { Notifier.setEnabled(applicationContext, false); home.stop(); pairing.forget() }, onBack = { hubPanel = false })
                                }
                                wide -> Row(Modifier.fillMaxSize().safeDrawingPadding()) {
                                    HomeScreen(h, home::openTerminal, showHub, home::openItem, home::markSeen, Modifier.width(400.dp).fillMaxHeight(), selected = open?.ref)
                                    if (open != null) {
                                        TerminalScreen(open, home::closeTerminal, home::takeControl, home::releaseControl, home::type, Modifier.weight(1f).fillMaxHeight(), pane = true)
                                    } else {
                                        EmptyPane(Modifier.weight(1f).fillMaxHeight())
                                    }
                                }
                                open != null -> TerminalScreen(open, home::closeTerminal, home::takeControl, home::releaseControl, home::type)
                                else -> HomeScreen(h, home::openTerminal, showHub, home::openItem, home::markSeen)
                            }
                        }
                    }
                }
            }
        }
    }
}
