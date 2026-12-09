package com.optermix.app.core

import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader

/** Reads a QR code out of a camera picture, on the device (ZXing; nothing leaves it). */
object QrDecode {
    private val reader = QRCodeReader()
    private val hints = mapOf(DecodeHintType.TRY_HARDER to true, DecodeHintType.CHARACTER_SET to "UTF-8")

    /**
     * The text of a QR code in a grey picture (one byte a pixel, `stride` bytes a row, `width`
     * by `height` pixels of it used), or null when none can be read. Dark on light is tried
     * first, then light on dark.
     */
    @Synchronized
    fun decode(luma: ByteArray, stride: Int, width: Int, height: Int): String? {
        if (width <= 0 || height <= 0 || stride < width || luma.size < stride * (height - 1) + width) return null
        val source = PlanarYUVLuminanceSource(luma, stride, height, 0, 0, width, height, false)
        for (s in listOf(source, source.invert())) {
            try {
                return reader.decode(BinaryBitmap(HybridBinarizer(s)), hints).text
            } catch (_: ReaderException) {
                // No code in this picture (or one too blurred): the next picture comes soon.
            } finally {
                reader.reset()
            }
        }
        return null
    }
}
