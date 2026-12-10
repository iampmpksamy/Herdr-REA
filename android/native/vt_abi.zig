//! OpTermix Android: the one call into libghostty-vt that hands over a structure by value, made
//! from Zig.
//!
//! `ghostty_formatter_terminal_new` takes its options (GhosttyFormatterTerminalOptions, 40 bytes on
//! a 32-bit system) by value. On 32-bit ARM, Zig 0.16 and C compilers disagree on where such a
//! structure travels: clang follows the ARM procedure call standard and puts its first word in
//! register r3 and the rest on the stack; the library, built by Zig, reads all of it from the
//! stack. Called from C, the library saw every field four bytes off: plain text came back as
//! HTML, and the app crashed on a Galaxy J8 when the stray "selection" pointer was not zero.
//!
//! This file is compiled by the same Zig as the library, so both sides of the call agree, whatever
//! that compiler does; C (vt_jni.c) passes the options by address, which every compiler does the
//! same way. On 64-bit ARM the two already agreed; it goes through here all the same, so there is
//! one path to test.

const Screen = extern struct {
    size: usize,
    cursor: bool,
    style: bool,
    hyperlink: bool,
    protection: bool,
    kitty_keyboard: bool,
    charsets: bool,
};

const Extra = extern struct {
    size: usize,
    palette: bool,
    modes: bool,
    scrolling_region: bool,
    tabstops: bool,
    pwd: bool,
    keyboard: bool,
    screen: Screen,
};

/// GhosttyFormatterTerminalOptions of ghostty/vt/formatter.h, field for field.
const Options = extern struct {
    size: usize,
    emit: c_int,
    unwrap: bool,
    trim: bool,
    extra: Extra,
    selection: ?*const anyopaque,
};

extern fn ghostty_formatter_terminal_new(allocator: ?*const anyopaque, formatter: *?*anyopaque, terminal: ?*anyopaque, options: Options) callconv(.c) c_int;

/// GHOSTTY_INVALID_VALUE.
const invalid_value: c_int = -2;

/// A formatter for `terminal` with the library's own allocator. The options carry their size
/// (as the header asks): if this file's copy of the structure ever differs from the header's,
/// nothing is formatted and the caller gets an error instead of a wrong screen.
export fn optermix_formatter_new(formatter: *?*anyopaque, terminal: ?*anyopaque, options: *const Options) callconv(.c) c_int {
    if (options.size != @sizeOf(Options) or options.extra.size != @sizeOf(Extra) or options.extra.screen.size != @sizeOf(Screen)) return invalid_value;
    return ghostty_formatter_terminal_new(null, formatter, terminal, options.*);
}
