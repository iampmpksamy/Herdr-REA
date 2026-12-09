package com.optermix.app.ui

import android.Manifest
import android.content.Intent
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.Switch
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import com.optermix.app.notify.Notifier
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.optermix.app.PairState
import com.optermix.app.Status
import com.optermix.app.core.Fingerprint

val Accent = Color(0xFF44E5AE)
val Ground = Color(0xFF0B111A)
private val Card = Color(0xFF121B28)
private val Line = Color(0xFF233145)
private val Muted = Color(0xFF9FB0C3)
private val Warn = Color(0xFFF5B458)
private val Bad = Color(0xFFFF7A7A)

private val Scheme = darkColorScheme(
    primary = Accent, onPrimary = Ground, background = Ground, onBackground = Color.White, surface = Card, onSurface = Color.White,
    error = Bad, outline = Line, onSurfaceVariant = Muted,
)

@Composable
fun OpTermixTheme(content: @Composable () -> Unit) = MaterialTheme(colorScheme = Scheme, content = content)

/** One centered column, at most 560 dp wide (a phone fills it, a tablet centres it), scrolling above the keyboard. */
@Composable
private fun Page(content: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize().background(Ground).safeDrawingPadding().imePadding(), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 560.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Text("OpTermix", color = Accent, fontSize = 28.sp, fontWeight = FontWeight.Bold)
            content()
        }
    }
}

@Composable
private fun Panel(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Column(modifier.fillMaxWidth().background(Card, RoundedCornerShape(14.dp)).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(18.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) { content() }
}

@Composable
private fun Hint(text: String, color: Color = Muted) = Text(text, color = color, fontSize = 14.sp, lineHeight = 20.sp)

/** Not paired: the Hub's address, the owner's code and this device's name. */
@Composable
fun SetupScreen(state: PairState.Setup, defaultName: String, onPair: (address: String, code: String, name: String) -> Unit) {
    var address by rememberSaveable { mutableStateOf("") }
    var code by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf(defaultName) }
    Page {
        Text("Connect to your Hub", color = Color.White, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
        Hint("In the Hub's web app, open Pair a device and open a pairing window. Type its code here.")
        Panel {
            OutlinedTextField(address, { address = it }, Modifier.fillMaxWidth().testTag("hub_address"), label = { Text("Hub address") }, placeholder = { Text("hub.example.com") }, singleLine = true,
                enabled = !state.busy, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next, autoCorrectEnabled = false))
            OutlinedTextField(code, { code = it.take(16) }, Modifier.fillMaxWidth().testTag("pairing_code"), label = { Text("Pairing code") }, placeholder = { Text("XXXXX-XXXXX") }, singleLine = true,
                enabled = !state.busy, textStyle = MaterialTheme.typography.bodyLarge.copy(fontFamily = FontFamily.Monospace),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, keyboardType = KeyboardType.Ascii, imeAction = ImeAction.Next, autoCorrectEnabled = false))
            OutlinedTextField(name, { name = it.take(64) }, Modifier.fillMaxWidth().testTag("device_name"), label = { Text("This device's name") }, singleLine = true, enabled = !state.busy,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done))
            if (state.error != null) Hint(state.error, Bad)
            Button({ onPair(address, code, name) }, Modifier.fillMaxWidth().height(48.dp).testTag("pair_button"), enabled = !state.busy && address.isNotBlank() && code.isNotBlank()) {
                if (state.busy) CircularProgressIndicator(Modifier.size(20.dp), color = Ground, strokeWidth = 2.dp) else Text("Pair this device", fontWeight = FontWeight.SemiBold)
            }
        }
        Hint("This device makes a key that stays inside its secure hardware. No password is stored here. A paired device can see your machines and terminals and, after taking control, type into them.")
    }
}

/** The fingerprint as the web app shows it: 16 characters, four by four. */
@Composable
fun FingerprintGrid(fingerprint: String) {
    val cells = Fingerprint.cells(fingerprint)
    Column(Modifier.testTag("fingerprint").semantics(mergeDescendants = true) { contentDescription = "Fingerprint $fingerprint" }, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (cells.isEmpty()) Text(fingerprint, color = Color.White, fontFamily = FontFamily.Monospace)
        cells.chunked(4).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { c ->
                    Box(Modifier.size(52.dp).background(Ground, RoundedCornerShape(10.dp)).border(1.dp, Line, RoundedCornerShape(10.dp)), contentAlignment = Alignment.Center) {
                        Text(c.toString(), color = Color.White, fontFamily = FontFamily.Monospace, fontSize = 22.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
            }
        }
    }
}

/** The request is with the owner: compare, then approve on the Hub. */
@Composable
fun WaitingScreen(state: PairState.Waiting, onCancel: () -> Unit) {
    Page {
        Text("Approve on ${state.hubName}", color = Color.White, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.testTag("waiting_title"))
        Panel {
            Hint("The web app's Pair a device page shows a request from this device. Its fingerprint must be these same 16 characters. If anything differs, deny it there.")
            FingerprintGrid(state.fingerprint)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                CircularProgressIndicator(Modifier.size(18.dp), color = Accent, strokeWidth = 2.dp)
                Hint("Waiting for your approval in the web app…", Warn)
            }
            OutlinedButton(onCancel, Modifier.testTag("cancel_button")) { Text("Cancel") }
        }
    }
}

/** Paired: which Hub, whether it proved its key just now, and the way out. */
/**
 * Notifications for Needs You: off until turned on here. Turning it on asks Android's permission
 * and starts the service that keeps one connection to the Hub open (notify/NeedsYouService).
 */
@Composable
private fun NotifyPanel() {
    val context = LocalContext.current.applicationContext
    var on by remember { mutableStateOf(Notifier.enabled(context) && Notifier.allowed(context)) }
    var denied by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        denied = !granted
        if (granted) {
            Notifier.setEnabled(context, true)
            on = true
        }
    }
    fun settings(action: String) = runCatching {
        context.startActivity(Intent(action).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
    Panel {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("Notify me when an agent needs me", color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                Hint("OpTermix keeps one connection to your Hub open in the background and Android shows that it runs. It only listens: nothing is typed or answered from a notification.")
            }
            Switch(
                checked = on,
                onCheckedChange = { want ->
                    denied = false
                    when {
                        !want -> {
                            Notifier.setEnabled(context, false)
                            on = false
                        }
                        Notifier.allowed(context) -> {
                            Notifier.setEnabled(context, true)
                            on = true
                        }
                        else -> ask.launch(Manifest.permission.POST_NOTIFICATIONS)
                    }
                },
                modifier = Modifier.testTag("notify_switch"),
            )
        }
        if (denied) {
            Hint("Android does not let OpTermix show notifications. Allow them in the system settings, then turn this on.", Warn)
            OutlinedButton({ settings(Settings.ACTION_APP_NOTIFICATION_SETTINGS) }) { Text("Notification settings") }
        }
        if (on) {
            Hint("On a locked screen a notification says only that an agent needs you. Android may delay notifications while the device sleeps; allowing OpTermix to run unrestricted on battery makes them prompt.")
            OutlinedButton({ settings(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS) }, Modifier.testTag("battery_button")) { Text("Battery settings") }
        }
    }
}

@Composable
fun PairedScreen(state: PairState.Paired, onCheck: () -> Unit, onForget: () -> Unit, onBack: () -> Unit) {
    var confirm by rememberSaveable { mutableStateOf(false) }
    Page {
        Text("Paired with ${state.hubName}", color = Color.White, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.testTag("paired_title"))
        Panel {
            val (text, color) = when (val s = state.status) {
                Status.Unchecked, Status.Checking -> "Checking the connection…" to Muted
                Status.Connected -> "Connected. The Hub proved its key." to Accent
                Status.NotMyHub -> "This is not the Hub this device was paired with: its key is different. Nothing is sent to it. If you reset your Hub, forget it here and pair again." to Bad
                is Status.Problem -> s.text to Warn
            }
            Text(text, color = color, fontSize = 15.sp, lineHeight = 21.sp, modifier = Modifier.testTag("status"))
            Hint("Hub: ${state.hubUrl}")
            Hint("Hub key: ${state.hubFingerprint}")
            Hint("This device: ${state.deviceName}")
            // The two buttons go under each other where they do not fit side by side (a phone).
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Button(onCheck, Modifier.testTag("check_button"), enabled = !state.busy && state.status != Status.Checking) { Text("Check connection", maxLines = 1, softWrap = false) }
                OutlinedButton({ confirm = true }, Modifier.testTag("forget_button"), enabled = !state.busy, colors = ButtonDefaults.outlinedButtonColors(contentColor = Bad)) { Text("Forget this Hub", maxLines = 1, softWrap = false) }
            }
        }
        NotifyPanel()
        OutlinedButton(onBack, Modifier.testTag("hub_back")) { Text("Back to machines") }
        Hint("If this device is lost, revoke it in the Hub's web app (Settings › My devices).")
    }
    if (confirm) {
        AlertDialog(
            onDismissRequest = { confirm = false },
            title = { Text("Forget ${state.hubName}?") },
            text = { Text("This device tells the Hub to remove it and deletes its key. To use the Hub again it must pair again.") },
            confirmButton = { TextButton({ confirm = false; onForget() }, Modifier.testTag("forget_confirm")) { Text("Forget", color = Bad) } },
            dismissButton = { TextButton({ confirm = false }) { Text("Cancel") } },
        )
    }
    Spacer(Modifier.height(0.dp))
}
