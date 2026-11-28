//! Host keys of the SSH machines the Hub adds to its own core (M08 slice S13; TM-18, open item 12,
//! docs/MACHINE-REGISTRY.md "Sightings and import").
//!
//! The Hub core dials its SSH machines with the system OpenSSH (its config, keys and known_hosts):
//! an unknown or changed host key is refused there (`StrictHostKeyChecking` `ask` without a
//! terminal, or `yes`). Nothing a browser sends can make a key trusted except this owner flow:
//!
//! 1. `POST /api/v2/machines/host-key {target}` ([`preview`]): `ssh -G` says where the target leads
//!    (host, port, `HostKeyAlias`, the known_hosts files and `StrictHostKeyChecking`, exactly as the
//!    core's own ssh reads its config), `ssh-keyscan` reads the keys the machine offers, and
//!    `ssh-keygen -F` what known_hosts holds for that name (hashed entries too). The web shows the
//!    key ssh uses as `SHA256:…` and as a 4×4 grid ([`shown_key`]: the best-ranked key known_hosts
//!    trusts, since ssh puts known algorithms first; with none trusted, ed25519 before ecdsa
//!    before rsa).
//! 2. Adding (`POST /api/v2/machines`, or an import's `add_to_hub`) names that fingerprint
//!    ([`confirm`]): the keys are read again and the add goes on only when the key ssh uses still
//!    has exactly that fingerprint ([`check_confirmed`]). An unknown key is then appended to the
//!    user known_hosts file ssh named (created 0600, its folder 0700); a key already trusted is left
//!    alone.
//! 3. A name for which known_hosts already holds another key (`changed`) is refused, whatever was
//!    confirmed: a key is never replaced or removed from the web. So is a configuration that turns
//!    host key checking off (`StrictHostKeyChecking no`), where a changed key would connect.
//! 4. An add that fails after its key was appended takes back exactly the line it appended
//!    ([`remove_appended`], S13 review round 2): only a machine the Hub keeps leaves a key behind.
//!
//! What [`preview`] and [`confirm`] decide once their programs ran is pure ([`preview_of`],
//! [`confirm_plan`]), so it is unit-tested with a multi-key machine; a rebind's gate is
//! [`still_trusted`].
//!
//! The programs are the ones on the Hub's PATH (`ssh`, `ssh-keyscan`, `ssh-keygen`; the image's
//! openssh-client), never through a shell, with fixed arguments after a validated target, each with
//! a timeout, and at most two checks at a time.

use rea_protocol::wire_sync::{HostKeyInfo, HostKeyPreview, HostKeyTrust};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;

/// Per program run.
const RUN_TIMEOUT: Duration = Duration::from_secs(10);
/// `ssh-keyscan -T`.
const KEYSCAN_TIMEOUT_S: u32 = 5;
/// Output read from any of the programs.
const OUTPUT_MAX: usize = 256 * 1024;

/// Host key checks at once, Hub-wide (each may wait for a network timeout).
static CHECKS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
/// Appends to known_hosts, one at a time.
static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Why a host key check or confirmation failed; each maps to one REST answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyError {
    /// Not an ssh target the Hub dials (`ssh alias`, `user@host`, `user@host:port`).
    BadTarget,
    /// No `SHA256:` fingerprint was named (TM-18: adding without confirmation).
    Required,
    /// ssh could not read its configuration for the target.
    Unresolved(String),
    /// The machine offered no host key (not reachable, or not an SSH server).
    Unreachable(String),
    /// known_hosts holds another key for this name.
    Changed { seen: String, known: Vec<String> },
    /// The machine offers no key with the confirmed fingerprint (it changed since it was shown).
    Mismatch { seen: String },
    /// `StrictHostKeyChecking` is off for this target: a changed key would connect.
    CheckingOff(String),
    /// A rebind (S13 review round 2): known_hosts holds no key for the machine any more, and a
    /// rebind never adds one.
    NotTrusted { seen: String },
    Io(String),
}

impl HostKeyError {
    pub fn status(&self) -> axum::http::StatusCode {
        use axum::http::StatusCode;
        match self {
            HostKeyError::BadTarget | HostKeyError::Required | HostKeyError::Unresolved(_) => StatusCode::UNPROCESSABLE_ENTITY,
            HostKeyError::Unreachable(_) => StatusCode::BAD_GATEWAY,
            HostKeyError::Changed { .. } | HostKeyError::Mismatch { .. } | HostKeyError::CheckingOff(_) | HostKeyError::NotTrusted { .. } => StatusCode::CONFLICT,
            HostKeyError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            HostKeyError::BadTarget | HostKeyError::Unresolved(_) => "invalid",
            HostKeyError::Required => "fingerprint_required",
            HostKeyError::Unreachable(_) => "unreachable",
            HostKeyError::Changed { .. } => "host_key_changed",
            HostKeyError::Mismatch { .. } => "fingerprint_mismatch",
            HostKeyError::CheckingOff(_) => "host_key_checking_off",
            HostKeyError::NotTrusted { .. } => "host_key_not_trusted",
            HostKeyError::Io(_) => "internal",
        }
    }

    pub fn message(&self) -> String {
        match self {
            HostKeyError::BadTarget => "Use an ssh alias, user@host or user@host:port".into(),
            HostKeyError::Required => "Check the machine's host key first and confirm the fingerprint it shows".into(),
            HostKeyError::Unresolved(m) => format!("The Hub's ssh could not read its configuration for this target: {m}"),
            HostKeyError::Unreachable(m) => format!("No host key could be read from the machine: {m}"),
            HostKeyError::Changed { seen, known } => format!(
                "The machine shows {seen}, but the Hub already trusts another key for it ({}). A changed host key is refused; if the machine was really reinstalled, remove its old key from the Hub's known_hosts first",
                known.join(", ")
            ),
            HostKeyError::Mismatch { seen } => format!("The machine now shows {seen}, not the fingerprint you confirmed. Check its host key again"),
            HostKeyError::CheckingOff(s) => format!("The Hub's ssh has StrictHostKeyChecking {s} for this target, so a changed key would connect; turn host key checking on first"),
            HostKeyError::NotTrusted { seen } => {
                format!("The Hub's known_hosts no longer holds a key for this machine (it shows {seen}), and a rebind never adds one: forget it and add it again with its host key checked")
            }
            HostKeyError::Io(_) => "The Hub could not record the host key".into(),
        }
    }

    /// Extra fields of the REST error body.
    pub fn extra(&self) -> serde_json::Value {
        match self {
            HostKeyError::Changed { seen, known } => serde_json::json!({"fingerprint": seen, "known": known}),
            HostKeyError::Mismatch { seen } | HostKeyError::NotTrusted { seen } => serde_json::json!({"fingerprint": seen}),
            _ => serde_json::Value::Null,
        }
    }
}

/// An ssh target as herdr-core takes it (`alias`, `user@host`, `user@host:port`, `[v6]:port`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}

/// A target as the Hub passes it on to its core and ssh: `ssh://user@host:port` (how a core lists
/// a machine it added) becomes `user@host:port`; the result passes `api::valid_target` (no option,
/// space, path or shell character). None: not an ssh target the Hub dials.
pub fn normalize_target(t: &str) -> Option<String> {
    let t = t.trim();
    let t = t.strip_prefix("ssh://").unwrap_or(t);
    let t = t.strip_suffix('/').unwrap_or(t);
    (crate::api::valid_target(t) && parse_target(t).is_some()).then(|| t.to_owned())
}

/// Parses a target the way the core does (`can@10.0.0.7:2222`, also as `ssh://…`); plain ssh
/// would read `host:port` as a host name, so the port is passed with `-p`. Only targets that pass
/// `api::valid_target` once normalized are parsed.
pub fn parse_target(t: &str) -> Option<Target> {
    let t = t.trim();
    let t = t.strip_prefix("ssh://").unwrap_or(t);
    let t = t.strip_suffix('/').unwrap_or(t);
    if !crate::api::valid_target(t) {
        return None;
    }
    let (user, rest) = match t.rsplit_once('@') {
        Some((u, r)) => (Some(u), r),
        None => (None, t),
    };
    if user.is_some_and(|u| u.is_empty() || u.contains(['@', ':', '[', ']'])) {
        return None;
    }
    let (host, port) = if let Some(inner) = rest.strip_prefix('[') {
        let (h, after) = inner.split_once(']')?;
        match after {
            "" => (h, None),
            p => (h, Some(p.strip_prefix(':')?)),
        }
    } else {
        match rest.matches(':').count() {
            0 => (rest, None),
            1 => {
                let (h, p) = rest.split_once(':')?;
                (h, Some(p))
            }
            // An IPv6 address without brackets: no port.
            _ => (rest, None),
        }
    };
    if host.is_empty() || host.starts_with('-') || host.contains(['[', ']', '@']) {
        return None;
    }
    let port = match port {
        None => None,
        Some(p) => Some(p.parse::<u16>().ok().filter(|p| *p > 0)?),
    };
    Some(Target { user: user.map(str::to_owned), host: host.to_owned(), port })
}

/// What `ssh -G` says about a target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub host: String,
    pub port: u16,
    pub key_alias: Option<String>,
    /// UserKnownHostsFile entries (new keys are written to the first).
    pub user_files: Vec<PathBuf>,
    /// GlobalKnownHostsFile entries (read only).
    pub global_files: Vec<PathBuf>,
    pub strict: String,
}

impl Resolved {
    /// The name ssh looks the key up under: `HostKeyAlias`, else `host` on port 22, else
    /// `[host]:port`.
    pub fn known_name(&self) -> String {
        match &self.key_alias {
            Some(a) => a.clone(),
            None if self.port == 22 => self.host.clone(),
            None => format!("[{}]:{}", self.host, self.port),
        }
    }

    /// Host key checking is off: a changed key would connect.
    pub fn checking_off(&self) -> bool {
        strict_off(&self.strict)
    }
}

/// `StrictHostKeyChecking` as `ssh -G` prints it turns checking off.
fn strict_off(strict: &str) -> bool {
    matches!(strict, "false" | "no" | "off")
}

/// A host name ssh may dial and ssh-keyscan may scan: no option, nothing but name characters.
fn valid_host(h: &str) -> bool {
    !h.is_empty() && h.len() <= 255 && !h.starts_with('-') && h.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:%".contains(c))
}

/// Parses `ssh -G` output.
pub fn parse_g(text: &str) -> Option<Resolved> {
    let mut host = None;
    let mut port = None;
    let mut key_alias = None;
    let mut user_files = Vec::new();
    let mut global_files = Vec::new();
    let mut strict = String::from("ask");
    for line in text.lines() {
        let Some((k, v)) = line.split_once(' ') else { continue };
        let v = v.trim();
        match k {
            "hostname" => host = Some(v.to_owned()),
            "port" => port = v.parse::<u16>().ok(),
            "hostkeyalias" if v != "none" && !v.is_empty() => key_alias = Some(v.to_owned()),
            "userknownhostsfile" => user_files = v.split_whitespace().filter(|f| *f != "none").map(PathBuf::from).collect(),
            "globalknownhostsfile" => global_files = v.split_whitespace().filter(|f| *f != "none").map(PathBuf::from).collect(),
            "stricthostkeychecking" => strict = v.to_owned(),
            _ => {}
        }
    }
    let host = host.filter(|h| valid_host(h))?;
    Some(Resolved { host, port: port.filter(|p| *p > 0)?, key_alias, user_files, global_files, strict })
}

/// One host key the machine offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub kind: String,
    pub b64: String,
    pub fingerprint: String,
}

impl Key {
    fn info(&self) -> HostKeyInfo {
        HostKeyInfo { key_type: self.kind.clone(), fingerprint: self.fingerprint.clone() }
    }
}

/// The OpenSSH fingerprint of a key blob: `SHA256:` + unpadded standard base64 of its SHA-256.
pub fn fingerprint(blob: &[u8]) -> String {
    use base64::Engine;
    format!("SHA256:{}", base64::engine::general_purpose::STANDARD_NO_PAD.encode(rea_protocol::ids::sha256(blob)))
}

fn key_of(kind: &str, b64: &str) -> Option<Key> {
    use base64::Engine;
    let known_kind = kind == "ssh-ed25519" || kind == "ssh-rsa" || kind.starts_with("ecdsa-sha2-nistp") || kind.starts_with("sk-");
    if !known_kind || kind.len() > 64 {
        return None;
    }
    let blob = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    if blob.is_empty() || blob.len() > 4096 {
        return None;
    }
    Some(Key { kind: kind.to_owned(), b64: b64.to_owned(), fingerprint: fingerprint(&blob) })
}

/// Parses `ssh-keyscan` output (`host keytype base64` per line; comments skipped), one key per
/// type.
pub fn parse_keyscan(text: &str) -> Vec<Key> {
    let mut out: Vec<Key> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut it = line.split_whitespace();
        let (Some(_host), Some(kind), Some(b64)) = (it.next(), it.next(), it.next()) else { continue };
        if let Some(k) = key_of(kind, b64)
            && !out.iter().any(|o| o.kind == k.kind)
        {
            out.push(k);
        }
    }
    out
}

/// The order ssh prefers: ed25519, then ecdsa, then rsa.
fn rank(kind: &str) -> u8 {
    match kind {
        "ssh-ed25519" => 0,
        k if k.starts_with("ecdsa-sha2-") => 1,
        "ssh-rsa" => 2,
        _ => 3,
    }
}

/// The best-ranked offered key (ed25519, then ecdsa, then rsa): the one ssh uses when known_hosts
/// holds none of them.
pub fn preferred(keys: &[Key]) -> Option<&Key> {
    keys.iter().min_by_key(|k| rank(&k.kind))
}

fn same_key(a: &Key, b: &Key) -> bool {
    a.kind == b.kind && a.b64 == b.b64
}

/// The key ssh will use, shown to the owner and the only one a confirmation may name (S13 review):
/// when known_hosts trusts an offered key, the best-ranked trusted one (OpenSSH puts the host key
/// algorithms it has known keys for first, so it connects with that key, not with a better-ranked
/// new one); otherwise the best-ranked offered key.
pub fn shown_key<'a>(keys: &'a [Key], known: &[KnownKey], trust: HostKeyTrust) -> Option<&'a Key> {
    if trust == HostKeyTrust::Trusted {
        let trusted = keys.iter().filter(|o| known.iter().any(|k| k.marker.is_none() && same_key(&k.key, o))).min_by_key(|k| rank(&k.kind));
        if trusted.is_some() {
            return trusted;
        }
    }
    preferred(keys)
}

/// Whether the confirmed fingerprint `fpr` may be added (a pure check of what [`confirm`] read):
/// a name known_hosts holds another key for is `Changed` (never replaced from here); otherwise the
/// fingerprint must be the shown key's ([`shown_key`]), else `Mismatch` naming that key. Ok(Some):
/// that key is new and is to be written to known_hosts; Ok(None): it is trusted already.
pub fn check_confirmed(keys: &[Key], known: &[KnownKey], fpr: &str) -> Result<Option<Key>, HostKeyError> {
    let trust = trust_of(keys, known);
    let shown = shown_key(keys, known, trust);
    let seen = shown.map(|k| k.fingerprint.clone()).unwrap_or_default();
    match trust {
        HostKeyTrust::Changed => Err(HostKeyError::Changed { seen, known: known.iter().filter(|k| k.marker.is_none()).map(|k| k.key.fingerprint.clone()).collect() }),
        _ if seen != fpr => Err(HostKeyError::Mismatch { seen }),
        HostKeyTrust::Trusted => Ok(None),
        HostKeyTrust::Unknown => Ok(shown.cloned()),
    }
}

/// One known_hosts line `ssh-keygen -F` found for a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownKey {
    pub marker: Option<String>,
    pub key: Key,
}

/// Parses `ssh-keygen -F <name> -f <file>` output (comment lines say where each was found).
pub fn parse_known(text: &str) -> Vec<KnownKey> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut parts: Vec<&str> = line.split_whitespace().collect();
        let marker = match parts.first() {
            Some(m) if m.starts_with('@') => {
                let m = (*m).to_owned();
                parts.remove(0);
                Some(m)
            }
            _ => None,
        };
        if parts.len() < 3 {
            continue;
        }
        if let Some(key) = key_of(parts[1], parts[2]) {
            out.push(KnownKey { marker, key });
        }
    }
    out
}

/// What ssh would make of the keys offered now, given what known_hosts holds for the name.
pub fn trust_of(offered: &[Key], known: &[KnownKey]) -> HostKeyTrust {
    // A key known_hosts marks @revoked is refused by ssh: never "trusted".
    if known.iter().any(|k| k.marker.as_deref() == Some("@revoked") && offered.iter().any(|o| same_key(o, &k.key))) {
        return HostKeyTrust::Changed;
    }
    let plain: Vec<&KnownKey> = known.iter().filter(|k| k.marker.is_none()).collect();
    if plain.iter().any(|k| offered.iter().any(|o| same_key(o, &k.key))) {
        HostKeyTrust::Trusted
    } else if plain.is_empty() {
        HostKeyTrust::Unknown
    } else {
        HostKeyTrust::Changed
    }
}

/// Runs one program with fixed arguments: stdout when it ran (any exit code), with a timeout.
async fn run(program: &str, args: &[&str]) -> Result<(i32, String, String), String> {
    let mut c = Command::new(program);
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    let out = match tokio::time::timeout(RUN_TIMEOUT, c.output()).await {
        Err(_) => return Err(format!("{program} took longer than {} s", RUN_TIMEOUT.as_secs())),
        Ok(Err(e)) => return Err(format!("{program}: {e}")),
        Ok(Ok(o)) => o,
    };
    let text = |b: &[u8]| String::from_utf8_lossy(&b[..b.len().min(OUTPUT_MAX)]).into_owned();
    Ok((out.status.code().unwrap_or(-1), text(&out.stdout), text(&out.stderr)))
}

fn first_line(s: &str) -> String {
    let l = s.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("Pseudo-terminal")).unwrap_or("");
    rea_protocol::sanitize::display(l, 200)
}

/// `ssh -G` for a target.
pub async fn resolve(t: &Target) -> Result<Resolved, HostKeyError> {
    let port = t.port.map(|p| p.to_string());
    let dest = match &t.user {
        Some(u) => format!("{u}@{}", t.host),
        None => t.host.clone(),
    };
    let mut args = vec!["-G"];
    if let Some(p) = &port {
        args.extend(["-p", p.as_str()]);
    }
    args.extend(["--", dest.as_str()]);
    let (code, out, err) = run("ssh", &args).await.map_err(HostKeyError::Unresolved)?;
    if code != 0 {
        return Err(HostKeyError::Unresolved(first_line(&err)));
    }
    parse_g(&out).ok_or_else(|| HostKeyError::Unresolved("no usable host name or port".into()))
}

/// The keys the machine offers now (`ssh-keyscan`).
pub async fn scan(r: &Resolved) -> Result<Vec<Key>, HostKeyError> {
    let port = r.port.to_string();
    let t = KEYSCAN_TIMEOUT_S.to_string();
    let (_, out, err) = run("ssh-keyscan", &["-T", &t, "-p", &port, "-t", "ed25519,ecdsa,rsa", "--", &r.host]).await.map_err(HostKeyError::Unreachable)?;
    let keys = parse_keyscan(&out);
    if keys.is_empty() {
        let why = first_line(&err);
        return Err(HostKeyError::Unreachable(if why.is_empty() { format!("nothing answered on {}:{}", r.host, r.port) } else { why }));
    }
    Ok(keys)
}

/// What every known_hosts file ssh reads holds for the name.
pub async fn known(r: &Resolved) -> Result<Vec<KnownKey>, HostKeyError> {
    let name = r.known_name();
    let mut out = Vec::new();
    for f in r.user_files.iter().chain(&r.global_files) {
        if !f.is_file() {
            continue;
        }
        let Some(path) = f.to_str() else { continue };
        let (code, text, err) = run("ssh-keygen", &["-F", &name, "-f", path]).await.map_err(HostKeyError::Io)?;
        match code {
            0 => out.extend(parse_known(&text)),
            1 => {}
            _ => return Err(HostKeyError::Io(first_line(&err))),
        }
    }
    Ok(out)
}

/// `POST /api/v2/machines/host-key`: the key the machine shows now and what the Hub makes of it.
pub async fn preview(target: &str) -> Result<HostKeyPreview, HostKeyError> {
    let t = parse_target(target).ok_or(HostKeyError::BadTarget)?;
    let _permit = CHECKS.acquire().await.map_err(|e| HostKeyError::Io(e.to_string()))?;
    let r = resolve(&t).await?;
    let keys = scan(&r).await?;
    let known = known(&r).await?;
    preview_of(target, &r, &keys, &known).ok_or_else(|| HostKeyError::Unreachable("no host key was read".into()))
}

/// What [`preview`] shows for what its programs read (pure; S13 review round 2): the key ssh will
/// use ([`shown_key`], never simply the best-ranked one) with the trust known_hosts gives it. None
/// without any offered key.
pub fn preview_of(target: &str, r: &Resolved, keys: &[Key], known: &[KnownKey]) -> Option<HostKeyPreview> {
    let trust = trust_of(keys, known);
    let best = shown_key(keys, known, trust)?;
    Some(HostKeyPreview {
        target: target.to_owned(),
        host: r.host.clone(),
        port: r.port,
        known_as: r.known_name(),
        key_type: best.kind.clone(),
        fingerprint: best.fingerprint.clone(),
        keys: keys.iter().map(Key::info).collect(),
        trust,
        known: known.iter().filter(|k| k.marker.is_none()).map(|k| k.key.info()).collect(),
        strict: r.strict.clone(),
    })
}

/// The known_hosts line an add appended (S13 review round 2: taken back when the add fails).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// The name it was written under.
    pub name: String,
    pub file: PathBuf,
    /// Exactly the text appended (a leading newline when the file did not end with one).
    pub text: String,
}

/// What [`confirm`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmed {
    pub fingerprint: String,
    /// What it appended to known_hosts, when the key was new there.
    pub written: Option<Written>,
}

/// Before an add: the key ssh will use (the one the preview showed, [`shown_key`]) must still have
/// exactly the confirmed fingerprint ([`confirm_plan`]). An unknown key is recorded in the user
/// known_hosts file; a changed one, or host key checking turned off, is refused (nothing written).
pub async fn confirm(target: &str, fpr: Option<&str>) -> Result<Confirmed, HostKeyError> {
    let t = parse_target(target).ok_or(HostKeyError::BadTarget)?;
    let fpr = fpr.ok_or(HostKeyError::Required)?;
    let _permit = CHECKS.acquire().await.map_err(|e| HostKeyError::Io(e.to_string()))?;
    let r = resolve(&t).await?;
    if r.checking_off() {
        return Err(HostKeyError::CheckingOff(r.strict.clone()));
    }
    let keys = scan(&r).await?;
    let known = known(&r).await?;
    match confirm_plan(&r, &keys, &known, fpr)? {
        None => Ok(Confirmed { fingerprint: fpr.to_owned(), written: None }),
        Some((file, name, key)) => {
            let text = append_known(&file, &name, &key).map_err(|e| HostKeyError::Io(e.to_string()))?;
            Ok(Confirmed { fingerprint: fpr.to_owned(), written: Some(Written { name, file, text }) })
        }
    }
}

/// What [`confirm`] decides for what its programs read (pure; S13 review round 2): refused when
/// checking is off or [`check_confirmed`] refuses; Ok(None) when the key is trusted already;
/// otherwise the file, name and key to append (the first UserKnownHostsFile ssh names).
pub fn confirm_plan(r: &Resolved, keys: &[Key], known: &[KnownKey], fpr: &str) -> Result<Option<(PathBuf, String, Key)>, HostKeyError> {
    if r.checking_off() {
        return Err(HostKeyError::CheckingOff(r.strict.clone()));
    }
    match check_confirmed(keys, known, fpr)? {
        None => Ok(None),
        Some(key) => {
            let Some(file) = r.user_files.first() else { return Err(HostKeyError::Io("ssh names no UserKnownHostsFile".into())) };
            Ok(Some((file.clone(), r.known_name(), key)))
        }
    }
}

/// A rebind's gate (pure; S13 review round 2): the Hub core adds the alias again only while the
/// machine's host key is the one known_hosts trusts and checking is on. A changed key is `409
/// host_key_changed` (never replaced from here), a key known_hosts no longer holds `409
/// host_key_not_trusted` (a rebind never adds one), checking off `409 host_key_checking_off`.
pub fn still_trusted(p: &HostKeyPreview) -> Result<(), HostKeyError> {
    if strict_off(&p.strict) {
        return Err(HostKeyError::CheckingOff(p.strict.clone()));
    }
    match p.trust {
        HostKeyTrust::Trusted => Ok(()),
        HostKeyTrust::Changed => Err(HostKeyError::Changed { seen: p.fingerprint.clone(), known: p.known.iter().map(|k| k.fingerprint.clone()).collect() }),
        HostKeyTrust::Unknown => Err(HostKeyError::NotTrusted { seen: p.fingerprint.clone() }),
    }
}

/// Takes back a line [`append_known`] appended (S13 review round 2: the add it was for failed):
/// the file's tail when it still ends with exactly that text, else the last whole line equal to it.
/// Ok(false) when it is no longer there (nothing changed). The file keeps its mode.
pub fn remove_appended(file: &Path, text: &str) -> std::io::Result<bool> {
    let _guard = WRITE.lock().unwrap_or_else(|p| p.into_inner());
    let Ok(current) = std::fs::read_to_string(file) else { return Ok(false) };
    if text.is_empty() {
        return Ok(false);
    }
    if current.ends_with(text) {
        let f = std::fs::OpenOptions::new().write(true).open(file)?;
        f.set_len((current.len() - text.len()) as u64)?;
        f.sync_all()?;
        return Ok(true);
    }
    let line = text.trim_start_matches('\n').trim_end_matches('\n');
    let lines: Vec<&str> = current.split_inclusive('\n').collect();
    let Some(i) = lines.iter().rposition(|l| l.trim_end_matches('\n') == line) else { return Ok(false) };
    let rest: String = lines.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, l)| *l).collect();
    let mut f = std::fs::OpenOptions::new().write(true).truncate(true).open(file)?;
    std::io::Write::write_all(&mut f, rest.as_bytes())?;
    f.sync_all()?;
    Ok(true)
}

/// Appends `name keytype base64` to a known_hosts file (created 0600 in a 0700 folder) and returns
/// exactly the text appended.
pub fn append_known(file: &Path, name: &str, key: &Key) -> std::io::Result<String> {
    use std::io::Write;
    let _guard = WRITE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(dir) = file.parent().filter(|d| !d.as_os_str().is_empty() && !d.exists()) {
        std::fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let needs_newline = std::fs::read(file).map(|b| !b.is_empty() && !b.ends_with(b"\n")).unwrap_or(false);
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(file)?;
    let line = format!("{}{name} {} {}\n", if needs_newline { "\n" } else { "" }, key.kind, key.b64);
    f.write_all(line.as_bytes())?;
    f.sync_all()?;
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ED: &str = "AAAAC3NzaC1lZDI1NTE5AAAAINmRIwqU4oNoVGY8B5mMfk2Zezbtc9jrxSnb16M093IB";
    const ED2: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIOk31VT1dIFh8ZVtF+9shsdW073T4kmNiLFCbYJs/Qsx";

    #[test]
    fn targets_are_parsed_as_the_core_takes_them() {
        assert_eq!(parse_target("nas"), Some(Target { user: None, host: "nas".into(), port: None }));
        assert_eq!(parse_target("rea@127.0.0.1:2222"), Some(Target { user: Some("rea".into()), host: "127.0.0.1".into(), port: Some(2222) }));
        assert_eq!(parse_target("me@[::1]:22"), Some(Target { user: Some("me".into()), host: "::1".into(), port: Some(22) }));
        assert_eq!(parse_target("fe80::1"), Some(Target { user: None, host: "fe80::1".into(), port: None }));
        // How a core lists a machine it added.
        assert_eq!(parse_target("ssh://rea@127.0.0.1:22313"), Some(Target { user: Some("rea".into()), host: "127.0.0.1".into(), port: Some(22313) }));
        assert_eq!(normalize_target("ssh://rea@127.0.0.1:22313").as_deref(), Some("rea@127.0.0.1:22313"));
        assert_eq!(normalize_target(" nas ").as_deref(), Some("nas"));
        assert_eq!(normalize_target("ssh://rea@host/x"), None, "no path");
        assert_eq!(normalize_target("sh -c x"), None);
        for bad in ["", "-oProxyCommand=x", "a b", "rea@-x", "@host", "h:0", "h:99999", "h:x", "rea@[::1", "a;b", "a@b@c:x"] {
            assert!(parse_target(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn ssh_g_output_gives_the_known_hosts_name_and_files() {
        let g = "user rea\nhostname 127.0.0.1\nport 2222\nstricthostkeychecking true\nuserknownhostsfile /t/known_hosts /t/known_hosts2\nglobalknownhostsfile /dev/null\n";
        let r = parse_g(g).unwrap();
        assert_eq!((r.known_name(), r.user_files[0].to_str(), r.checking_off()), ("[127.0.0.1]:2222".to_owned(), Some("/t/known_hosts"), false));
        let r = parse_g("hostname nas.lan\nport 22\nstricthostkeychecking false\n").unwrap();
        assert_eq!((r.known_name(), r.checking_off(), r.strict.as_str()), ("nas.lan".to_owned(), true, "false"));
        let r = parse_g("hostname nas.lan\nport 2200\nhostkeyalias nas\n").unwrap();
        assert_eq!(r.known_name(), "nas");
        assert!(parse_g("hostname -oX\nport 22\n").is_none(), "an option as host name");
        assert!(parse_g("hostname a\n").is_none(), "no port");
    }

    #[test]
    fn keyscan_and_known_hosts_lines_give_fingerprints_and_trust() {
        let scan = format!("# 127.0.0.1:2222 SSH-2.0-OpenSSH_9.6\n[127.0.0.1]:2222 ssh-ed25519 {ED}\n[127.0.0.1]:2222 ssh-ed25519 {ED}\n[127.0.0.1]:2222 bogus AAAA\n");
        let keys = parse_keyscan(&scan);
        assert_eq!(keys.len(), 1, "one per type; unknown types dropped");
        assert_eq!(keys[0].fingerprint, fingerprint(&{
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.decode(ED).unwrap()
        }));
        assert!(rea_protocol::wire_sync::is_ssh_fingerprint(&keys[0].fingerprint));
        assert_eq!(preferred(&keys).unwrap().kind, "ssh-ed25519");
        let found = format!("# Host [127.0.0.1]:2222 found: line 1 \n|1|HmeK6Zd8hjUxBs0qxJFOSwHrrCM=|FrtRJbmmaYFOYE9hw5Mt646vyOs= ssh-ed25519 {ED}\n");
        let known = parse_known(&found);
        assert_eq!(known.len(), 1);
        assert_eq!(trust_of(&keys, &known), HostKeyTrust::Trusted);
        assert_eq!(trust_of(&keys, &[]), HostKeyTrust::Unknown);
        let other = parse_known(&format!("[127.0.0.1]:2222 ssh-ed25519 {ED2}\n"));
        assert_eq!(other.len(), 1);
        assert_eq!(trust_of(&keys, &other), HostKeyTrust::Changed, "another key for the name");
        let revoked = parse_known(&format!("@revoked [127.0.0.1]:2222 ssh-ed25519 {ED}\n"));
        assert_eq!(trust_of(&keys, &revoked), HostKeyTrust::Changed, "a revoked key is never trusted");
        let ca = parse_known(&format!("@cert-authority *.lan ssh-ed25519 {ED}\n"));
        assert_eq!(trust_of(&keys, &ca), HostKeyTrust::Unknown, "a CA line is not a host key");
    }

    /// S13 review (finding 2): a machine offering a new ed25519 key and an ecdsa key known_hosts
    /// trusts. ssh connects with the trusted ecdsa key (it puts known algorithms first), so that is
    /// the key shown as trusted, and the one a confirmation must name; the better-ranked new
    /// ed25519 key is refused (`fingerprint_mismatch` naming the ecdsa key), nothing to write.
    /// Without known keys the best-ranked key is shown and written once confirmed; a changed name
    /// stays refused whatever is confirmed.
    #[test]
    fn the_key_shown_and_confirmed_is_the_one_ssh_uses() {
        const EC: &str = "AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBDY3b2wy";
        let scan = format!("[nas]:2222 ssh-ed25519 {ED}\n[nas]:2222 ecdsa-sha2-nistp256 {EC}\n");
        let keys = parse_keyscan(&scan);
        assert_eq!(keys.len(), 2);
        let (ed, ec) = (keys[0].clone(), keys[1].clone());
        assert_eq!(preferred(&keys).unwrap().kind, "ssh-ed25519");
        let known = parse_known(&format!("[nas]:2222 ecdsa-sha2-nistp256 {EC}\n"));
        let trust = trust_of(&keys, &known);
        assert_eq!(trust, HostKeyTrust::Trusted);
        assert_eq!(shown_key(&keys, &known, trust), Some(&ec), "the trusted ecdsa key, not the new ed25519 one");
        assert_eq!(check_confirmed(&keys, &known, &ec.fingerprint), Ok(None), "trusted: nothing written");
        assert_eq!(check_confirmed(&keys, &known, &ed.fingerprint), Err(HostKeyError::Mismatch { seen: ec.fingerprint.clone() }));
        // Both trusted: the better-ranked one.
        let both = parse_known(&format!("[nas]:2222 ecdsa-sha2-nistp256 {EC}\n[nas]:2222 ssh-ed25519 {ED}\n"));
        assert_eq!(shown_key(&keys, &both, trust_of(&keys, &both)), Some(&ed));
        // Nothing known: the best-ranked key, written once confirmed; another offered key is not it.
        assert_eq!(shown_key(&keys, &[], HostKeyTrust::Unknown), Some(&ed));
        assert_eq!(check_confirmed(&keys, &[], &ed.fingerprint), Ok(Some(ed.clone())));
        assert_eq!(check_confirmed(&keys, &[], &ec.fingerprint), Err(HostKeyError::Mismatch { seen: ed.fingerprint.clone() }));
        // Another key known for the name: refused whatever was confirmed.
        let other = parse_known(&format!("[nas]:2222 ssh-ed25519 {ED2}\n"));
        assert!(matches!(check_confirmed(&keys, &other, &ed.fingerprint), Err(HostKeyError::Changed { seen, .. }) if seen == ed.fingerprint));
    }

    /// S13 review round 2 (finding 8): what `preview` shows and what `confirm` then accepts, after
    /// their programs ran, for a machine offering a new ed25519 key and an ecdsa key known_hosts
    /// trusts: the preview shows the trusted ecdsa key as trusted (not the better-ranked new one),
    /// and exactly that fingerprint passes the confirmation with nothing to write; the ed25519 one
    /// is a mismatch naming the ecdsa key. With nothing known, the preview's key is the one that
    /// is written, to the first UserKnownHostsFile. Checking off refuses whatever is confirmed.
    #[test]
    fn the_preview_shows_the_key_the_confirmation_takes() {
        const EC: &str = "AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBDY3b2wy";
        let r = parse_g("hostname nas\nport 2222\nstricthostkeychecking true\nuserknownhostsfile /t/kh /t/kh2\nglobalknownhostsfile /dev/null\n").unwrap();
        let keys = parse_keyscan(&format!("[nas]:2222 ssh-ed25519 {ED}\n[nas]:2222 ecdsa-sha2-nistp256 {EC}\n"));
        let (ed, ec) = (keys[0].clone(), keys[1].clone());
        let known = parse_known(&format!("[nas]:2222 ecdsa-sha2-nistp256 {EC}\n"));
        let p = preview_of("rea@nas:2222", &r, &keys, &known).unwrap();
        assert_eq!((p.key_type.as_str(), p.fingerprint.as_str(), p.trust), ("ecdsa-sha2-nistp256", ec.fingerprint.as_str(), HostKeyTrust::Trusted), "{p:?}");
        assert_eq!((p.known_as.as_str(), p.keys.len(), p.known.len()), ("[nas]:2222", 2, 1));
        assert_eq!(confirm_plan(&r, &keys, &known, &p.fingerprint), Ok(None), "the shown key is accepted, nothing to write");
        assert_eq!(confirm_plan(&r, &keys, &known, &ed.fingerprint), Err(HostKeyError::Mismatch { seen: ec.fingerprint.clone() }));
        assert_eq!(still_trusted(&p), Ok(()), "a rebind may go on");
        // Nothing known: the best-ranked key is shown, and it is the one appended.
        let p = preview_of("rea@nas:2222", &r, &keys, &[]).unwrap();
        assert_eq!((p.fingerprint.as_str(), p.trust), (ed.fingerprint.as_str(), HostKeyTrust::Unknown));
        assert_eq!(confirm_plan(&r, &keys, &[], &p.fingerprint), Ok(Some((PathBuf::from("/t/kh"), "[nas]:2222".to_owned(), ed.clone()))));
        assert_eq!(still_trusted(&p), Err(HostKeyError::NotTrusted { seen: ed.fingerprint.clone() }), "a rebind never adds a key");
        // Another key known: changed, refused by the add and by a rebind.
        let other = parse_known(&format!("[nas]:2222 ssh-ed25519 {ED2}\n"));
        let p = preview_of("rea@nas:2222", &r, &keys, &other).unwrap();
        assert_eq!(p.trust, HostKeyTrust::Changed);
        assert!(matches!(confirm_plan(&r, &keys, &other, &p.fingerprint), Err(HostKeyError::Changed { .. })));
        let e = still_trusted(&p).unwrap_err();
        assert_eq!((e.status(), e.code()), (axum::http::StatusCode::CONFLICT, "host_key_changed"));
        // Checking off: refused, even for a trusted key.
        let off = parse_g("hostname nas\nport 2222\nstricthostkeychecking false\nuserknownhostsfile /t/kh\n").unwrap();
        assert_eq!(confirm_plan(&off, &keys, &known, &ec.fingerprint), Err(HostKeyError::CheckingOff("false".into())));
        let p = preview_of("rea@nas:2222", &off, &keys, &known).unwrap();
        assert_eq!(still_trusted(&p).unwrap_err().code(), "host_key_checking_off");
        assert!(preview_of("x", &r, &[], &[]).is_none());
    }

    /// S13 review round 2 (finding 5): a line an add appended is taken back exactly (the file is
    /// byte for byte as before, its mode kept); with a line appended after it, only its own line
    /// goes; gone already: nothing changes.
    #[test]
    fn an_appended_line_is_taken_back_exactly() {
        let dir = crate::db::tests::temp("hostkey-takeback").join("ssh");
        let file = dir.join("known_hosts");
        let key = key_of("ssh-ed25519", ED).unwrap();
        let key2 = key_of("ssh-ed25519", ED2).unwrap();
        // An empty file, then one without a final newline.
        let t = append_known(&file, "[127.0.0.1]:2222", &key).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), t);
        assert!(remove_appended(&file, &t).unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), b"", "empty again");
        std::fs::write(&file, "other ssh-ed25519 AAAA").unwrap();
        let t = append_known(&file, "nas", &key).unwrap();
        assert!(t.starts_with('\n'));
        assert!(remove_appended(&file, &t).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "other ssh-ed25519 AAAA", "byte for byte");
        // Another line appended after it: only this line goes.
        std::fs::write(&file, "").unwrap();
        let t = append_known(&file, "nas", &key).unwrap();
        append_known(&file, "box", &key2).unwrap();
        assert!(remove_appended(&file, &t).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("box ssh-ed25519 {ED2}\n"));
        assert!(!remove_appended(&file, &t).unwrap(), "gone already: nothing changes");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("box ssh-ed25519 {ED2}\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn the_fingerprint_is_openssh_s() {
        use base64::Engine;
        // `ssh-keygen -lf` of this key printed this fingerprint (scratch probe, S13).
        let blob = base64::engine::general_purpose::STANDARD.decode(ED).unwrap();
        assert_eq!(fingerprint(&blob), "SHA256:FsVT/wXdkTDnosKVBCs/A8NrGGKRnxkiSTM688/RPIk");
        let blob = base64::engine::general_purpose::STANDARD.decode(ED2).unwrap();
        assert_eq!(fingerprint(&blob), "SHA256:NIOG5/RC/oATynQz0KrmdEyjezpFi0VQTJ66Ichu+2o");
    }

    #[test]
    fn known_hosts_lines_are_appended_with_private_modes() {
        let dir = crate::db::tests::temp("hostkey-append").join("ssh");
        let file = dir.join("known_hosts");
        let key = key_of("ssh-ed25519", ED).unwrap();
        append_known(&file, "[127.0.0.1]:2222", &key).unwrap();
        std::fs::write(&file, std::fs::read_to_string(&file).unwrap().trim_end()).unwrap();
        append_known(&file, "nas", &key).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, format!("[127.0.0.1]:2222 ssh-ed25519 {ED}\nnas ssh-ed25519 {ED}\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
