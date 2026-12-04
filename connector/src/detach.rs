//! Windows: the daemon holds nothing of its caller's (S17, the first full Windows harness run,
//! ci-connector run 46112286738: `pair` answered in 2.2 s, but its output stayed open).
//!
//! std's `Command` creates every Windows process with `bInheritHandles = TRUE`, so the child gets
//! every inheritable handle of its parent, not only the three it is given. A connector started
//! with pipes (the desktop's Ecosystem `exec`, the CI harness, a script reading its output) holds
//! their write ends as inheritable handles, so the daemon `pair` or `ensure-running` started kept
//! them open while it ran, and a caller reading the output to its end waited for its own timeout.
//! std has no handle list on stable Rust (`ProcThreadAttributeList` is behind the unstable
//! `windows_process_extensions_raw_attribute` in 1.95), so [`spawn`] calls CreateProcessW itself
//! with `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` naming one handle, `\\.\NUL`, the daemon's stdin,
//! stdout and stderr. Nothing else of this process reaches the daemon: not the caller's pipes or
//! console, not a handle a caller leaked to this process, not this process's own, whatever was
//! inheritable here.
//!
//! [`stdio_not_inherited`] (every command, first) also makes this process's stdin, stdout and
//! stderr, and the handles of the C runtime's descriptor table a caller passed, not inheritable,
//! as node does at startup (libuv's `uv_disable_stdio_inheritance`), so the programs a command
//! runs (`hc`, `git`) should not get the caller's pipes either. std still passes a handle it is
//! told to (`Stdio::inherit` duplicates it). This part is defensive and no test covers it:
//! `tests/windows.rs::the_daemon_holds_no_handle_of_its_caller` passes on the handle list of
//! [`spawn`] alone (the only program `ensure-running` starts there is the daemon), and a test
//! would need a command whose child leaves a long-lived program behind while the caller reads
//! its output.
//!
//! The command line and the environment block are built as std builds them: arguments quoted for
//! the MSVC runtime's (and CommandLineToArgvW's) splitting, the environment sorted by name. The
//! builders are plain functions, tested on every platform.

#[cfg(windows)]
use std::ffi::OsStr;
#[cfg(windows)]
use std::path::Path;

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// Appends `arg` as the MSVC runtime reads it back: unchanged when it is not empty and holds no
/// space, tab, newline, vertical tab or `"`; else in double quotes, each `"` escaped with a
/// backslash, and the backslashes before a `"` or before the closing quote doubled.
fn push_arg(out: &mut Vec<u16>, arg: &[u16]) {
    if !arg.is_empty() && !arg.iter().any(|&c| matches!(c, 0x20 | 0x09 | 0x0a | 0x0b | QUOTE)) {
        out.extend_from_slice(arg);
        return;
    }
    out.push(QUOTE);
    let mut backslashes = 0;
    for &c in arg {
        if c == BACKSLASH {
            backslashes += 1;
            continue;
        }
        let n = if c == QUOTE { backslashes * 2 + 1 } else { backslashes };
        out.extend(std::iter::repeat_n(BACKSLASH, n));
        out.push(c);
        backslashes = 0;
    }
    out.extend(std::iter::repeat_n(BACKSLASH, backslashes * 2));
    out.push(QUOTE);
}

/// The NUL-terminated command line: `program` in double quotes (the runtime reads the program
/// name up to the closing quote, backslashes and all), then each argument. None when the program
/// holds a `"` or anything holds a NUL.
fn command_line(program: &[u16], args: &[Vec<u16>]) -> Option<Vec<u16>> {
    if program.contains(&QUOTE) || program.contains(&0) || args.iter().any(|a| a.contains(&0)) {
        return None;
    }
    let mut out = vec![QUOTE];
    out.extend_from_slice(program);
    out.push(QUOTE);
    for a in args {
        out.push(u16::from(b' '));
        push_arg(&mut out, a);
    }
    out.push(0);
    Some(out)
}

/// The current folder as CreateProcessW takes it, which cannot be a verbatim path: `\\?\C:\x`
/// becomes `C:\x` and `\\?\UNC\srv\x` becomes `\\srv\x` when `exact` says Win32 reads that
/// spelling as it is (std's `Command::current_dir` strips the prefix so too); any other folder is
/// kept. Not NUL-terminated.
fn plain_dir(dir: &[u16], exact: impl Fn(&[u16]) -> bool) -> Vec<u16> {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let Some(rest) = dir.strip_prefix(wide(r"\\?\").as_slice()) else { return dir.to_vec() };
    let plain = match rest.strip_prefix(wide(r"UNC\").as_slice()) {
        Some(share) => [wide(r"\\").as_slice(), share].concat(),
        None => rest.to_vec(),
    };
    if exact(&plain) { plain } else { dir.to_vec() }
}

/// Whether Win32 makes `path` (absolute) into itself: GetFullPathNameW changes nothing.
#[cfg(windows)]
#[allow(unsafe_code)]
fn full_path_is(path: &[u16]) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetFullPathNameW;
    let mut z = path.to_vec();
    z.push(0);
    let mut buf = vec![0u16; path.len() + 1];
    let Ok(cap) = u32::try_from(buf.len()) else { return false };
    // SAFETY: `z` is NUL-terminated; `buf` holds `cap` units; no file part is asked for.
    let n = unsafe { GetFullPathNameW(z.as_ptr(), cap, buf.as_mut_ptr(), std::ptr::null_mut()) } as usize;
    n == path.len() && buf[..n] == *path
}

/// A variable name as Windows compares it (ASCII case ignored).
fn name_key(name: &[u16]) -> Vec<u16> {
    name.iter().map(|&c| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }).collect()
}

/// The environment block (CREATE_UNICODE_ENVIRONMENT) of `vars` without the names in `remove`:
/// `NAME=value` entries, each NUL-terminated, sorted by name ignoring case, then one more NUL.
/// None when a name or value holds a NUL.
fn env_block(mut vars: Vec<(Vec<u16>, Vec<u16>)>, remove: &[&str]) -> Option<Vec<u16>> {
    let removed: Vec<Vec<u16>> = remove.iter().map(|r| name_key(&r.encode_utf16().collect::<Vec<u16>>())).collect();
    vars.retain(|(k, _)| !removed.contains(&name_key(k)));
    vars.sort_by_cached_key(|(k, _)| name_key(k));
    let mut out = Vec::new();
    for (k, v) in &vars {
        if k.contains(&0) || v.contains(&0) {
            return None;
        }
        out.extend_from_slice(k);
        out.push(u16::from(b'='));
        out.extend_from_slice(v);
        out.push(0);
    }
    if out.is_empty() {
        out.push(0);
    }
    out.push(0);
    Some(out)
}

/// The handles of the C runtime's descriptor table a creator passes in STARTUPINFO `lpReserved2`:
/// a 32-bit count, one flag byte per descriptor, then one pointer-sized handle per descriptor
/// (unaligned, little-endian). Empty when the table is shorter than its count says (libuv checks
/// it so too).
fn crt_handles(table: &[u8]) -> Vec<usize> {
    const W: usize = size_of::<usize>();
    let Some(count) = table.first_chunk::<4>().map(|b| i32::from_le_bytes(*b)) else { return Vec::new() };
    let Ok(count) = usize::try_from(count) else { return Vec::new() };
    let Some(start) = count.checked_add(4) else { return Vec::new() };
    let Some(end) = count.checked_mul(W).and_then(|n| n.checked_add(start)) else { return Vec::new() };
    match table.get(start..end) {
        Some(handles) => handles.chunks_exact(W).map(|c| usize::from_le_bytes(c.try_into().expect("W bytes"))).collect(),
        None => Vec::new(),
    }
}

/// Makes this process's stdin, stdout and stderr, and the handles of the C runtime's descriptor
/// table its creator passed, not inheritable. Clearing the flag of a handle that is not
/// inheritable, or of a value that names no handle, changes nothing.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn stdio_not_inherited() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation};
    use windows_sys::Win32::System::Threading::{GetStartupInfoW, STARTUPINFOW};
    let clear = |h: HANDLE| {
        if !h.is_null() && h != INVALID_HANDLE_VALUE {
            // SAFETY: SetHandleInformation takes no pointer and changes one flag of a handle of
            // this process; for a value that names no handle (or a console pseudo handle) it fails.
            unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0) };
        }
    };
    clear(std::io::stdin().as_raw_handle() as HANDLE);
    clear(std::io::stdout().as_raw_handle() as HANDLE);
    clear(std::io::stderr().as_raw_handle() as HANDLE);
    let mut si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    // SAFETY: `si` is a STARTUPINFOW of the size its `cb` says; GetStartupInfoW only fills it in.
    unsafe { GetStartupInfoW(&mut si) };
    if si.lpReserved2.is_null() || si.cbReserved2 == 0 {
        return;
    }
    // SAFETY: lpReserved2 points to the cbReserved2 bytes of the creator's table, kept in this
    // process's parameters for its lifetime; they are only read here.
    let table = unsafe { std::slice::from_raw_parts(si.lpReserved2, usize::from(si.cbReserved2)) };
    for h in crt_handles(table) {
        clear(h as HANDLE);
    }
}

/// Starts `program args` in `dir` with CreateProcessW and `flags` (plus
/// CREATE_UNICODE_ENVIRONMENT and EXTENDED_STARTUPINFO_PRESENT), with this process's environment
/// less the names in `remove_env`. Its stdin, stdout and stderr are `\\.\NUL`, the only handle it
/// inherits. Returns its pid.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn spawn(program: &Path, args: &[&OsStr], dir: &Path, remove_env: &[&str], flags: u32) -> std::io::Result<u32> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::System::Threading::{
        CREATE_UNICODE_ENVIRONMENT, CreateProcessW, EXTENDED_STARTUPINFO_PRESENT, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute,
    };
    let wide = |s: &OsStr| s.encode_wide().collect::<Vec<u16>>();
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidInput, "a NUL or a quote in the daemon's command line, folder or environment");
    let program = wide(program.as_os_str());
    let args: Vec<Vec<u16>> = args.iter().map(|a| wide(a)).collect();
    let mut cmdline = command_line(&program, &args).ok_or_else(bad)?;
    let env = env_block(std::env::vars_os().map(|(k, v)| (wide(&k), wide(&v))).collect(), remove_env).ok_or_else(bad)?;
    // `command_line` checked the program for a NUL.
    let mut app = program;
    app.push(0);
    let mut cwd = plain_dir(&wide(dir.as_os_str()), full_path_is);
    if cwd.contains(&0) {
        return Err(bad());
    }
    cwd.push(0);

    // `\\.\NUL` for reading and writing: the child's stdin, stdout and stderr, and the one handle
    // in its list. Inheritable only for this call; closed when `nul` drops.
    let nul = std::fs::OpenOptions::new().read(true).write(true).open(r"\\.\NUL")?;
    let h = nul.as_raw_handle() as HANDLE;
    // SAFETY: `h` is `nul`'s handle, open for this whole call; SetHandleInformation takes no pointer.
    if unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    // The attribute list points to this array: declared before `list`, so it outlives it.
    let inherit: [HANDLE; 1] = [h];
    let mut list = AttributeList::new(1)?;
    // SAFETY: `list` is initialised for one attribute; `inherit` stays valid until `list` is
    // deleted and holds one open, inheritable handle.
    if unsafe { UpdateProcThreadAttribute(list.as_ptr(), 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, inherit.as_ptr().cast(), size_of_val(&inherit), std::ptr::null_mut(), std::ptr::null()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut si = STARTUPINFOEXW::default();
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = h;
    si.StartupInfo.hStdOutput = h;
    si.StartupInfo.hStdError = h;
    si.lpAttributeList = list.as_ptr();
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: the application name, folder and command line are NUL-terminated and outlive the
    // call (the command line mutable, as CreateProcessW requires); `env` is a whole UTF-16 block;
    // `si` is a STARTUPINFOEXW whose `cb` says so, with an initialised attribute list; `pi`
    // receives two handles, closed below.
    let ok = unsafe {
        CreateProcessW(
            app.as_ptr(),
            cmdline.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            flags | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            env.as_ptr().cast(),
            cwd.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: both handles come from CreateProcessW and are closed once.
    unsafe {
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    Ok(pi.dwProcessId)
}

/// A PROC_THREAD_ATTRIBUTE_LIST in pointer-aligned memory, deleted when dropped.
#[cfg(windows)]
struct AttributeList(Vec<usize>);

#[cfg(windows)]
#[allow(unsafe_code)]
impl AttributeList {
    fn new(count: u32) -> std::io::Result<AttributeList> {
        use windows_sys::Win32::System::Threading::InitializeProcThreadAttributeList;
        let mut size = 0usize;
        // SAFETY: a null list only asks for the size (the call then fails with
        // ERROR_INSUFFICIENT_BUFFER, as documented).
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &mut size) };
        if size == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: `buf` holds at least `size` bytes, pointer-aligned.
        if unsafe { InitializeProcThreadAttributeList(buf.as_mut_ptr().cast(), count, 0, &mut size) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(AttributeList(buf))
    }

    fn as_ptr(&mut self) -> windows_sys::Win32::System::Threading::LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: initialised in `new` (an AttributeList exists only then), deleted once.
        unsafe { windows_sys::Win32::System::Threading::DeleteProcThreadAttributeList(self.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// The arguments after the program name, as the MSVC runtime (since 2008) and
    /// CommandLineToArgvW split them: a reference for what [`push_arg`] writes.
    fn split_args(line: &str) -> Vec<String> {
        let mut chars = line.chars().peekable();
        // The program name: up to the closing quote, nothing escaped.
        assert_eq!(chars.next(), Some('"'));
        for c in chars.by_ref() {
            if c == '"' {
                break;
            }
        }
        let mut args = Vec::new();
        loop {
            while chars.next_if(|c| *c == ' ' || *c == '\t').is_some() {}
            if chars.peek().is_none() {
                return args;
            }
            let (mut arg, mut quoted) = (String::new(), false);
            while let Some(&c) = chars.peek() {
                if !quoted && (c == ' ' || c == '\t') {
                    break;
                }
                chars.next();
                match c {
                    '\\' => {
                        let mut n = 1;
                        while chars.next_if_eq(&'\\').is_some() {
                            n += 1;
                        }
                        if chars.peek() == Some(&'"') {
                            arg.extend(std::iter::repeat_n('\\', n / 2));
                            if n % 2 == 1 {
                                chars.next();
                                arg.push('"');
                            }
                        } else {
                            arg.extend(std::iter::repeat_n('\\', n));
                        }
                    }
                    '"' if quoted && chars.peek() == Some(&'"') => {
                        chars.next();
                        arg.push('"');
                    }
                    '"' => quoted = !quoted,
                    c => arg.push(c),
                }
            }
            args.push(arg);
        }
    }

    fn line(program: &str, args: &[&str]) -> String {
        let l = command_line(&w(program), &args.iter().map(|a| w(a)).collect::<Vec<_>>()).unwrap();
        assert_eq!(l.last(), Some(&0), "NUL-terminated");
        String::from_utf16(&l[..l.len() - 1]).unwrap()
    }

    #[test]
    fn the_command_line_quotes_as_the_msvc_runtime_splits() {
        let program = r"C:\Program Files\OpTermix\optermix-connector.exe";
        // The daemon's own command line, with spaces in the folders.
        let args = ["run", "--home", r"C:\Users\A B\AppData\Roaming\herdr", "--session", "herdr-rea", "--hc", r"C:\Program Files\OpTermix\core\hc.exe"]; // name-check: keep (core session, owner decision)
        assert_eq!(
            line(program, &args),
            r#""C:\Program Files\OpTermix\optermix-connector.exe" run --home "C:\Users\A B\AppData\Roaming\herdr" --session herdr-rea --hc "C:\Program Files\OpTermix\core\hc.exe""# // name-check: keep (core session, owner decision)
        );
        // Exact spellings of the hard cases.
        for (arg, quoted) in [
            ("plain", "plain"),
            (r"\\srv\share\dir\", r"\\srv\share\dir\"),
            ("", r#""""#),
            ("a b", r#""a b""#),
            (r"C:\dir x\", r#""C:\dir x\\""#),
            (r#"a"b"#, r#""a\"b""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            (r"a\\ b\\", r#""a\\ b\\\\""#),
            ("tab\there", "\"tab\there\""),
        ] {
            assert_eq!(line("p", &[arg]), format!("\"p\" {quoted}"), "{arg:?}");
        }
        // Every argument comes back as it was.
        let hard = ["", " ", "\"", "\\", "\\\"", "a\\", "a\\\\", "\"\"", "x \"y\" z\\", "C:\\a b\\\\", "é 名\\", "line\nfeed", "v\u{b}tab", "--home=C:\\x y\\"];
        assert_eq!(split_args(&line(program, &hard)), hard);
        assert_eq!(split_args(&line(program, &args)), args);
    }

    #[test]
    fn a_quote_or_nul_is_refused() {
        assert!(command_line(&w("C:\\a\"b.exe"), &[]).is_none(), "a program name cannot hold a quote");
        assert!(command_line(&w("C:\\a\0.exe"), &[]).is_none());
        assert!(command_line(&w("C:\\a.exe"), &[w("x\0y")]).is_none());
        assert_eq!(line("C:\\a.exe", &[]), "\"C:\\a.exe\"");
    }

    #[test]
    fn the_current_folder_loses_a_verbatim_prefix_only_when_it_reads_the_same() {
        let plain = |dir: &str, exact: bool| String::from_utf16(&plain_dir(&w(dir), |_| exact)).unwrap();
        assert_eq!(plain(r"\\?\C:\Users\A B\herdr\connector", true), r"C:\Users\A B\herdr\connector");
        assert_eq!(plain(r"\\?\UNC\srv\share\herdr\connector", true), r"\\srv\share\herdr\connector");
        // Win32 would read the plain spelling otherwise (a trailing dot, a long path): kept.
        assert_eq!(plain(r"\\?\C:\herdr.\connector", false), r"\\?\C:\herdr.\connector");
        assert_eq!(plain(r"C:\herdr\connector", false), r"C:\herdr\connector", "a plain folder is never checked");
        assert_eq!(plain(r"\\srv\share\connector", false), r"\\srv\share\connector");
        // What `exact` is asked: the plain spelling.
        let asked = std::cell::RefCell::new(Vec::new());
        plain_dir(&w(r"\\?\Volume{1}\connector"), |p| {
            asked.borrow_mut().push(String::from_utf16(p).unwrap());
            false
        });
        assert_eq!(asked.into_inner(), vec![r"Volume{1}\connector".to_owned()], "relative once stripped: Win32 reads it otherwise, so it is kept");
    }

    #[test]
    fn the_environment_block_drops_the_terminals_variables_and_is_sorted() {
        let vars = |v: &[(&str, &str)]| v.iter().map(|(k, v)| (w(k), w(v))).collect::<Vec<_>>();
        let block = env_block(
            vars(&[("Path", r"C:\Windows"), ("hc_socket", r"\\.\pipe\x"), ("HC_SESSION", "s"), ("=C:", r"C:\work"), ("apple", "1"), ("Hc_Terminal_Id", "7"), ("Banana", "")]),
            &["HC_TERMINAL_ID", "HC_SOCKET"],
        )
        .unwrap();
        let text = String::from_utf16(&block).unwrap();
        assert_eq!(text, "=C:=C:\\work\0apple=1\0Banana=\0HC_SESSION=s\0Path=C:\\Windows\0\0", "sorted ignoring case; HC_SOCKET and HC_TERMINAL_ID removed in any case");
        assert_eq!(env_block(Vec::new(), &[]).unwrap(), vec![0, 0], "an empty block is two NULs");
        assert_eq!(env_block(vars(&[("HC_SOCKET", "x")]), &["HC_SOCKET"]).unwrap(), vec![0, 0]);
        assert!(env_block(vars(&[("A", "x\0y")]), &[]).is_none());
    }

    #[test]
    fn the_runtimes_descriptor_table_is_read_only_when_whole() {
        const W: usize = size_of::<usize>();
        let table = |count: i32, flags: &[u8], handles: &[usize]| {
            let mut t = count.to_le_bytes().to_vec();
            t.extend_from_slice(flags);
            for h in handles {
                t.extend_from_slice(&h.to_le_bytes());
            }
            t
        };
        // Three descriptors (a creator such as node passes stdin, stdout and stderr so), the last
        // closed (INVALID_HANDLE_VALUE, which stdio_not_inherited skips).
        assert_eq!(crt_handles(&table(3, &[0x01, 0x09, 0x09], &[0x1c4, 0x2a8, usize::MAX])), vec![0x1c4, 0x2a8, usize::MAX]);
        // Unaligned handles after an odd number of flag bytes are read as well.
        assert_eq!(crt_handles(&table(1, &[0x01], &[0xdead_beef])), vec![0xdead_beef]);
        assert_eq!(crt_handles(&table(0, &[], &[])), Vec::<usize>::new());
        // A table shorter than its count, a negative count, no count: nothing.
        let mut short = table(3, &[1, 1, 1], &[4, 8, 12]);
        short.truncate(4 + 3 + 3 * W - 1);
        assert!(crt_handles(&short).is_empty());
        assert!(crt_handles(&table(-1, &[], &[])).is_empty());
        assert!(crt_handles(&table(i32::MAX, &[1], &[4])).is_empty());
        assert!(crt_handles(&[3, 0]).is_empty());
        assert!(crt_handles(&[]).is_empty());
    }
}
