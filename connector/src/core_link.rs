//! The connector's link to its local herdr-core (`hc connect` with an explicit session), and the
//! one gate every core call passes.
//!
//! The connector builds every core call itself. [`CoreMethod`] is the complete list of methods it
//! may call (there is no way to name `terminal.send`, `machine.*`, `file.*` or any other method),
//! and [`check_call`] checks each call's params right before it is sent: only the keys the
//! connector itself uses, never `on`, `line`, `env`, `parent`, `caller`, `wait` or `display`,
//! canonical terminal addresses only, the two forwarded document names only, and only the
//! labels endpoints write. A call that fails the check is not sent (and counted).
//!
//! [`CoreApi`] is implemented by [`RealCore`] (rea_protocol::hc) and, in tests, by a recording
//! fake core, so the malicious-Hub tests see exactly what would reach the core.

use anyhow::{Context, Result, anyhow, bail};
use rea_protocol::hc::{self, ConnectOptions, EventItem};
use rea_protocol::{DocStore, StoreError, ids, labels, limits};
use serde_json::{Value, json};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Every core method the connector ever calls (besides `hello`, `events.subscribe` and
/// `terminal.attach`, which have their own fixed entry points).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CoreMethod {
    TerminalList,
    TerminalGet,
    TerminalRun,
    TerminalKill,
    TerminalLabel,
    TerminalKeep,
    TerminalRead,
    DocGet,
    DocSet,
    MachineList,
}

impl CoreMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            CoreMethod::TerminalList => "terminal.list",
            CoreMethod::TerminalGet => "terminal.get",
            CoreMethod::TerminalRun => "terminal.run",
            CoreMethod::TerminalKill => "terminal.kill",
            CoreMethod::TerminalLabel => "terminal.label",
            CoreMethod::TerminalKeep => "terminal.keep",
            CoreMethod::TerminalRead => "terminal.read",
            CoreMethod::DocGet => "doc.get",
            CoreMethod::DocSet => "doc.set",
            CoreMethod::MachineList => "machine.list",
        }
    }

    fn allowed_keys(self) -> &'static [&'static str] {
        match self {
            CoreMethod::TerminalList => &["labels", "all"],
            CoreMethod::TerminalGet | CoreMethod::TerminalKill => &["terminal"],
            CoreMethod::TerminalRun => &["argv", "cwd", "name", "keep", "size", "labels"],
            CoreMethod::TerminalLabel => &["terminal", "labels"],
            CoreMethod::TerminalKeep => &["terminal", "keep"],
            CoreMethod::TerminalRead => &["terminal", "lines"],
            CoreMethod::DocGet => &["name"],
            CoreMethod::DocSet => &["name", "version", "value"],
            CoreMethod::MachineList => &[],
        }
    }
}

/// Labels the connector writes with terminal.label (placement, Park, seen/pinned).
const LABELS_WRITTEN: [&str; 4] = [labels::SPACE, labels::TAB, labels::SEEN, labels::PINNED];
/// Labels terminal.run sets on a terminal an endpoint starts.
const LABELS_AT_RUN: [&str; 4] = [labels::REA_CLIENT, labels::REA_OP, labels::REA_BY, labels::SEEN];

/// The gate before every core call (see the module doc).
pub fn check_call(method: CoreMethod, params: &Value) -> Result<(), String> {
    let obj = params.as_object().ok_or("params must be an object")?;
    if let Some(k) = obj.keys().find(|k| !method.allowed_keys().contains(&k.as_str())) {
        return Err(format!("{} never takes {k:?}", method.as_str()));
    }
    if let Some(t) = obj.get("terminal")
        && !t.as_str().is_some_and(ids::is_terminal_address)
    {
        return Err("terminal must be a canonical local address".into());
    }
    if matches!(method, CoreMethod::DocGet | CoreMethod::DocSet) && !obj.get("name").and_then(Value::as_str).is_some_and(rea_protocol::wire_connector::is_forwarded_doc) {
        return Err("only herdr-app and rea.control".into());
    }
    if let Some(l) = obj.get("labels") {
        let l = l.as_object().ok_or("labels must be an object")?;
        let allowed: &[&str] = match method {
            CoreMethod::TerminalRun => &LABELS_AT_RUN,
            CoreMethod::TerminalLabel => &LABELS_WRITTEN,
            CoreMethod::TerminalList => &[labels::REA_OP],
            _ => &[],
        };
        if l.iter().any(|(k, v)| !allowed.contains(&k.as_str()) || !v.is_string()) {
            return Err(format!("{} never writes those labels", method.as_str()));
        }
    }
    if method == CoreMethod::TerminalRun {
        let argv_ok = obj.get("argv").and_then(Value::as_array).is_some_and(|a| a.len() <= 64 && a.iter().all(|s| s.as_str().is_some_and(|s| !s.contains('\0'))));
        if !argv_ok || obj.get("keep") != Some(&Value::Bool(true)) {
            return Err("terminal.run needs argv strings and keep:true".into());
        }
    }
    Ok(())
}

/// What the connector needs from a core.
pub trait CoreApi: Send + Sync + 'static {
    type Events: EventSource;
    /// The hello result (core id, name, version, methods, features).
    fn hello(&self) -> &Value;
    fn alive(&self) -> bool;
    /// One call; callers go through [`LocalCore`], which runs [`check_call`] first.
    fn call_raw(&self, method: CoreMethod, params: Value, timeout: Duration) -> impl Future<Output = Result<Value>> + Send;
    /// One unfiltered events.subscribe: the event source and the snapshot (`seq`, `terminals`).
    fn subscribe(&self) -> impl Future<Output = Result<(Self::Events, Value)>> + Send;
    /// `terminal.attach` with the crate's fixed params ([`hc::attach_params`]: never `display`);
    /// callers go through [`LocalCore::attach`], which checks the address first. A core without
    /// streams (test fakes) refuses.
    fn attach(&self, terminal: &str, cols: u16, rows: u16, opts: hc::AttachOpts) -> impl Future<Output = Result<hc::Attached>> + Send {
        let _ = (terminal, cols, rows, opts);
        async { Err(anyhow!("this core has no terminal streams")) }
    }
    /// Credits an attached channel for output the Hub's socket took.
    fn credit(&self, channel: u32, n: usize) -> impl Future<Output = ()> + Send {
        let _ = (channel, n);
        async {}
    }
    /// Detaches a viewer; the program keeps running.
    fn detach(&self, channel: u32) -> impl Future<Output = ()> + Send {
        let _ = channel;
        async {}
    }
    /// Input (DATA) on an attached channel: only a control stream's, gated on the lease
    /// ([`crate::streams::Streams::input_channel`]).
    fn input(&self, channel: u32, bytes: &[u8]) -> impl Future<Output = ()> + Send {
        let _ = (channel, bytes);
        async {}
    }
    /// A RESIZE on an attached channel (a control stream with fit reflow).
    fn resize(&self, channel: u32, cols: u16, rows: u16) -> impl Future<Output = ()> + Send {
        let _ = (channel, cols, rows);
        async {}
    }
}

pub trait EventSource: Send + 'static {
    fn next(&mut self) -> impl Future<Output = Option<EventItem>> + Send;
}

/// Opens (and reopens) the core.
pub trait CoreConnector: Send + Sync + 'static {
    type Core: CoreApi;
    fn connect(&self) -> impl Future<Output = Result<Arc<Self::Core>>> + Send;
}

/// Calls the gate refused (never sent).
pub static REFUSED_CALLS: AtomicU64 = AtomicU64::new(0);

/// The connector's handle on its core: every call is checked by [`check_call`].
pub struct LocalCore<C: CoreApi> {
    pub inner: Arc<C>,
}

impl<C: CoreApi> Clone for LocalCore<C> {
    fn clone(&self) -> Self {
        LocalCore { inner: self.inner.clone() }
    }
}

impl<C: CoreApi> LocalCore<C> {
    pub fn new(inner: Arc<C>) -> Self {
        LocalCore { inner }
    }

    pub fn hello(&self) -> &Value {
        self.inner.hello()
    }

    pub fn alive(&self) -> bool {
        self.inner.alive()
    }

    pub fn core_id(&self) -> String {
        self.hello().pointer("/core/id").and_then(Value::as_str).filter(|i| ids::is_core_id(i)).unwrap_or("").to_owned()
    }

    pub fn core_name(&self) -> String {
        self.hello().pointer("/core/name").and_then(Value::as_str).map(rea_protocol::sanitize::name).unwrap_or_default()
    }

    pub fn core_version(&self) -> String {
        self.hello().get("version").and_then(Value::as_str).map(|v| rea_protocol::sanitize::display(v, 64)).unwrap_or_default()
    }

    pub async fn call(&self, method: CoreMethod, params: Value) -> Result<Value> {
        self.call_with(method, params, Duration::from_millis(limits::TIMEOUT_DOC_MS)).await
    }

    pub async fn call_with(&self, method: CoreMethod, params: Value, timeout: Duration) -> Result<Value> {
        if let Err(e) = check_call(method, &params) {
            REFUSED_CALLS.fetch_add(1, Ordering::Relaxed);
            crate::warn!("refused a core call: {e}");
            bail!("refused core call: {e}");
        }
        self.inner.call_raw(method, params, timeout).await
    }

    pub async fn get(&self, address: &str) -> Result<Value> {
        self.call(CoreMethod::TerminalGet, json!({"terminal": address})).await
    }

    /// This machine's live terminals (records of other machines dropped).
    pub async fn list(&self, label_filter: Option<(&str, &str)>) -> Result<Vec<Value>> {
        let mut p = json!({});
        if let Some((k, v)) = label_filter {
            p["labels"] = json!({k: v});
        }
        let r = self.call(CoreMethod::TerminalList, p).await?;
        Ok(r.get("terminals").and_then(Value::as_array).into_iter().flatten().filter(|t| t.get("machine").is_none() && t.get("address").and_then(Value::as_str).is_some_and(ids::is_terminal_address)).cloned().collect())
    }

    pub async fn label(&self, address: &str, l: &labels::Labels) -> Result<Value> {
        self.call(CoreMethod::TerminalLabel, json!({"terminal": address, "labels": l})).await
    }

    pub async fn doc_get(&self, name: &'static str) -> Result<(Value, u64)> {
        let r = self.call(CoreMethod::DocGet, json!({"name": name})).await?;
        let version = r.get("version").and_then(Value::as_u64).context("doc.get returned no version")?;
        Ok((r.get("value").cloned().unwrap_or(Value::Null), version))
    }

    pub async fn doc_set(&self, name: &'static str, version: u64, value: &Value) -> Result<u64> {
        let size = rea_protocol::herdr_app::serialized_len(value);
        if size > limits::DOC_MAX_BYTES {
            bail!("document {name} is {size} bytes; the core takes at most {}", limits::DOC_MAX_BYTES);
        }
        let r = self.call(CoreMethod::DocSet, json!({"name": name, "version": version, "value": value})).await?;
        r.get("version").and_then(Value::as_u64).context("doc.set returned no version")
    }

    /// Attaches to `address` (canonical `tN` only) with the crate's fixed attach params.
    pub async fn attach(&self, address: &str, cols: u16, rows: u16, opts: hc::AttachOpts) -> Result<hc::Attached> {
        if !ids::is_terminal_address(address) {
            REFUSED_CALLS.fetch_add(1, Ordering::Relaxed);
            bail!("refused core call: terminal.attach needs a canonical local address");
        }
        self.inner.attach(address, cols, rows, opts).await
    }

    pub async fn credit(&self, channel: u32, n: usize) {
        if n > 0 {
            self.inner.credit(channel, n).await;
        }
    }

    pub async fn detach(&self, channel: u32) {
        self.inner.detach(channel).await;
    }

    pub async fn input(&self, channel: u32, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.inner.input(channel, bytes).await;
        }
    }

    pub async fn resize(&self, channel: u32, cols: u16, rows: u16) {
        self.inner.resize(channel, cols, rows).await;
    }

    pub fn doc(&self, name: &'static str) -> CoreDocStore<C> {
        CoreDocStore { core: self.clone(), name }
    }

    pub fn terminals(&self) -> CoreTerminalOps<C> {
        CoreTerminalOps { core: self.clone() }
    }
}

/// A core call error as the CAS loops see it.
pub fn store_error(e: anyhow::Error) -> StoreError {
    if hc::error_kind(&e) == Some("conflict") {
        StoreError::Conflict
    } else if e.downcast_ref::<hc::Unavailable>().is_some() {
        StoreError::Unavailable(format!("{e:#}"))
    } else {
        StoreError::Other(format!("{e:#}"))
    }
}

/// One forwarded document as a CAS store.
pub struct CoreDocStore<C: CoreApi> {
    core: LocalCore<C>,
    name: &'static str,
}

impl<C: CoreApi> DocStore for CoreDocStore<C> {
    async fn get(&mut self) -> Result<(Value, u64), StoreError> {
        self.core.doc_get(self.name).await.map_err(store_error)
    }
    async fn set(&mut self, version: u64, value: &Value) -> Result<u64, StoreError> {
        self.core.doc_set(self.name, version, value).await.map_err(store_error)
    }
}

/// The terminal side of workspace edits.
pub struct CoreTerminalOps<C: CoreApi> {
    core: LocalCore<C>,
}

impl<C: CoreApi> rea_protocol::edits::TerminalOps for CoreTerminalOps<C> {
    async fn live(&mut self) -> Result<Vec<(String, labels::Labels)>, StoreError> {
        let list = self.core.list(None).await.map_err(store_error)?;
        Ok(list.iter().filter_map(|t| Some((t.get("address")?.as_str()?.to_owned(), labels::from_record(t)))).collect())
    }

    async fn step(&mut self, step: &rea_protocol::edits::TerminalStep) -> Result<(), StoreError> {
        let (name, params) = step.core_call();
        let method = match name {
            "terminal.label" => CoreMethod::TerminalLabel,
            "terminal.keep" => CoreMethod::TerminalKeep,
            "terminal.kill" => CoreMethod::TerminalKill,
            other => return Err(StoreError::Other(format!("unexpected step {other}"))),
        };
        self.core.call(method, params).await.map(|_| ()).map_err(store_error)
    }
}

// ---- the real core --------------------------------------------------------------------------

/// herdr-core through `hc connect` (rea_protocol::hc).
pub struct RealCore {
    core: Arc<hc::Core>,
}

impl CoreApi for RealCore {
    type Events = hc::EventStream;

    fn hello(&self) -> &Value {
        &self.core.hello
    }

    fn alive(&self) -> bool {
        self.core.alive()
    }

    async fn call_raw(&self, method: CoreMethod, params: Value, timeout: Duration) -> Result<Value> {
        self.core.call(method.as_str(), params, timeout).await
    }

    async fn subscribe(&self) -> Result<(hc::EventStream, Value)> {
        let (_, events, snapshot) = self.core.subscribe(json!({})).await?;
        Ok((events, snapshot))
    }

    async fn attach(&self, terminal: &str, cols: u16, rows: u16, opts: hc::AttachOpts) -> Result<hc::Attached> {
        self.core.attach(terminal, cols, rows, opts).await
    }

    async fn credit(&self, channel: u32, n: usize) {
        self.core.credit(channel, n).await;
    }

    async fn detach(&self, channel: u32) {
        self.core.detach(channel).await;
    }

    async fn input(&self, channel: u32, bytes: &[u8]) {
        self.core.input(channel, bytes).await;
    }

    async fn resize(&self, channel: u32, cols: u16, rows: u16) {
        self.core.resize(channel, cols, rows).await;
    }
}

impl EventSource for hc::EventStream {
    async fn next(&mut self) -> Option<EventItem> {
        hc::EventStream::next(self).await
    }
}

/// Opens the core for one session through one `hc` binary.
#[derive(Clone, Debug)]
pub struct HcConnector {
    pub hc: PathBuf,
    pub session: String,
}

impl CoreConnector for HcConnector {
    type Core = RealCore;

    async fn connect(&self) -> Result<Arc<RealCore>> {
        let core = hc::Core::connect(&self.hc, &self.session, &ConnectOptions::CONNECTOR_PRODUCTION).await?;
        Ok(Arc::new(RealCore { core }))
    }
}

/// The session: `--session`, else HC_SESSION, else `herdr-rea`. Empty, `default` and other
/// reserved names are refused (only `herdr-rea` itself may be used).
pub fn resolve_session(explicit: Option<&str>) -> Result<String> {
    let s = match explicit {
        Some(s) => s.to_owned(),
        None => std::env::var("HC_SESSION").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "herdr-rea".into()),
    };
    hc::check_session(&s, ConnectOptions::CONNECTOR_PRODUCTION.allow_sessions)?;
    Ok(s)
}

fn exe_name(base: &str) -> String {
    if cfg!(windows) { format!("{base}.exe") } else { base.to_owned() }
}

/// `hc --version` of a candidate: `hc 0.1.22` or later. A candidate that does not answer within
/// 5 s is killed and skipped (find_hc runs inside the 15 s CLI budget and at daemon start).
/// Windows: without a window (CREATE_NO_WINDOW), as git; the daemon has no console, so the
/// candidate would otherwise get a new, visible console window.
fn hc_version_ok(path: &Path) -> bool {
    use std::io::Read;
    let mut cmd = std::process::Command::new(path);
    cmd.arg("--version")
        .env_remove("HC_TERMINAL_ID")
        .env_remove("HC_SOCKET")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // CREATE_NO_WINDOW
    let child = cmd.spawn();
    let Ok(mut child) = child else { return false };
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    };
    let mut out = String::new();
    if !status.success() || child.stdout.take().is_none_or(|mut o| o.by_ref().take(4096).read_to_string(&mut out).is_err()) {
        return false;
    }
    let v = out.trim();
    v.starts_with("hc ") && rea_protocol::wire_connector::semver(v) >= rea_protocol::wire_connector::semver(rea_protocol::wire_connector::MIN_CORE_VERSION)
}

/// The hc to use: `--hc`, else `<exe dir>/core/hc`, else a PATH `hc` that reports 0.1.22 or later.
pub fn find_hc(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        return Ok(p.to_path_buf());
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        let bundled = dir.join("core").join(exe_name("hc"));
        if bundled.is_file() {
            return Ok(bundled);
        }
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    for d in std::env::split_paths(&path) {
        let c = d.join(exe_name("hc"));
        if c.is_file() && hc_version_ok(&c) {
            return Ok(c);
        }
    }
    Err(anyhow!("no herdr-core: neither <app>/core/hc nor an hc 0.1.22+ on PATH"))
}

/// Reads the local core's hello (pairing: core id, name and version).
pub async fn probe_core(connector: &HcConnector) -> Result<Value> {
    let c = connector.connect().await?;
    Ok(c.hello().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_refuses_everything_the_connector_never_sends() {
        use CoreMethod::*;
        let ok = [
            (TerminalGet, json!({"terminal": "t3"})),
            (TerminalList, json!({})),
            (TerminalList, json!({"labels": {"rea.op": "op_x"}})),
            (TerminalLabel, json!({"terminal": "t3", "labels": {"herdr.space": "", "herdr.tab": ""}})),
            (TerminalKeep, json!({"terminal": "t3", "keep": false})),
            (TerminalRead, json!({"terminal": "t3", "lines": 40})),
            (DocGet, json!({"name": "herdr-app"})),
            (DocSet, json!({"name": "rea.control", "version": 2, "value": null})),
            (MachineList, json!({})),
            (TerminalRun, json!({"argv": [], "cwd": "/home/u", "keep": true, "size": {"cols": 80, "rows": 24}, "labels": {"rea.client": "hub", "rea.op": "op_x", "rea.by": "cl_y", "herdr.seen": "0"}})),
        ];
        for (m, p) in ok {
            assert!(check_call(m, &p).is_ok(), "{m:?} {p}");
        }
        let bad = [
            (TerminalGet, json!({"terminal": "rmt/t3"})),
            (TerminalGet, json!({"terminal": "main"})),
            (TerminalGet, json!({"terminal": "t3", "on": "rmt"})),
            (TerminalKill, json!({"terminal": "t3", "caller": "t1"})),
            (DocGet, json!({"name": "other.doc"})),
            (DocSet, json!({"name": "herdr-app", "version": 1, "value": {}, "on": "x"})),
            (TerminalLabel, json!({"terminal": "t3", "labels": {"rea.by": "cl_attacker"}})),
            (TerminalLabel, json!({"terminal": "t3", "labels": {"x.secret": "y"}})),
            (TerminalRun, json!({"argv": ["sh"], "keep": true, "line": "rm -rf ~"})),
            (TerminalRun, json!({"argv": ["sh"], "keep": true, "env": {"X": "1"}})),
            (TerminalRun, json!({"argv": ["sh"], "keep": false})),
            (TerminalRun, json!({"argv": ["sh"], "keep": true, "wait": true})),
            (TerminalRun, json!({"argv": ["sh"], "keep": true, "display": {}})),
            (TerminalRun, json!({"argv": ["sh"], "keep": true, "parent": "t1"})),
            (MachineList, json!({"on": "x"})),
            (TerminalList, json!({"labels": {"herdr.space": "sp"}})),
            (TerminalGet, json!("t3")),
        ];
        for (m, p) in bad {
            assert!(check_call(m, &p).is_err(), "{m:?} {p}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_hanging_hc_is_killed_after_5s() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rea-conn-hc-{}", crate::paths::random_hex(4)));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("hc");
        std::fs::write(&fake, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = std::time::Instant::now();
        assert!(!hc_version_ok(&fake));
        assert!(t.elapsed() < Duration::from_secs(7), "{:?}", t.elapsed());
        std::fs::write(&fake, "#!/bin/sh\necho 'hc 0.1.22'\n").unwrap();
        assert!(hc_version_ok(&fake));
        std::fs::write(&fake, "#!/bin/sh\necho 'hc 0.1.18'\n").unwrap();
        assert!(!hc_version_ok(&fake));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sessions_are_explicit_and_never_default() {
        assert_eq!(resolve_session(Some("rea-m08-s6-c1")).unwrap(), "rea-m08-s6-c1");
        assert_eq!(resolve_session(Some("herdr-rea")).unwrap(), "herdr-rea");
        for bad in ["", "default", "DEFAULT", "herdr-rea-web", "Herdr-Rea", "..", "a b"] {
            assert!(resolve_session(Some(bad)).is_err(), "{bad}");
        }
    }
}
