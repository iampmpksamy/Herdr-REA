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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.optermix.app.ui.HomeScreen
import com.optermix.app.ui.OpTermixTheme
import com.optermix.app.ui.PairedScreen
import com.optermix.app.ui.SetupScreen
import com.optermix.app.ui.TerminalScreen
import com.optermix.app.ui.WaitingScreen

/**
 * OpTermix for Android (M10): pair with a Hub (S5), then its machines and terminals (S6, S7).
 * The Hub's streams are open only between onStart and onStop: nothing runs in the background.
 */
class MainActivity : ComponentActivity() {
    private val pairing: PairViewModel by viewModels()
    private val home: HomeViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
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
                        LifecycleStartEffect(Unit) {
                            home.start()
                            onStopOrDispose { home.stop() }
                        }
                        // A check that found the Hub refusing this device ends the streams too.
                        LaunchedEffect(s.status) { if (s.status is Status.Connected) home.start() }
                        val open = h.open
                        when {
                            hubPanel -> {
                                BackHandler { hubPanel = false }
                                PairedScreen(s, pairing::check, { home.stop(); pairing.forget() }, onBack = { hubPanel = false })
                            }
                            open != null -> TerminalScreen(open, home::closeTerminal, home::takeControl, home::releaseControl, home::type)
                            else -> HomeScreen(h, home::openTerminal, { hubPanel = true; pairing.check() }, home::openItem, home::markSeen)
                        }
                    }
                }
            }
        }
    }
}
