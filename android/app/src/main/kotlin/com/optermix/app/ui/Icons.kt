package com.optermix.app.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * The app's icons: the line drawings of the UI/UX v1 design (design/uiux-v1), 24 by 24, two
 * units thick with round ends. They are drawn in one colour and tinted where they are used.
 */
object Icons {
    private fun icon(vararg paths: String, width: Float = 2f): ImageVector {
        val b = ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
        for (d in paths) b.addPath(addPathNodes(d), stroke = SolidColor(Color.Black), strokeLineWidth = width, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round)
        return b.build()
    }

    /** A rectangle with rounded corners, as path data. */
    private fun rect(x: Float, y: Float, w: Float, h: Float, r: Float): String =
        "M${x + r} ${y}h${w - 2 * r}a$r $r 0 0 1 $r ${r}v${h - 2 * r}a$r $r 0 0 1 ${-r} ${r}h${-(w - 2 * r)}a$r $r 0 0 1 ${-r} ${-r}v${-(h - 2 * r)}a$r $r 0 0 1 $r ${-r}z"

    private fun circle(cx: Float, cy: Float, r: Float): String = "M${cx - r} ${cy}a$r $r 0 1 0 ${2 * r} 0a$r $r 0 1 0 ${-2 * r} 0z"

    // The four tabs.
    val Spaces = icon(rect(3f, 3f, 7f, 7f, 1.5f), rect(14f, 3f, 7f, 7f, 1.5f), rect(3f, 14f, 7f, 7f, 1.5f), rect(14f, 14f, 7f, 7f, 1.5f))
    val Agents = icon(rect(5f, 8f, 14f, 11f, 3f), "M12 4v4M9 13h.01M15 13h.01")
    val Machines = icon(rect(3f, 4f, 18f, 7f, 1.5f), rect(3f, 13f, 18f, 7f, 1.5f))
    val Settings = icon(circle(12f, 12f, 3f), "M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1")

    // Moving about.
    val ChevronRight = icon("M9 6l6 6-6 6")
    val ChevronLeft = icon("M15 6l-6 6 6 6")
    val Close = icon("M6 6l12 12M18 6L6 18")

    // The rows of Settings.
    val Link = icon("M10 14a4 4 0 0 0 5.66 0l3-3a4 4 0 0 0-5.66-5.66l-1 1", "M14 10a4 4 0 0 0-5.66 0l-3 3a4 4 0 0 0 5.66 5.66l1-1")
    val Devices = icon(rect(2f, 4f, 14f, 10f, 1.5f), "M6 18h6", rect(17f, 8f, 5f, 11f, 1.5f))
    val Shield = icon("M12 3l7 3v6c0 4.5-3 7.5-7 9-4-1.5-7-4.5-7-9V6z")
    val Info = icon(circle(12f, 12f, 9f), "M12 11v5M12 8h.01")
    val Bell = icon("M6 16v-5a6 6 0 0 1 12 0v5l2 2H4z", "M10 21h4")
    val Battery = icon(rect(2f, 8f, 17f, 8f, 2f), "M22 11v2")
    val Lock = icon(rect(5f, 11f, 14f, 10f, 2f), "M8 11V8a4 4 0 0 1 8 0v3")

    // What a machine is.
    val Monitor = icon(rect(3f, 4f, 18f, 12f, 2f), "M8 20h8")
    val Laptop = icon(rect(5f, 5f, 14f, 10f, 1.5f), "M3 19h18")
    val Server = icon(rect(4f, 4f, 16f, 16f, 2f), "M4 12h16", "M8 8h.01M8 16h.01")
    val Tablet = icon(rect(5f, 3f, 14f, 18f, 2f), "M11 18h2")
    val Phone = icon(rect(7f, 3f, 10f, 18f, 2f), "M11 18h2")

    // The terminal.
    val Eye = icon("M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z", circle(12f, 12f, 3f))
    val Prompt = icon("M5 7l5 5-5 5", "M13 18h6", width = 2.4f)

    // Pairing, syncing, the other apps.
    val Camera = icon("M4 8h3l2-3h6l2 3h3v11H4z", circle(12f, 13f, 3.5f), width = 1.8f)
    val Sync = icon("M20 11A8 8 0 0 0 6.3 5.3L4 7.5", "M4 3.5v4h4", "M4 13a8 8 0 0 0 13.7 5.7l2.3-2.2", "M20 20.5v-4h-4")
    val Download = icon("M12 4v11", "M7 11l5 5 5-5", "M5 20h14")
    val Check = icon("M5 12.5l4.5 4.5L19 7.5")
}
