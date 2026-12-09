package com.optermix.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// The colours of the UI/UX v1 design (design/uiux-v1): graphite grounds, one teal accent, and a
// colour for each state (green: fine, amber: needs you, blue: working, red: wrong or final).
val Ground = Color(0xFF0F1012)
val Raised = Color(0xFF141518)
val Card = Color(0xFF17181B)
val Chip = Color(0xFF1E2024)
val KeyFace = Color(0xFF24262B)
val Line = Color(0xFF24262B)
val LineStrong = Color(0xFF34363C)
val Ink = Color(0xFFE7E7EA)
val InkDim = Color(0xFFC4C6CC)
val Muted = Color(0xFF9A9CA3)
val Faint = Color(0xFF858890)
val Accent = Color(0xFF2DD4BF)
val OnAccent = Color(0xFF04201C)
val Ok = Color(0xFF9FD17A)
val OkText = Color(0xFFB9DC9F)
val OkGround = Color(0xFF16301F)
val OkLine = Color(0xFF2F5A37)
val Warn = Color(0xFFF5A55B)
val OnWarn = Color(0xFF1D1206)
val WarnText = Color(0xFFF8C08A)
val WarnDim = Color(0xFFD8C4B0)
val WarnGround = Color(0xFF2A1F14)
val WarnLine = Color(0xFF5A3D1C)
val WarnDeep = Color(0xFF1D1610)
val Info = Color(0xFF7CB2FF)
val InfoText = Color(0xFFA9C9FF)
val InfoGround = Color(0xFF15243A)
val InfoLine = Color(0xFF2B4A73)
val Bad = Color(0xFFFF9A9A)
val TermGround = Color(0xFF121316)
val TermInk = Color(0xFFD4D6DB)
val KeysBar = Color(0xFF1B1C20)
val KeysLine = Color(0xFF2A2C31)

private val Scheme = darkColorScheme(
    primary = Accent, onPrimary = OnAccent, secondary = Accent, onSecondary = OnAccent,
    background = Ground, onBackground = Ink, surface = Card, onSurface = Ink, surfaceVariant = Chip, onSurfaceVariant = Muted,
    surfaceContainer = Card, surfaceContainerHigh = Chip, surfaceContainerHighest = KeyFace, surfaceContainerLow = Card,
    error = Bad, outline = LineStrong, outlineVariant = Line,
)

@Composable
fun OpTermixTheme(content: @Composable () -> Unit) = MaterialTheme(colorScheme = Scheme, content = content)

@Composable
fun Dot(color: Color, size: Dp = 10.dp) = Box(Modifier.size(size).background(color, CircleShape))

enum class Tone { Ok, Warn, Info, Quiet }

private data class ToneColors(val ground: Color, val line: Color, val ink: Color, val dot: Color)

private fun colors(tone: Tone) = when (tone) {
    Tone.Ok -> ToneColors(OkGround, OkLine, OkText, Ok)
    Tone.Warn -> ToneColors(WarnGround, WarnLine, WarnText, Warn)
    Tone.Info -> ToneColors(InfoGround, InfoLine, InfoText, Info)
    Tone.Quiet -> ToneColors(Chip, LineStrong, Muted, Faint)
}

/** A state in a rounded pill with its dot ("Up to date", "Connected"). */
@Composable
fun Pill(text: String, tone: Tone, modifier: Modifier = Modifier) {
    val c = colors(tone)
    Row(modifier.height(28.dp).background(c.ground, CircleShape).border(1.dp, c.line, CircleShape).padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Dot(c.dot, 7.dp)
        Text(text, color = c.ink, fontSize = 12.sp, fontWeight = FontWeight.Medium, maxLines = 1, softWrap = false)
    }
}

/** The small capital line over a group ("MACHINES"), with something at its right end. */
@Composable
fun SectionLabel(text: String, modifier: Modifier = Modifier, color: Color = Faint, trailing: @Composable (() -> Unit)? = null) {
    Row(modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, top = 10.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(text.uppercase(), color = color, fontSize = 13.sp, fontWeight = if (color == Faint) FontWeight.Normal else FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        trailing?.invoke()
    }
}

/** Rows that belong together, on one rounded card. */
@Composable
fun Group(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) = Column(modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Card), content = content)

@Composable
fun Hairline() = Box(Modifier.fillMaxWidth().height(1.dp).background(Line))

private val Tiles = listOf(Color(0xFF4F7EE8), Color(0xFF8B5CF6), Color(0xFFE07A3F), Color(0xFF13A89E), Color(0xFFC0508A))

/** A space's tile: its first letter on a colour that stays the same for the same name. */
@Composable
fun LetterTile(name: String, size: Dp = 32.dp) {
    val letter = name.firstOrNull { it.isLetterOrDigit() }?.uppercaseChar()?.toString() ?: "#"
    val color = Tiles[name.lowercase().fold(7) { h, c -> (h * 31 + c.code) and 0x7fffffff } % Tiles.size]
    Box(Modifier.size(size).background(color, RoundedCornerShape(9.dp)), contentAlignment = Alignment.Center) {
        Text(letter, color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.Bold)
    }
}

/** An icon on a quiet square (the rows of Settings, the machines). */
@Composable
fun IconTile(icon: ImageVector, tint: Color = InkDim, size: Dp = 32.dp) {
    Box(Modifier.size(size).background(Chip, RoundedCornerShape(9.dp)), contentAlignment = Alignment.Center) {
        Icon(icon, null, Modifier.size(size / 2), tint = tint)
    }
}

/** The one filled button of a screen. */
@Composable
fun PrimaryButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, busy: Boolean = false, height: Dp = 52.dp, container: Color = Accent, content: Color = OnAccent) {
    Button(
        onClick, modifier.height(height), enabled = enabled, shape = RoundedCornerShape(12.dp), contentPadding = PaddingValues(horizontal = 18.dp),
        colors = ButtonDefaults.buttonColors(containerColor = container, contentColor = content, disabledContainerColor = container.copy(alpha = 0.35f), disabledContentColor = content.copy(alpha = 0.75f)),
    ) {
        if (busy) CircularProgressIndicator(Modifier.size(20.dp), color = content, strokeWidth = 2.dp)
        else Text(text, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1, softWrap = false)
    }
}

/** A second, quieter button. */
@Composable
fun QuietButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, height: Dp = 44.dp, ink: Color = Ink, line: Color = LineStrong, container: Color = Chip) {
    OutlinedButton(
        onClick, modifier.height(height), enabled = enabled, shape = RoundedCornerShape(12.dp), border = BorderStroke(1.dp, line), contentPadding = PaddingValues(horizontal = 16.dp),
        colors = ButtonDefaults.outlinedButtonColors(containerColor = container, contentColor = ink, disabledContentColor = ink.copy(alpha = 0.5f)),
    ) { Text(text, fontWeight = FontWeight.Medium, fontSize = 14.sp, maxLines = 1, softWrap = false) }
}

/** A square button that is only an icon; `label` is what a screen reader says. */
@Composable
fun SquareButton(icon: ImageVector, label: String, onClick: () -> Unit, modifier: Modifier = Modifier, container: Color = Chip, tint: Color = Ink) {
    Box(
        modifier.size(48.dp).clip(RoundedCornerShape(12.dp)).background(container).clickable(role = Role.Button, onClickLabel = label, onClick = onClick).semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { Icon(icon, null, Modifier.size(22.dp), tint = tint) }
}

/** A field with its name above it. */
@Composable
fun LabeledField(
    label: String, value: String, onValueChange: (String) -> Unit, tag: String, modifier: Modifier = Modifier, placeholder: String = "", enabled: Boolean = true, mono: Boolean = false,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(label, color = Muted, fontSize = 13.sp)
        OutlinedTextField(
            value, onValueChange, Modifier.fillMaxWidth().testTag(tag).semantics { contentDescription = label }, enabled = enabled, singleLine = true, shape = RoundedCornerShape(12.dp),
            placeholder = { if (placeholder.isNotEmpty()) Text(placeholder, color = Faint, fontSize = 15.sp) },
            textStyle = TextStyle(color = Ink, fontSize = if (mono) 17.sp else 15.sp, fontFamily = if (mono) FontFamily.Monospace else FontFamily.Default, letterSpacing = if (mono) 1.5.sp else 0.sp),
            colors = OutlinedTextFieldDefaults.colors(
                focusedContainerColor = Card, unfocusedContainerColor = Card, disabledContainerColor = Card, focusedBorderColor = Accent, unfocusedBorderColor = LineStrong, disabledBorderColor = Line,
                cursorColor = Accent, focusedTextColor = Ink, unfocusedTextColor = Ink, disabledTextColor = Muted,
            ),
            keyboardOptions = keyboardOptions,
        )
    }
}
