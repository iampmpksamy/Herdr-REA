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
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.activity.compose.BackHandler
import com.optermix.app.HomeState
import androidx.core.net.toUri
import com.optermix.app.core.Downloads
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

/** A page under Settings: the way back, its title, its cards. */
@Composable
private fun SubPage(title: String, onBack: () -> Unit, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    BackHandler(onBack = onBack)
    Box(modifier.fillMaxSize().background(Ground), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 640.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                SquareButton(Icons.ChevronLeft, "Back to Settings", onBack, Modifier.testTag("settings_back"), container = Color.Transparent)
                Text(title, color = Ink, fontSize = 22.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag("settings_page"))
            }
            content()
        }
    }
}

/** One line of a list of facts: a small icon and what it says. */
@Composable
private fun Fact(icon: ImageVector, tint: Color, title: String, about: String? = null) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 11.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Icon(icon, null, Modifier.padding(top = 2.dp).size(18.dp), tint = tint)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, color = Ink, fontSize = 15.sp, lineHeight = 21.sp)
            if (about != null) Text(about, color = Muted, fontSize = 13.sp, lineHeight = 19.sp)
        }
    }
}

private fun syncWord(home: HomeState): String = if (home.live) "Up to date" else if (home.stopped != null) "Stopped" else "Connecting…"

/**
 * Synchronization: whether this device's lists are current, "Sync now", and plainly what goes
 * between this device and the Hub and what never does (the lists of the UI/UX v1 welcome screen,
 * as they hold for a phone).
 */
@Composable
private fun SyncPage(home: HomeState, onSyncNow: () -> Unit, onBack: () -> Unit, modifier: Modifier = Modifier) {
    SubPage("Synchronization", onBack, modifier) {
        Group {
            Row(Modifier.fillMaxWidth().padding(14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                IconTile(Icons.Sync, if (home.live) Ok else Muted)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(syncWord(home), color = Ink, fontSize = 16.sp, fontWeight = FontWeight.Medium, modifier = Modifier.testTag("sync_state"))
                    val at = if (home.synced > 0) "Last change from the Hub at ${java.text.DateFormat.getTimeInstance().format(java.util.Date(home.synced))}" else "Nothing received from the Hub yet"
                    Text(home.stopped ?: at, color = Muted, fontSize = 13.sp, lineHeight = 19.sp)
                }
            }
            Hairline()
            Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                val agents = home.terminals.count { it.agentState != null }
                Text("${home.machines.size} machines · ${home.terminals.size} terminals · $agents agents · ${home.inbox.size} need you", color = Muted, fontSize = 13.sp, lineHeight = 19.sp, modifier = Modifier.weight(1f))
                QuietButton("Sync now", onSyncNow, Modifier.testTag("sync_now"), enabled = home.stopped == null, height = 40.dp)
            }
        }
        SectionLabel("What syncs with the Hub")
        Group {
            Fact(Icons.Check, Ok, "Machine names and whether they are online")
            Hairline()
            Fact(Icons.Check, Ok, "Spaces, tabs and terminal names")
            Hairline()
            Fact(Icons.Check, Ok, "Agent status and Needs you requests", "with the agent's own words")
            Hairline()
            Fact(Icons.Check, Ok, "Who controls a terminal")
        }
        SectionLabel("What never syncs")
        Group {
            Fact(Icons.Lock, Muted, "Terminal text", "Shown live only while you watch a terminal. This app keeps none of it.")
            Hairline()
            Fact(Icons.Lock, Muted, "SSH keys, provider logins and shell history", "They stay on the machine they are on.")
            Hairline()
            Fact(Icons.Lock, Muted, "Passwords", "None is typed into this app or kept on this device: it signs with a key in its secure hardware.")
        }
        Text(
            "The lists are live while this app is on screen. With it closed nothing is read, unless you turned notifications on: then one connection listens for Needs you.",
            color = Faint, fontSize = 13.sp, lineHeight = 19.sp, modifier = Modifier.padding(horizontal = 4.dp, vertical = 6.dp),
        )
    }
}

/** Get the apps: OpTermix for every kind of device, as files of the release this app belongs to. */
@Composable
private fun AppsPage(version: String, hubUrl: String, onBack: () -> Unit, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    fun open(url: String) = runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    fun share(what: String, url: String) = runCatching {
        context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_SUBJECT, what).putExtra(Intent.EXTRA_TEXT, url), null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    @Composable
    fun App(icon: ImageVector, title: String, about: String, action: String, tag: String, onClick: () -> Unit) {
        Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 14.dp, vertical = 10.dp).testTag("app_row"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            IconTile(icon)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, color = Ink, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(about, color = Muted, fontSize = 13.sp, lineHeight = 18.sp)
            }
            QuietButton(action, onClick, Modifier.testTag(tag), height = 40.dp)
        }
    }
    SubPage("Get the apps", onBack, modifier) {
        Text("OpTermix for your other devices. A desktop app works by itself; paired with your Hub, its terminals are reachable from here.", color = Muted, fontSize = 14.sp, lineHeight = 20.sp, modifier = Modifier.padding(horizontal = 4.dp))
        Group {
            App(Icons.Monitor, "Windows", "x64 · installer (.msi)", "Share link", "app_windows") { share("OpTermix for Windows", Downloads.url(Downloads.File.WINDOWS_MSI, version)) }
            Hairline()
            App(Icons.Laptop, "Linux", "Ubuntu 24.04, x86-64 · .deb", "Share link", "app_linux") { share("OpTermix for Linux", Downloads.url(Downloads.File.LINUX_DEB, version)) }
            Hairline()
            App(Icons.Phone, "Android", "Android 10 or later · .apk · this app is ${version.ifBlank { "installed" }}", "Download", "app_android") { open(Downloads.url(Downloads.File.ANDROID_APK, version)) }
            Hairline()
            App(Icons.Link, "Web app", hubUrl.removePrefix("https://").removePrefix("http://") + " · in any browser, no install", "Open", "app_web") { open(hubUrl) }
        }
        Group {
            SettingRow(Icons.Download, "All files and release notes", Modifier.clickable(role = Role.Button) { open(Downloads.LATEST) }.testTag("app_releases"), sub = Downloads.RELEASES.removePrefix("https://")) { Icon(Icons.ChevronRight, null, Modifier.size(16.dp), tint = Faint) }
        }
        Text(
            "The files come from the project's release page on GitHub. The desktop builds are not code-signed yet: compare the SHA-256 checksums listed there.",
            color = Faint, fontSize = 13.sp, lineHeight = 19.sp, modifier = Modifier.padding(horizontal = 4.dp, vertical = 6.dp),
        )
    }
}

/**
 * Open-source licences: the software inside this app and the texts of its licences, as
 * scripts/android-notices.py wrote them from what the release build contains.
 */
@Composable
private fun LicencesPage(onBack: () -> Unit, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val parts = remember { runCatching { context.assets.open("third-party-notices.txt").bufferedReader().use { it.readText() } }.getOrDefault("The list could not be read.").split("\n\n") }
    BackHandler(onBack = onBack)
    Column(modifier.fillMaxSize().background(Ground)) {
        Row(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            SquareButton(Icons.ChevronLeft, "Back to Settings", onBack, Modifier.testTag("settings_back"), container = Color.Transparent)
            Text("Open-source licences", color = Ink, fontSize = 22.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag("settings_page"))
        }
        LazyColumn(Modifier.fillMaxSize().testTag("licences"), contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 12.dp, bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            items(parts) { part -> Text(part, color = Muted, fontSize = 12.sp, lineHeight = 17.sp, fontFamily = FontFamily.Monospace) }
        }
    }
}

/** Settings: which Hub, whether it proved its key just now, synchronization, notifications, the other apps, and the way out. */
@Composable
fun SettingsTab(state: PairState.Paired, home: HomeState, onCheck: () -> Unit, onForget: () -> Unit, onSyncNow: () -> Unit, modifier: Modifier = Modifier) {
    var confirm by rememberSaveable { mutableStateOf(false) }
    // The page under Settings that is open ("" is Settings itself).
    var page by rememberSaveable { mutableStateOf("") }
    val context = LocalContext.current
    val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull().orEmpty() }
    val checking = state.status == Status.Unchecked || state.status == Status.Checking
    when (page) {
        "sync" -> return SyncPage(home, onSyncNow, { page = "" }, modifier)
        "apps" -> return AppsPage(version, state.hubUrl, { page = "" }, modifier)
        "licences" -> return LicencesPage({ page = "" }, modifier)
    }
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
            Hairline()
            SettingRow(Icons.Sync, "Synchronization", Modifier.clickable(role = Role.Button) { page = "sync" }.testTag("sync_row")) {
                Text(syncWord(home), color = if (home.live) OkText else Muted, fontSize = 14.sp, maxLines = 1)
                Icon(Icons.ChevronRight, null, Modifier.size(16.dp), tint = Faint)
            }
        }
        Notifications()
        Group {
            SettingRow(Icons.Download, "Get the apps", Modifier.clickable(role = Role.Button) { page = "apps" }.testTag("apps_row"), sub = "OpTermix for Windows, Linux and Android") { Icon(Icons.ChevronRight, null, Modifier.size(16.dp), tint = Faint) }
        }
        Group {
            SettingRow(Icons.Info, "About", Modifier.clickable(role = Role.Button) { page = "licences" }.testTag("about_row"), sub = "Open-source licences") {
                Value(listOf("OpTermix", version).filter { it.isNotBlank() }.joinToString(" "))
                Icon(Icons.ChevronRight, null, Modifier.size(16.dp), tint = Faint)
            }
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
