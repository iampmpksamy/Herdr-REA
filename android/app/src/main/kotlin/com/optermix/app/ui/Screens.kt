package com.optermix.app.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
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
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.optermix.app.PairState
import com.optermix.app.R
import com.optermix.app.core.Fingerprint
import com.optermix.app.core.PairLink

/** One centred column, at most 480 dp wide (a phone fills it, a tablet centres it), scrolling above the keyboard. */
@Composable
private fun Page(content: @Composable ColumnScope.() -> Unit) {
    Box(Modifier.fillMaxSize().background(Ground).safeDrawingPadding().imePadding(), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 480.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 28.dp), verticalArrangement = Arrangement.spacedBy(14.dp), content = content)
    }
}

/** The OpTermix mark on its tile. */
@Composable
fun LogoTile(size: Dp = 52.dp) {
    Image(painterResource(R.drawable.ic_launcher), null, Modifier.size(size).clip(RoundedCornerShape(size * 0.27f)).border(1.dp, LineStrong, RoundedCornerShape(size * 0.27f)))
}

@Composable
private fun Title(text: String, modifier: Modifier = Modifier) = Text(text, color = Ink, fontSize = 26.sp, lineHeight = 32.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.2).sp, modifier = modifier)

@Composable
private fun Lead(text: String, color: Color = Muted) = Text(text, color = color, fontSize = 14.sp, lineHeight = 20.sp)

@Composable
private fun Footnote(text: String) = Text(text, color = Faint, fontSize = 13.sp, lineHeight = 19.sp, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(top = 10.dp))

/**
 * Not paired: the Hub's address, the owner's code and this device's name, typed or read from the
 * QR code on the Hub's Pair a device page (`onScan` takes a scanned text and says whether it was
 * a pairing code; `scanned` is what it said, until this form took it: `onTaken`).
 */
@Composable
fun SetupScreen(
    state: PairState.Setup, defaultName: String, onPair: (address: String, code: String, name: String, hubFpr: String?) -> Unit,
    scanned: PairLink? = null, onScan: (String) -> Boolean = { false }, onTaken: () -> Unit = {},
) {
    var address by rememberSaveable { mutableStateOf("") }
    var code by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf(defaultName) }
    // The fingerprint a QR code named, and the address it named it for (an address typed over it has none).
    var pinned by rememberSaveable { mutableStateOf<String?>(null) }
    var pinnedFor by rememberSaveable { mutableStateOf("") }
    LaunchedEffect(scanned) {
        if (scanned != null) {
            address = scanned.address.removePrefix("https://")
            code = scanned.code
            pinned = scanned.hubFpr
            pinnedFor = address
            onTaken()
        }
    }
    val fpr = pinned?.takeIf { address == pinnedFor }
    Page {
        LogoTile()
        Column(Modifier.padding(bottom = 6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Title("Connect to your Hub")
            Lead("Pair this device with your Hub to reach your machines, spaces and agents.")
        }
        if (!state.busy) ScanCard(onScan)
        Text("or enter the code", color = Faint, fontSize = 13.sp)
        LabeledField("Hub address", address, { address = it }, "hub_address", placeholder = "hub.example.com", enabled = !state.busy,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next, autoCorrectEnabled = false))
        LabeledField("Pairing code", code, { code = it.take(16) }, "pairing_code", placeholder = "XXXXX-XXXXX", enabled = !state.busy, mono = true,
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, keyboardType = KeyboardType.Ascii, imeAction = ImeAction.Next, autoCorrectEnabled = false))
        LabeledField("This device's name", name, { name = it.take(64) }, "device_name", enabled = !state.busy, keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done))
        if (fpr != null) {
            // Read from a QR code: say so, and what the code adds to a typed one.
            Row(Modifier.fillMaxWidth().background(OkGround, RoundedCornerShape(12.dp)).border(1.dp, OkLine, RoundedCornerShape(12.dp)).padding(12.dp).testTag("scanned_note"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Icon(Icons.Shield, null, Modifier.size(18.dp), tint = Ok)
                Text("Read from the QR code. This device pairs only with the Hub whose key is $fpr.", color = OkText, fontSize = 13.sp, lineHeight = 19.sp)
            }
        }
        if (state.error != null) Lead(state.error, Bad)
        PrimaryButton("Pair this device", { onPair(address, code, name, fpr) }, Modifier.fillMaxWidth().padding(top = 6.dp).testTag("pair_button"), enabled = !state.busy && address.isNotBlank() && code.isNotBlank(), busy = state.busy)
        Row(Modifier.fillMaxWidth().background(Card, RoundedCornerShape(14.dp)).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(14.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            IconTile(Icons.Devices, Accent)
            Lead("In the Hub's web app, open Pair a device and open a pairing window. Scan its QR code, or type its code here.")
        }
        Footnote("This device makes a key that stays inside its secure hardware. No password is stored here. A paired device can see your machines and terminals and, after taking control, type into them.")
    }
}

/** The fingerprint as the web app shows it: 16 characters, in four groups of four. */
@Composable
fun FingerprintGrid(fingerprint: String) {
    val groups = Fingerprint.cells(fingerprint).chunked(4).map { it.joinToString("") }
    Row(Modifier.fillMaxWidth().testTag("fingerprint").semantics(mergeDescendants = true) { contentDescription = "Fingerprint $fingerprint" }, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (groups.isEmpty()) Text(fingerprint, color = Ink, fontFamily = FontFamily.Monospace)
        groups.forEach { g ->
            Box(Modifier.weight(1f).height(48.dp).background(Ground, RoundedCornerShape(10.dp)).border(1.dp, LineStrong, RoundedCornerShape(10.dp)), contentAlignment = Alignment.Center) {
                Text(g, color = Ink, fontFamily = FontFamily.Monospace, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 1.sp, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** The request is with the owner: compare, then approve on the Hub. */
@Composable
fun WaitingScreen(state: PairState.Waiting, onCancel: () -> Unit) {
    Page {
        LogoTile()
        Column(Modifier.padding(bottom = 6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Title("Approve on ${state.hubName}", Modifier.testTag("waiting_title"))
            Lead("The web app's Pair a device page shows a request from this device.")
        }
        Column(Modifier.fillMaxWidth().background(Card, RoundedCornerShape(14.dp)).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(14.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Shield, null, Modifier.size(18.dp), tint = Accent)
                Text("Matches the Hub?", color = Ink, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            }
            FingerprintGrid(state.fingerprint)
            Lead("Its fingerprint must be these same 16 characters. If anything differs, deny it there.")
        }
        Row(Modifier.fillMaxWidth().background(WarnGround, RoundedCornerShape(14.dp)).border(1.dp, WarnLine, RoundedCornerShape(14.dp)).padding(14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            CircularProgressIndicator(Modifier.size(18.dp), color = Warn, strokeWidth = 2.dp)
            Lead("Waiting for your approval in the web app…", WarnText)
        }
        QuietButton("Cancel", onCancel, Modifier.fillMaxWidth().testTag("cancel_button"), height = 52.dp)
        Footnote("The code only opens a request. Nothing is paired until you approve it on the Hub.")
    }
}
