package com.optermix.app.core

import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The pairing QR code: what it says (the contract's fixtures, shared with the web app) and reading it from a picture. */
class PairLinkTest {
    private val fx = JSONObject(File("../../protocol/rea-protocol/fixtures/pairing-link/links.json").readText())

    private fun each(list: String, check: (JSONObject) -> Unit) {
        val a = fx.getJSONArray(list)
        assertTrue("$list has cases", a.length() > 0)
        for (i in 0 until a.length()) check(a.getJSONObject(i))
    }

    @Test
    fun aLinkGivesTheAddressTheCodeAndTheHubKeysFingerprint() {
        for (list in listOf("valid", "valid_for_the_app_only")) each(list) { v ->
            val link = PairLink.parse(v.getString("text"), allowCleartext = false)
            assertEquals(v.getString("text"), PairLink(v.getString("address"), v.getString("code"), v.getString("hub_fpr")), link)
        }
    }

    @Test
    fun anythingElseIsRefusedWhole() {
        each("invalid") { v -> assertNull(v.getString("why"), PairLink.parse(v.getString("text"), allowCleartext = false)) }
        assertNull("too long", PairLink.parse("optermix://pair?v=1&h=https%3A%2F%2Fhub.example.com&c=K7QP2-M9XRD&k=3F2A-91C0-7B4E-D815&x=" + "a".repeat(500), false))
        assertNull("a plus is not a space here", PairLink.parse("optermix://pair?v=1&h=https%3A%2F%2Fhub.example.com&c=K7QP2+M9XRD&k=3F2A-91C0-7B4E-D815", false))
        assertNull(PairLink.parse("", false))
    }

    @Test
    fun aTestHubOverHttpIsReadOnlyWhereTypingItWouldBeAllowed() {
        val text = "optermix://pair?v=1&h=http%3A%2F%2F127.0.0.1%3A18960&c=K7QP2-M9XRD&k=3F2A-91C0-7B4E-D815"
        assertNull(PairLink.parse(text, allowCleartext = false))
        assertEquals("http://127.0.0.1:18960", PairLink.parse(text, allowCleartext = true)!!.address)
    }

    /** A QR code of `text` as a grey picture: `scale` pixels a module, a quiet zone around it; `dark` and `light` are the two greys. */
    private fun picture(text: String, scale: Int, dark: Int, light: Int): Triple<ByteArray, Int, Int> {
        val m = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 0, 0, mapOf(EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M, EncodeHintType.MARGIN to 4))
        val w = m.width * scale
        val h = m.height * scale
        // A row is longer than the picture is wide, as a camera's rows are.
        val stride = w + 13
        val luma = ByteArray(stride * h) { 0x55 }
        for (y in 0 until h) for (x in 0 until w) luma[y * stride + x] = (if (m.get(x / scale, y / scale)) dark else light).toByte()
        return Triple(luma, stride, w)
    }

    @Test
    fun aCodeIsReadFromAPictureDarkOnLightAndLightOnDark() {
        each("valid") { v ->
            val text = v.getString("text")
            val (luma, stride, w) = picture(text, 5, 20, 235)
            assertEquals(text, QrDecode.decode(luma, stride, w, luma.size / stride))
            val (inverse, s2, w2) = picture(text, 5, 235, 20)
            assertEquals(text, QrDecode.decode(inverse, s2, w2, inverse.size / s2))
            // What was read is what the Hub's page meant.
            assertEquals(v.getString("address"), PairLink.parse(QrDecode.decode(luma, stride, w, luma.size / stride)!!, false)!!.address)
        }
    }

    @Test
    fun aPictureWithoutACodeGivesNothing() {
        assertNull(QrDecode.decode(ByteArray(200 * 200) { 128.toByte() }, 200, 200, 200))
        assertNull("a picture shorter than it says", QrDecode.decode(ByteArray(10), 200, 200, 200))
        assertNull(QrDecode.decode(ByteArray(0), 0, 0, 0))
    }
}
