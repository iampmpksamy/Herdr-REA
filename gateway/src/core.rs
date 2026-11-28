//! herdr-core through `hc connect` (the same transport as the desktop app, src/hc.rs): a private
//! child process speaking framed JSON-RPC on channel 0 and raw terminal streams on the others.
//! No socket or port of the core is ever exposed. Frames: channel u32 LE, kind u8, len u32 LE.

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc, oneshot};

pub const DATA: u8 = 0;
pub const CREDIT: u8 = 1;
pub const CLOSE: u8 = 2;
pub const RESIZE: u8 = 3;
const HEADER: usize = 9;
/// The largest frame accepted from the core (its streams send far smaller ones).
const MAX_FRAME: usize = 16 * 1024 * 1024;
/// Frames kept for a stream whose attach reply has not arrived yet.
const EARLY_DEPTH: usize = 1024;
/// The core API generation this gateway speaks (src/hc.rs GENERATION).
pub const GENERATION: u64 = 1;
/// Methods the gateway calls; a core without them is refused at start.
pub const USES: &[&str] = &["terminal.run", "terminal.list", "terminal.attach", "terminal.kill", "machine.list", "machine.exec", "server.status"];

#[derive(Debug)]
pub enum Stream {
    Data(Vec<u8>),
    /// The core ended the stream (the program exited, or the terminal was removed).
    Closed(Value),
    /// The connection to the core dropped; the program most likely still runs.
    Lost,
}

#[derive(Default)]
struct Routes {
    replies: HashMap<u64, oneshot::Sender<Result<Value, Value>>>,
    streams: HashMap<u32, mpsc::UnboundedSender<Stream>>,
    early: HashMap<u32, Vec<Stream>>,
}

pub struct Core {
    pub hello: Value,
    writer: mpsc::Sender<Vec<u8>>,
    routes: Arc<std::sync::Mutex<Routes>>,
    next_id: AtomicU64,
    alive: Arc<AtomicBool>,
    _child: Mutex<Child>,
}

fn encode(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.extend_from_slice(&channel.to_le_bytes());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn semver(v: &str) -> (u64, u64, u64) {
    let mut p = v.trim().trim_start_matches("hc ").split(['.', '-']).map(|n| n.parse::<u64>().unwrap_or(0));
    (p.next().unwrap_or(0), p.next().unwrap_or(0), p.next().unwrap_or(0))
}

/// Capability negotiation: refuse a core of another generation, older than the desktop app's
/// minimum (distribution/core-version), or missing a method the gateway calls.
pub fn check_hello(hello: &Value) -> Result<()> {
    let generation = hello.get("generation").and_then(Value::as_u64).unwrap_or(0);
    if generation != GENERATION {
        bail!("herdr-core speaks API generation {generation}; this gateway speaks {GENERATION}");
    }
    let min = include_str!("../../distribution/core-version").trim();
    let have = hello.get("version").and_then(Value::as_str).unwrap_or("0.0.0");
    if semver(have) < semver(min) {
        bail!("herdr-core {have} is older than {min}");
    }
    let methods: Vec<&str> = hello.get("methods").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let missing: Vec<&str> = USES.iter().copied().filter(|m| !methods.contains(m)).collect();
    if !missing.is_empty() {
        bail!("herdr-core lacks {}", missing.join(", "));
    }
    Ok(())
}

impl Core {
    pub async fn connect(hc: &Path, session: &str) -> Result<Arc<Core>> {
        let mut child = Command::new(hc)
            .arg("connect")
            .env("HC_SESSION", session)
            // Never inherit a terminal identity from whoever started the gateway.
            .env_remove("HC_TERMINAL_ID")
            .env_remove("HC_SOCKET")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("cannot run `{} connect`", hc.display()))?;
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut stderr = child.stderr.take().unwrap();
        tokio::spawn(async move {
            // Keep the core's stderr out of the gateway's own log content (it may name paths).
            let mut sink = [0u8; 4096];
            while matches!(stderr.read(&mut sink).await, Ok(n) if n > 0) {}
        });
        stdin.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"hello\",\"params\":{\"framed\":true}}\n").await?;
        let mut line = String::new();
        tokio::time::timeout(Duration::from_secs(15), reader.read_line(&mut line)).await.context("no hello from the core")??;
        let reply: Value = serde_json::from_str(&line).context("bad hello reply")?;
        if let Some(e) = reply.get("error") {
            bail!("core refused hello: {e}");
        }
        let hello = reply.get("result").cloned().unwrap_or(Value::Null);
        check_hello(&hello)?;

        let (writer, mut frames) = mpsc::channel::<Vec<u8>>(1024);
        tokio::spawn(async move {
            while let Some(frame) = frames.recv().await {
                if stdin.write_all(&frame).await.is_err() {
                    break;
                }
            }
        });
        let routes = Arc::new(std::sync::Mutex::new(Routes::default()));
        let alive = Arc::new(AtomicBool::new(true));
        let (r2, a2) = (routes.clone(), alive.clone());
        tokio::spawn(async move {
            let mut h = [0u8; HEADER];
            loop {
                if reader.read_exact(&mut h).await.is_err() {
                    break;
                }
                let channel = u32::from_le_bytes(h[0..4].try_into().unwrap());
                let len = u32::from_le_bytes(h[5..9].try_into().unwrap()) as usize;
                if len > MAX_FRAME {
                    break;
                }
                let mut payload = vec![0; len];
                if reader.read_exact(&mut payload).await.is_err() {
                    break;
                }
                let mut r = r2.lock().unwrap();
                if channel == 0 {
                    let Ok(msg) = serde_json::from_slice::<Value>(&payload) else { continue };
                    if let Some(id) = msg.get("id").and_then(Value::as_u64)
                        && let Some(tx) = r.replies.remove(&id)
                    {
                        let _ = tx.send(match msg.get("error") {
                            Some(e) => Err(e.clone()),
                            None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                        });
                    }
                    continue;
                }
                let item = match h[4] {
                    DATA => Stream::Data(payload),
                    CLOSE => Stream::Closed(serde_json::from_slice(&payload).unwrap_or(Value::Null)),
                    _ => continue,
                };
                let closing = matches!(item, Stream::Closed(_));
                match r.streams.get(&channel) {
                    // Never dropped: credit-based flow control bounds the queue in bytes, because
                    // the gateway credits the core only for what it delivered to the browser.
                    Some(tx) => {
                        let _ = tx.send(item);
                    }
                    None => {
                        let early = r.early.entry(channel).or_default();
                        if early.len() < EARLY_DEPTH {
                            early.push(item);
                        }
                    }
                }
                if closing {
                    r.streams.remove(&channel);
                }
            }
            a2.store(false, Ordering::SeqCst);
            let mut r = r2.lock().unwrap();
            for (_, tx) in r.streams.drain() {
                let _ = tx.send(Stream::Lost);
            }
            for (_, tx) in r.replies.drain() {
                let _ = tx.send(Err(json!({"message": "lost the core"})));
            }
        });
        Ok(Arc::new(Core { hello, writer, routes, next_id: AtomicU64::new(1), alive, _child: Mutex::new(child) }))
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub async fn send(&self, channel: u32, kind: u8, payload: &[u8]) {
        let _ = self.writer.send(encode(channel, kind, payload)).await;
    }

    pub async fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        if !self.alive() {
            bail!("{method}: lost the core");
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.routes.lock().unwrap().replies.insert(id, tx);
        let req = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send(0, DATA, req.to_string().as_bytes()).await;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(e))) => Err(CoreError(e).into()),
            Ok(Err(_)) => Err(anyhow!("{method}: lost the core")),
            Err(_) => {
                self.routes.lock().unwrap().replies.remove(&id);
                Err(anyhow!("{method}: no reply from the core"))
            }
        }
    }

    /// Opens a stream to a terminal. `observe`: watch only (the core refuses input and resize).
    pub async fn attach(&self, terminal: &str, cols: u16, rows: u16, observe: bool, history: u32, resumed: bool) -> Result<(u32, mpsc::UnboundedReceiver<Stream>, Value)> {
        let result = self
            .call(
                "terminal.attach",
                json!({"terminal": terminal, "cols": cols, "rows": rows, "history": history, "observe": observe, "resumed": resumed,
                       "display": {"client": "herdr-rea-web"}}),
                Duration::from_secs(15),
            )
            .await?;
        let channel = result["channel"].as_u64().ok_or_else(|| anyhow!("attach returned no channel"))? as u32;
        let (tx, rx) = mpsc::unbounded_channel();
        {
            let mut r = self.routes.lock().unwrap();
            for item in r.early.remove(&channel).unwrap_or_default() {
                let _ = tx.send(item);
            }
            r.streams.insert(channel, tx);
        }
        Ok((channel, rx, result["terminal"].clone()))
    }

    pub async fn input(&self, channel: u32, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.send(channel, DATA, bytes).await;
        }
    }

    pub async fn credit(&self, channel: u32, n: usize) {
        self.send(channel, CREDIT, &(n as u32).to_le_bytes()).await;
    }

    pub async fn resize(&self, channel: u32, cols: u16, rows: u16) {
        let mut p = cols.to_le_bytes().to_vec();
        p.extend(rows.to_le_bytes());
        self.send(channel, RESIZE, &p).await;
    }

    /// Detaches this viewer; the program keeps running.
    pub async fn detach(&self, channel: u32) {
        self.routes.lock().unwrap().streams.remove(&channel);
        self.send(channel, CLOSE, &[]).await;
    }
}

#[derive(Debug)]
pub struct CoreError(pub Value);
impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.get("message").and_then(Value::as_str).unwrap_or("core call failed"))
    }
}
impl std::error::Error for CoreError {}

/// The gateway's one connection to its core, reconnected on demand after a loss.
pub struct CoreHandle {
    hc: std::path::PathBuf,
    session: String,
    current: Mutex<Option<Arc<Core>>>,
}

impl CoreHandle {
    pub fn new(hc: std::path::PathBuf, session: String) -> Self {
        CoreHandle { hc, session, current: Mutex::new(None) }
    }

    pub async fn get(&self) -> Result<Arc<Core>> {
        let mut cur = self.current.lock().await;
        if let Some(c) = cur.as_ref()
            && c.alive()
        {
            return Ok(c.clone());
        }
        let c = Core::connect(&self.hc, &self.session).await?;
        *cur = Some(c.clone());
        Ok(c)
    }

    /// Without connecting: whether a live connection exists now.
    pub async fn connected(&self) -> Option<Arc<Core>> {
        self.current.lock().await.as_ref().filter(|c| c.alive()).cloned()
    }

    pub fn session(&self) -> &str {
        &self.session
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(generation: u64, version: &str, methods: &[&str]) -> Value {
        json!({"generation": generation, "version": version, "methods": methods})
    }

    #[test]
    fn capability_negotiation_refuses_other_generations_old_cores_and_missing_methods() {
        assert!(check_hello(&hello(1, "0.1.22", USES)).is_ok());
        assert!(check_hello(&hello(2, "0.1.22", USES)).is_err());
        assert!(check_hello(&hello(1, "0.1.2", USES)).is_err());
        assert!(check_hello(&hello(1, "0.1.22", &USES[1..])).is_err());
    }

    #[test]
    fn frames_match_the_desktop_encoding() {
        assert_eq!(encode(7, RESIZE, &[1, 2]), vec![7, 0, 0, 0, 3, 2, 0, 0, 0, 1, 2]);
    }
}
