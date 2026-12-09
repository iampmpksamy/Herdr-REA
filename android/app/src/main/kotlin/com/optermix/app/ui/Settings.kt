package com.optermix.app.ui

import android.Manifest
import android.content.Intent
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.optermix.app.PairState
import com.optermix.app.Status
import com.optermix.app.notify.Notifier

/** One row of a Settings card: an icon, a name with a line under it, and something at the right. */
@Composable
private fun SettingRow(icon: ImageVector, title: String, modifier: Modifier = Modifier, sub: String? = null, subColor: Color = Muted, subTag: String? = null, trailing: @Composable (() -> Unit)? = null) {
    Row(modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 14.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        IconTile(icon)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, color = Ink, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (sub != null) Text(sub, color = subColor, fontSize = 13.sp, lineHeight = 18.sp, modifier = if (subTag != null) Modifier.testTag(subTag) else Modifier)
        }
        trailing?.invoke()
    }
}

@Composable
private fun Value(text: String, mono: Boolean = false) = Text(text, color = Muted, fontSize = if (mono) 12.sp else 14.sp, fontFamily = if (mono) FontFamily.Monospace else FontFamily.Default, maxLines = 1, overflow = TextOverflow.Ellipsis)

/**
 * Notifications for Needs You: off until turned on here. Turning it on asks Android's permission
 * and starts the service that keeps one connection to the Hub open (notify/NeedsYouService).
 */
@Composable
private fun Notifications() {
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
    Group {
        SettingRow(Icons.Bell, "Notifications", sub = "Notify me when an agent needs me") {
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
                colors = SwitchDefaults.colors(checkedThumbColor = OnAccent, checkedTrackColor = Accent, uncheckedThumbColor = Muted, uncheckedTrackColor = Chip, uncheckedBorderColor = LineStrong),
            )
        }
        Text(
            "OpTermix keeps one connection to your Hub open in the background and Android shows that it runs. It only listens: nothing is typed or answered from a notification.",
            color = Muted, fontSize = 13.sp, lineHeight = 19.sp, modifier = Modifier.padding(start = 14.dp, end = 14.dp, bottom = 12.dp),
        )
        if (denied) {
            Hairline()
            Text("Android does not let OpTermix show notifications. Allow them in the system settings, then turn this on.", color = WarnText, fontSize = 13.sp, lineHeight = 19.sp, modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp))
            Hairline()
            SettingRow(Icons.Bell, "Notification settings", Modifier.clickable(role = Role.Button) { settings(Settings.ACTION_APP_NOTIFICATION_SETTINGS) }) { Icon(Icons.ChevronRight, null, Modifier.size(16.dp), tint = Faint) }
        }
        if (on) {
            Hairline()
            SettingRow(
                Icons.Battery, "Battery settings", Modifier.clickable(role = Role.Button) { settings(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS) }.testTag("battery_button"),
                sub = "On a locked screen a notification says only that an agent needs you. Android may delay notifications while the device sleeps; allowing OpTermix to run unrestricted on battery makes them prompt.",
            ) { Icon(Icons.ChevronRight, null, Modifier.size(16.dp), tint = Faint) }
        }
    }
}

/** Settings: which Hub, whether it proved its key just now, notifications, and the way out. */
@Composable
fun SettingsTab(state: PairState.Paired, onCheck: () -> Unit, onForget: () -> Unit, modifier: Modifier = Modifier) {
    var confirm by rememberSaveable { mutableStateOf(false) }
    val context = LocalContext.current
    val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull().orEmpty() }
    val checking = state.status == Status.Unchecked || state.status == Status.Checking
    TabPage("Settings", modifier) {
        // The Hub this device is paired with.
        Group {
            Row(Modifier.fillMaxWidth().padding(14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Box(Modifier.size(44.dp).background(KeyFace, CircleShape), contentAlignment = Alignment.Center) {
                    Text(state.hubName.firstOrNull { it.isLetterOrDigit() }?.uppercaseChar()?.toString() ?: "H", color = Ink, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(state.hubName, color = Ink, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag("paired_title"))
                    Text(state.hubUrl.removePrefix("https://").removePrefix("http://"), color = Muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                when (state.status) {
                    Status.Connected -> Pill("Connected", Tone.Ok)
                    Status.Unchecked, Status.Checking -> Pill("Checking…", Tone.Quiet)
                    else -> Pill("Not connected", Tone.Warn)
                }
            }
        }
        Group {
            val (text, color) = when (val s = state.status) {
                Status.Unchecked, Status.Checking -> "Checking the connection…" to Muted
                Status.Connected -> "Connected. The Hub proved its key." to OkText
                Status.NotMyHub -> "This is not the Hub this device was paired with: its key is different. Nothing is sent to it. If you reset your Hub, forget it here and pair again." to Bad
                is Status.Problem -> s.text to WarnText
            }
            SettingRow(Icons.Link, "Server connection", sub = text, subColor = color, subTag = "status") {
                QuietButton("Check", onCheck, Modifier.testTag("check_button"), enabled = !state.busy && !checking, height = 40.dp)
            }
            Hairline()
            SettingRow(Icons.Shield, "Hub key") { Value(state.hubFingerprint, mono = true) }
            Hairline()
            SettingRow(Icons.Devices, "This device") { Value(state.deviceName) }
        }
        Notifications()
        Group {
            SettingRow(Icons.Info, "About") { Value(listOf("OpTermix", version).filter { it.isNotBlank() }.joinToString(" ")) }
        }
        Group {
            Box(Modifier.fillMaxWidth().heightIn(min = 52.dp).clickable(enabled = !state.busy, role = Role.Button) { confirm = true }.testTag("forget_button"), contentAlignment = Alignment.Center) {
                Text("Forget this Hub", color = Bad, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            }
        }
        Text(
            "Forgetting this Hub keeps every terminal running. If this device is lost, revoke it in the Hub's web app (Settings › My devices).",
            color = Faint, fontSize = 13.sp, lineHeight = 19.sp, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
        )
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
}
