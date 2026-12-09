package com.optermix.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.optermix.app.ui.OpTermixTheme
import com.optermix.app.ui.PairedScreen
import com.optermix.app.ui.SetupScreen
import com.optermix.app.ui.WaitingScreen

/** OpTermix for Android (M10). S5: pair with a Hub; machines and terminals follow. */
class MainActivity : ComponentActivity() {
    private val model: PairViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            OpTermixTheme {
                val state by model.state.collectAsStateWithLifecycle()
                when (val s = state) {
                    is PairState.Setup -> SetupScreen(s, model.defaultName, model::pair)
                    is PairState.Waiting -> WaitingScreen(s, model::cancel)
                    is PairState.Paired -> PairedScreen(s, model::check, model::forget)
                }
            }
        }
    }
}
