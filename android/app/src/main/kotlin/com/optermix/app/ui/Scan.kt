package com.optermix.app.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.optermix.app.core.QrDecode
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * The camera's picture, looked at for a QR code about ten times a second. Every code read goes to
 * `onText` (on the main thread); it says whether that was the code wanted. A code that was not is
 * not offered again while it stays in view. The camera is on only while this is on screen.
 */
@Composable
private fun QrCamera(onText: (String) -> Boolean, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val offer by rememberUpdatedState(onText)
    val view = remember { PreviewView(context).apply { scaleType = PreviewView.ScaleType.FILL_CENTER } }
    DisposableEffect(owner) {
        val executor = Executors.newSingleThreadExecutor()
        val main = ContextCompat.getMainExecutor(context)
        val future = ProcessCameraProvider.getInstance(context)
        var provider: ProcessCameraProvider? = null
        val busy = AtomicBoolean(false)
        var refused: String? = null
        var last = 0L
        future.addListener({
            val p = runCatching { future.get() }.getOrNull() ?: return@addListener
            provider = p
            val preview = Preview.Builder().build().also { it.surfaceProvider = view.surfaceProvider }
            val analysis = ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
            analysis.setAnalyzer(executor) { image ->
                try {
                    val now = System.currentTimeMillis()
                    if (busy.get() || now - last < 100) return@setAnalyzer
                    last = now
                    // The first plane is the grey picture (Y of YUV): all a QR reader needs.
                    val plane = image.planes[0]
                    val luma = ByteArray(plane.buffer.remaining()).also { plane.buffer.get(it) }
                    val text = QrDecode.decode(luma, plane.rowStride, image.width, image.height) ?: return@setAnalyzer
                    if (text == refused) return@setAnalyzer
                    busy.set(true)
                    main.execute {
                        if (!offer(text)) refused = text
                        busy.set(false)
                    }
                } finally {
                    image.close()
                }
            }
            runCatching {
                p.unbindAll()
                p.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
            }
        }, main)
        onDispose {
            provider?.unbindAll()
            executor.shutdown()
        }
    }
    AndroidView({ view }, modifier)
}

/**
 * "Scan the QR code on the Hub": a framed card; a tap asks for the camera and shows its picture in
 * the frame until a pairing code is read (`onText` says whether a text was one). Without a camera
 * the card is not shown: the code is typed instead.
 */
@Composable
fun ScanCard(onText: (String) -> Boolean, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    if (!remember { context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }) return
    var scanning by rememberSaveable { mutableStateOf(false) }
    var note by rememberSaveable { mutableStateOf<String?>(null) }
    var denied by rememberSaveable { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        denied = !granted
        scanning = granted
        note = if (granted) null else "Android does not let OpTermix use the camera. Allow it in the system settings, or type the code below."
    }
    fun start() {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            note = null
            scanning = true
        } else {
            ask.launch(Manifest.permission.CAMERA)
        }
    }
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(
            Modifier.fillMaxWidth().height(if (scanning) 260.dp else 148.dp).clip(RoundedCornerShape(16.dp)).background(Card)
                .then(if (scanning) Modifier else Modifier.clickable(role = Role.Button, onClickLabel = "Scan the QR code on the Hub") { start() })
                .drawWithContent {
                    drawContent()
                    // A dashed edge, and the four corners of a viewfinder in the accent colour.
                    val inset = 1.dp.toPx()
                    drawRoundRect(LineStrong, Offset(inset, inset), size.copy(size.width - 2 * inset, size.height - 2 * inset), CornerRadius(16.dp.toPx()), style = Stroke(1.5.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 5.dp.toPx()))))
                    val arm = 22.dp.toPx()
                    val pad = 22.dp.toPx()
                    val w = 3.dp.toPx()
                    for ((cx, sx) in listOf(pad to 1f, size.width - pad to -1f)) for ((cy, sy) in listOf(pad to 1f, size.height - pad to -1f)) {
                        drawLine(Accent, Offset(cx, cy), Offset(cx + sx * arm, cy), w, StrokeCap.Round)
                        drawLine(Accent, Offset(cx, cy), Offset(cx, cy + sy * arm), w, StrokeCap.Round)
                    }
                }
                .testTag(if (scanning) "scan_camera" else "scan_button"),
            contentAlignment = Alignment.Center,
        ) {
            if (scanning) {
                QrCamera({ text ->
                    val taken = onText(text)
                    if (taken) scanning = false else note = "That is not a pairing code of an OpTermix Hub. Point at the code on the Hub's Pair a device page."
                    taken
                }, Modifier.fillMaxSize())
                Box(Modifier.align(Alignment.TopEnd).padding(10.dp).clip(RoundedCornerShape(10.dp)).background(Ground.copy(alpha = 0.8f)).clickable(role = Role.Button) { scanning = false }.padding(horizontal = 14.dp, vertical = 10.dp).testTag("scan_cancel")) {
                    Text("Cancel", color = Ink, fontSize = 14.sp, fontWeight = FontWeight.Medium)
                }
            } else {
                Column(Modifier.padding(horizontal = 56.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Icon(Icons.Camera, null, Modifier.size(30.dp), tint = Muted)
                    Text("Scan the QR code on the Hub", color = Ink, fontSize = 15.sp, fontWeight = FontWeight.Medium, textAlign = TextAlign.Center)
                    Text("Pair a device shows it beside the code.", color = Muted, fontSize = 13.sp, textAlign = TextAlign.Center)
                }
            }
        }
        note?.let { Text(it, color = WarnText, fontSize = 13.sp, lineHeight = 19.sp, modifier = Modifier.testTag("scan_note")) }
        if (denied) {
            QuietButton("Camera settings", {
                runCatching { context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            })
        }
    }
}
