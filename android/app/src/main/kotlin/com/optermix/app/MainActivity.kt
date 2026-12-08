package com.optermix.app

import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.optermix.vt.Native
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private val Accent = Color(0xFF44E5AE)
private val Ground = Color(0xFF0B111A)
private const val TAG = "OpTermix"

/** S0 check screen: libghostty-vt through JNI and the Keystore key check. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { S0Screen() }
    }
}

@Composable
private fun S0Screen() {
    var vt by remember { mutableStateOf("…") }
    var key by remember { mutableStateOf<DeviceKey.Check?>(null) }
    LaunchedEffect(Unit) {
        vt = withContext(Dispatchers.Default) {
            runCatching {
                Native.plainText("hello \u001b[1;32mOpTermix\u001b[0m\r\nline 2\u001b[2;3HX".toByteArray(), 40, 5)
                    ?: "error: libghostty-vt returned null"
            }.getOrElse { "error: ${it.javaClass.simpleName}: ${it.message}" }
        }
        Log.i(TAG, "s0 vt=" + vt.replace("\n", "\\n"))
        key = withContext(Dispatchers.Default) { DeviceKey.selfTest() }
        Log.i(TAG, "s0 p256=${key?.p256}")
        Log.i(TAG, "s0 ed25519=${key?.ed25519}")
    }
    Column(Modifier.fillMaxSize().background(Ground).safeDrawingPadding().padding(24.dp)) {
        Text("OpTermix", color = Accent, fontSize = 32.sp)
        Text("M10 S0 check", color = Color.White, modifier = Modifier.padding(bottom = 16.dp))
        Text("libghostty-vt:", color = Accent)
        Text(vt, color = Color.White, fontFamily = FontFamily.Monospace, modifier = Modifier.padding(bottom = 16.dp))
        Text("Keystore P-256:", color = Accent)
        Text(key?.p256 ?: "…", color = Color.White, modifier = Modifier.padding(bottom = 8.dp))
        Text("Keystore Ed25519:", color = Accent)
        Text(key?.ed25519 ?: "…", color = Color.White)
    }
}
