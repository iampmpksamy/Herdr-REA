package com.optermix.vt

/** libghostty-vt through JNI (android/native/vt_jni.c): the desktop's terminal parser. */
internal object Native {
    init {
        System.loadLibrary("opt-vt")
    }

    /** A terminal of `cols` x `rows`; 0 when it could not be made. */
    @JvmStatic external fun create(cols: Int, rows: Int): Long

    @JvmStatic external fun destroy(handle: Long)

    @JvmStatic external fun write(handle: Long, input: ByteArray)

    @JvmStatic external fun resize(handle: Long, cols: Int, rows: Int): Boolean

    /** The screen as UTF-8, rows separated by line feeds; null on error. */
    @JvmStatic external fun text(handle: Long): ByteArray?
}

/**
 * One terminal screen: fed with the bytes of a terminal stream, read back as text. Not thread
 * safe on purpose: its owner calls it from one thread (the stream's), and closes it once.
 */
class Vt(cols: Int, rows: Int) : AutoCloseable {
    private var handle = Native.create(cols, rows).also { check(it != 0L) { "the terminal engine could not start" } }

    fun write(bytes: ByteArray) {
        if (handle != 0L && bytes.isNotEmpty()) Native.write(handle, bytes)
    }

    fun resize(cols: Int, rows: Int) {
        if (handle != 0L) Native.resize(handle, cols, rows)
    }

    /** The screen now, trailing spaces trimmed. */
    fun text(): String = if (handle == 0L) "" else Native.text(handle)?.toString(Charsets.UTF_8).orEmpty()

    override fun close() {
        val h = handle
        handle = 0
        if (h != 0L) Native.destroy(h)
    }
}
