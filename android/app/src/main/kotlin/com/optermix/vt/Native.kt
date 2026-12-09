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

    /** The screen as UTF-8; `styled` adds SGR sequences and separates rows by CR LF; null on error. */
    @JvmStatic external fun text(handle: Long, styled: Boolean): ByteArray?

    /** Column | row << 16 | visible << 32; -1 on error. */
    @JvmStatic external fun cursor(handle: Long): Long

    /** One terminal mode (DEC private unless `ansi`): 1 set, 0 reset, -1 unknown. */
    @JvmStatic external fun mode(handle: Long, value: Int, ansi: Boolean): Int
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

    /** The screen now as plain text, trailing spaces trimmed. */
    fun text(): String = if (handle == 0L) "" else Native.text(handle, false)?.toString(Charsets.UTF_8).orEmpty()

    /** The screen now with its colours and styles as SGR sequences (see `Sgr.parse`). */
    fun styled(): String = if (handle == 0L) "" else Native.text(handle, true)?.toString(Charsets.UTF_8).orEmpty()

    /** The program asked for application cursor keys (DECCKM): arrows are then sent as `ESC O A`. */
    fun appCursor(): Boolean = handle != 0L && Native.mode(handle, 1, false) == 1

    /** The cursor's column and row (from 0), or null when it is hidden or unknown. */
    fun cursor(): Pair<Int, Int>? {
        if (handle == 0L) return null
        val c = Native.cursor(handle)
        return if (c < 0 || (c shr 32) == 0L) null else (c and 0xffff).toInt() to ((c shr 16) and 0xffff).toInt()
    }

    override fun close() {
        val h = handle
        handle = 0
        if (h != 0L) Native.destroy(h)
    }
}
