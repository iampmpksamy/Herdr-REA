package com.optermix.vt

/** libghostty-vt through JNI (android/native/vt_jni.c). */
object Native {
    init {
        System.loadLibrary("opt-vt")
    }

    /** Feeds [input] into a [cols] x [rows] terminal and returns its screen as plain text, or null on error. */
    @JvmStatic
    external fun plainText(input: ByteArray, cols: Int, rows: Int): String?
}
