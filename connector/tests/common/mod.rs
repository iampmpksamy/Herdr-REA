//! Test harness: a recording fake core and a scripted in-process Hub (plain ws on 127.0.0.1,
//! through the connector's real dial, authentication and session code).
#![allow(dead_code)]

use futures_util::{SinkExt, StreamExt};
use herdr_rea_connector::audit::Audit;
use herdr_rea_connector::core_link::{CoreApi, CoreConnector, CoreMethod, EventSource};
use herdr_rea_connector::keystore::{Keys, Slot};
use herdr_rea_connector::link::Control;
use herdr_rea_connector::paths::{self, Home};
use herdr_rea_connector::state::DeviceFile;
use herdr_rea_connector::status::{State, Status, StatusWriter};
use rea_protocol::auth::{self, KeyPair};
use rea_protocol::hc::{AttachOpts, Attached, CoreError, EventItem, Stream};
use rea_protocol::ids::{self, IdKind};
use rea_protocol::wire_connector::{AuthChallenge, ConnectorMsg, HubMsg, KeyStore, LinkLimits, LocalPolicy, Request, Response, Welcome, ClientRef, CoreLine};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request as HsRequest, Response as HsResponse};

pub const CORE_ID: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";

// ---- the recording fake core -----------------------------------------------------------------

#[derive(Default)]
pub struct FakeState {
    pub terminals: BTreeMap<String, Value>,
    pub docs: BTreeMap<String, (Value, u64)>,
    pub next: u32,
}

pub struct FakeCore {
    pub hello: Value,
    pub state: Mutex<FakeState>,
    pub calls: Mutex<Vec<(String, Value)>>,
    pub events: Mutex<Option<mpsc::UnboundedSender<EventItem>>>,
    pub alive: AtomicBool,
    /// The next doc.set of herdr-app meets another writer first (a CAS conflict).
    pub race_next_set: AtomicU32,
    /// The next doc.set calls of rea.control meet another writer first (CAS conflicts).
    pub race_control_sets: AtomicU32,
    /// Every doc.set takes this long (ms) before it is applied.
    pub slow_set_ms: AtomicU64,
    /// Attached viewers: channel → the core side of its stream.
    pub streams: Mutex<BTreeMap<u32, mpsc::UnboundedSender<Stream>>>,
    /// Credits the connector gave each channel, in order.
    pub credits: Mutex<Vec<(u32, usize)>>,
    /// Channels the connector detached.
    pub detached: Mutex<Vec<u32>>,
    /// Input the connector wrote, by channel, in order.
    pub inputs: Mutex<Vec<(u32, Vec<u8>)>>,
    /// RESIZE frames the connector sent.
    pub resizes: Mutex<Vec<(u32, u16, u16)>>,
    /// terminal.get calls to hold until the test releases them ([`FakeCore::pause_get`]; one per
    /// address at a time).
    pub pause_get: Mutex<Vec<PauseGet>>,
    /// The time limit each terminal.get was called with, in order (the fake answers regardless).
    pub get_timeouts: Mutex<Vec<Duration>>,
}

/// The terminal.get of `address` after `skip` more of them waits: `reached` is notified when it
/// arrives, and it goes on (reading the state as it is then) once `release` is notified.
pub struct PauseGet {
    pub address: String,
    pub skip: usize,
    pub reached: Arc<tokio::sync::Notify>,
    pub release: Arc<tokio::sync::Notify>,
}

fn core_error(kind: &str, msg: &str) -> anyhow::Error {
    CoreError(json!({"code": -32000, "message": msg, "data": {"kind": kind}})).into()
}

impl FakeCore {
    pub fn new() -> Arc<FakeCore> {
        let methods: Vec<&str> = rea_protocol::wire_connector::CONNECTOR_CORE_USES.to_vec();
        Arc::new(FakeCore {
            hello: json!({"version": "0.1.22", "generation": 1, "core": {"id": CORE_ID, "name": "desk\u{202E}top"}, "framed": true, "methods": methods, "features": ["framed", "attach", "events"]}),
            state: Mutex::new(FakeState::default()),
            calls: Mutex::new(Vec::new()),
            events: Mutex::new(None),
            alive: AtomicBool::new(true),
            race_next_set: AtomicU32::new(0),
            race_control_sets: AtomicU32::new(0),
            slow_set_ms: AtomicU64::new(0),
            streams: Mutex::new(BTreeMap::new()),
            credits: Mutex::new(Vec::new()),
            detached: Mutex::new(Vec::new()),
            inputs: Mutex::new(Vec::new()),
            resizes: Mutex::new(Vec::new()),
            pause_get: Mutex::new(Vec::new()),
            get_timeouts: Mutex::new(Vec::new()),
        })
    }

    /// Holds the terminal.get of `address` after `skip` more (a way to land a change between an
    /// op's checks); returns (reached, release). Another address can be held at the same time.
    pub fn pause_get(&self, address: &str, skip: usize) -> (Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>) {
        let (reached, release) = (Arc::new(tokio::sync::Notify::new()), Arc::new(tokio::sync::Notify::new()));
        let mut held = self.pause_get.lock().unwrap();
        held.retain(|p| p.address != address);
        held.push(PauseGet { address: address.into(), skip, reached: reached.clone(), release: release.clone() });
        (reached, release)
    }

    pub fn add_terminal(&self, address: &str, labels: Value) {
        let mut s = self.state.lock().unwrap();
        s.terminals.insert(address.into(), json!({"address": address, "name": null, "state": "live", "pid": 4242, "created_ms": 1, "cwd": "/home/u", "title": "sh", "argv": ["sh"],
            "foreground": {"pid": 4242, "name": "sh", "argv": ["sh", "secret-arg"], "cwd": "/home/u"}, "status": {"state": "blocked", "kind": "permission", "app": "claude", "msg": "Run rm?", "title": "x"},
            "status_ms": 777, "turn": 3, "reported": true, "keep": true, "cols": 80, "rows": 24, "labels": labels}));
    }

    pub fn set_doc(&self, name: &str, value: Value) {
        let mut s = self.state.lock().unwrap();
        let v = s.docs.get(name).map(|d| d.1).unwrap_or(0) + 1;
        s.docs.insert(name.into(), (value, v));
    }

    pub fn doc(&self, name: &str) -> (Value, u64) {
        self.state.lock().unwrap().docs.get(name).cloned().unwrap_or((Value::Null, 0))
    }

    pub fn calls(&self) -> Vec<(String, Value)> {
        self.calls.lock().unwrap().clone()
    }

    pub fn call_count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }

    /// The core methods called since call `n`, every one of them. A test that takes `n` right
    /// after going online waits for [`Env::arbiter_settled`] first (S12 review round 2).
    pub fn methods_since(&self, n: usize) -> Vec<String> {
        self.calls.lock().unwrap()[n..].iter().map(|(m, _)| m.clone()).collect()
    }

    /// How many times `rea.control` was read (doc.get).
    pub fn control_reads(&self) -> usize {
        self.calls.lock().unwrap().iter().filter(|(m, p)| m == "doc.get" && p["name"] == "rea.control").count()
    }

    /// Pushes one core event line to the subscriber.
    pub fn event(&self, params: Value) {
        if let Some(tx) = self.events.lock().unwrap().as_ref() {
            let _ = tx.send(EventItem::Line(CoreLine::Event(params)));
        }
    }

    pub fn subscribed(&self) -> bool {
        self.events.lock().unwrap().is_some()
    }

    fn emulate(&self, method: &str, p: &Value) -> anyhow::Result<Value> {
        let mut s = self.state.lock().unwrap();
        let term = p.get("terminal").and_then(Value::as_str).unwrap_or("").to_owned();
        match method {
            "terminal.list" => {
                let want: Option<(String, String)> = p.get("labels").and_then(Value::as_object).and_then(|m| m.iter().next()).map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_owned()));
                let list: Vec<Value> = s.terminals.values().filter(|t| t["state"] == "live").filter(|t| want.as_ref().is_none_or(|(k, v)| t["labels"][k] == json!(v))).cloned().collect();
                Ok(json!({"terminals": list, "hidden_finished": 0, "machines": []}))
            }
            "terminal.get" => s.terminals.get(&term).cloned().ok_or_else(|| core_error("not_found", "no such terminal")),
            "terminal.kill" => {
                let t = s.terminals.get_mut(&term).ok_or_else(|| core_error("not_found", "no such terminal"))?;
                t["state"] = json!("finished");
                Ok(t.clone())
            }
            "terminal.label" => {
                let t = s.terminals.get_mut(&term).ok_or_else(|| core_error("not_found", "no such terminal"))?;
                for (k, v) in p["labels"].as_object().unwrap() {
                    if v == "" {
                        t["labels"].as_object_mut().unwrap().remove(k);
                    } else {
                        t["labels"][k] = v.clone();
                    }
                }
                Ok(t.clone())
            }
            "terminal.keep" => {
                let t = s.terminals.get_mut(&term).ok_or_else(|| core_error("not_found", "no such terminal"))?;
                t["keep"] = p["keep"].clone();
                Ok(t.clone())
            }
            "terminal.read" => Ok(json!({"text": "line1\u{1b}]52;c;eA==\u{7}\nline2\r\n", "complete": true, "how": "screen"})),
            "terminal.run" => {
                s.next += 1;
                let address = format!("t{}", s.next + 1);
                let rec = json!({"address": address, "state": "live", "pid": 5000 + s.next, "created_ms": 99, "cwd": p["cwd"], "title": "", "argv": p["argv"], "keep": true,
                    "cols": p["size"]["cols"], "rows": p["size"]["rows"], "labels": p["labels"], "turn": 0, "reported": false});
                s.terminals.insert(address, rec.clone());
                Ok(rec)
            }
            "doc.get" => {
                let name = p["name"].as_str().unwrap_or("");
                let (value, version) = s.docs.get(name).cloned().unwrap_or((Value::Null, 0));
                Ok(json!({"value": value, "version": version}))
            }
            "doc.set" => {
                let name = p["name"].as_str().unwrap_or("").to_owned();
                if self.race_next_set.load(Ordering::SeqCst) > 0 && name == "herdr-app" {
                    self.race_next_set.fetch_sub(1, Ordering::SeqCst);
                    // Another writer lands first: same value, newer version.
                    let e = s.docs.entry(name.clone()).or_insert((Value::Null, 0));
                    e.1 += 1;
                }
                if name == "rea.control" && self.race_control_sets.load(Ordering::SeqCst) > 0 {
                    self.race_control_sets.fetch_sub(1, Ordering::SeqCst);
                    let e = s.docs.entry(name.clone()).or_insert((Value::Null, 0));
                    e.1 += 1;
                }
                let cur = s.docs.get(&name).map(|d| d.1).unwrap_or(0);
                if p["version"].as_u64() != Some(cur) {
                    return Err(core_error("conflict", "the document changed"));
                }
                s.docs.insert(name, (p["value"].clone(), cur + 1));
                Ok(json!({"version": cur + 1}))
            }
            "machine.list" => Ok(json!({"machines": [{"name": "nas\u{1b}[2J", "id": "aabbccddeeff00112233445566778899", "host": "nas", "target": "u@nas", "version": "0.1.22"}]})),
            other => Err(core_error("unknown_method", other)),
        }
    }
}

pub struct FakeEvents(mpsc::UnboundedReceiver<EventItem>);

impl EventSource for FakeEvents {
    async fn next(&mut self) -> Option<EventItem> {
        self.0.recv().await
    }
}

impl CoreApi for FakeCore {
    type Events = FakeEvents;

    fn hello(&self) -> &Value {
        &self.hello
    }

    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    async fn call_raw(&self, method: CoreMethod, params: Value, timeout: Duration) -> anyhow::Result<Value> {
        let hold = if method == CoreMethod::TerminalGet {
            self.get_timeouts.lock().unwrap().push(timeout);
            let mut held = self.pause_get.lock().unwrap();
            match held.iter().position(|pg| params["terminal"] == pg.address.as_str()) {
                Some(i) if held[i].skip > 0 => {
                    held[i].skip -= 1;
                    None
                }
                Some(i) => {
                    let pg = held.remove(i);
                    Some((pg.reached, pg.release))
                }
                None => None,
            }
        } else {
            None
        };
        if let Some((reached, release)) = hold {
            reached.notify_one();
            release.notified().await;
        }
        let slow = self.slow_set_ms.load(Ordering::SeqCst);
        if method == CoreMethod::DocSet && slow > 0 {
            tokio::time::sleep(Duration::from_millis(slow)).await;
        }
        self.calls.lock().unwrap().push((method.as_str().to_owned(), params.clone()));
        self.emulate(method.as_str(), &params)
    }

    async fn subscribe(&self) -> anyhow::Result<(FakeEvents, Value)> {
        let (tx, rx) = mpsc::unbounded_channel();
        *self.events.lock().unwrap() = Some(tx);
        Ok((FakeEvents(rx), json!({"seq": 0, "terminals": []})))
    }

    async fn attach(&self, terminal: &str, cols: u16, rows: u16, opts: AttachOpts) -> anyhow::Result<Attached> {
        let params = rea_protocol::hc::attach_params(terminal, cols, rows, opts);
        self.calls.lock().unwrap().push(("terminal.attach".into(), params));
        let rec = self.state.lock().unwrap().terminals.get(terminal).cloned().ok_or_else(|| core_error("not_found", "no such terminal"))?;
        let (tx, rx) = mpsc::unbounded_channel();
        let mut streams = self.streams.lock().unwrap();
        let channel = 100 + streams.len() as u32;
        streams.insert(channel, tx);
        Ok(Attached { channel, stream: rx, result: json!({"channel": channel, "terminal": {"cols": rec["cols"], "rows": rec["rows"]}, "resize_notifications": true}) })
    }

    async fn credit(&self, channel: u32, n: usize) {
        self.credits.lock().unwrap().push((channel, n));
    }

    async fn detach(&self, channel: u32) {
        self.detached.lock().unwrap().push(channel);
    }

    async fn input(&self, channel: u32, bytes: &[u8]) {
        self.inputs.lock().unwrap().push((channel, bytes.to_vec()));
    }

    async fn resize(&self, channel: u32, cols: u16, rows: u16) {
        self.resizes.lock().unwrap().push((channel, cols, rows));
    }
}

impl FakeCore {
    /// Output (or a RESIZE, or the end) on an attached channel, from the core's side.
    pub fn stream(&self, channel: u32, item: Stream) {
        if let Some(tx) = self.streams.lock().unwrap().get(&channel) {
            let _ = tx.send(item);
        }
    }

    /// Bytes credited to `channel` so far.
    pub fn credited(&self, channel: u32) -> usize {
        self.credits.lock().unwrap().iter().filter(|(c, _)| *c == channel).map(|(_, n)| n).sum()
    }
}

pub struct FakeConnector(pub Arc<FakeCore>);

impl CoreConnector for FakeConnector {
    type Core = FakeCore;
    async fn connect(&self) -> anyhow::Result<Arc<FakeCore>> {
        Ok(self.0.clone())
    }
}

// ---- the scripted Hub ---------------------------------------------------------------------------

pub struct FakeHub {
    pub listener: TcpListener,
    pub port: u16,
    pub key: KeyPair,
    pub hub_id: String,
    pub machine_id: String,
    pub device_id: String,
}

impl FakeHub {
    pub async fn new() -> FakeHub {
        FakeHub::on(TcpListener::bind("127.0.0.1:0").await.unwrap())
    }

    /// A Hub whose sockets have a small, fixed receive buffer (no autotuning): when it stops
    /// reading, the connector's writes block after a few MB.
    pub async fn with_rcvbuf(bytes: u32) -> FakeHub {
        let sock = tokio::net::TcpSocket::new_v4().unwrap();
        sock.set_recv_buffer_size(bytes).unwrap();
        sock.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        FakeHub::on(sock.listen(16).unwrap())
    }

    fn on(listener: TcpListener) -> FakeHub {
        let port = listener.local_addr().unwrap().port();
        let (key, _) = KeyPair::generate();
        FakeHub { listener, port, key, hub_id: ids::new_id(IdKind::Hub), machine_id: ids::new_id(IdKind::Machine), device_id: ids::new_id(IdKind::Device) }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Accepts the connector's WebSocket (checking it carries no Origin or Cookie).
    // The handshake callback's Err type is tungstenite's (an HTTP response), not ours.
    #[allow(clippy::result_large_err)]
    pub async fn accept(&self) -> HubConn {
        let (tcp, _) = tokio::time::timeout(Duration::from_secs(20), self.listener.accept()).await.expect("the connector dials in").unwrap();
        let headers = Arc::new(Mutex::new(Vec::new()));
        let h2 = headers.clone();
        let cb = move |req: &HsRequest, mut resp: HsResponse| {
            *h2.lock().unwrap() = req.headers().iter().map(|(k, v)| (k.as_str().to_owned(), v.to_str().unwrap_or("").to_owned())).collect();
            resp.headers_mut().insert("Sec-WebSocket-Protocol", "rea-connector.v1".parse().unwrap());
            Ok(resp)
        };
        let ws = tokio_tungstenite::accept_hdr_async(tcp, cb).await.unwrap();
        let headers = headers.lock().unwrap().clone();
        HubConn { ws, headers, device_nonce: None }
    }
}

pub struct HubConn {
    pub ws: WebSocketStream<TcpStream>,
    pub headers: Vec<(String, String)>,
    pub device_nonce: Option<String>,
}

impl HubConn {
    pub async fn send(&mut self, m: &HubMsg) {
        self.ws.send(Message::Text(serde_json::to_string(m).unwrap().into())).await.unwrap();
    }

    pub async fn send_text(&mut self, t: String) {
        let _ = self.ws.send(Message::Text(t.into())).await;
    }

    /// The next frame (None: closed), within `secs`.
    pub async fn frame(&mut self, secs: u64) -> Option<Message> {
        match tokio::time::timeout(Duration::from_secs(secs), self.ws.next()).await {
            Ok(Some(Ok(m))) => Some(m),
            _ => None,
        }
    }

    /// The next connector message (pings answered, frames other than text skipped).
    pub async fn recv(&mut self, secs: u64) -> Option<ConnectorMsg> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(left, self.ws.next()).await {
                Ok(Some(Ok(Message::Text(t)))) => return Some(serde_json::from_str(&t).expect("a connector message parses")),
                Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) | Err(_) => return None,
                Ok(Some(Ok(_))) => continue,
            }
        }
    }

    /// Messages until one matches (others are returned too, in order).
    pub async fn until(&mut self, secs: u64, pred: impl Fn(&ConnectorMsg) -> bool) -> Vec<ConnectorMsg> {
        let mut seen = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
        while tokio::time::Instant::now() < deadline {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now()).as_secs().max(1);
            let Some(m) = self.recv(left).await else { break };
            let hit = pred(&m);
            seen.push(m);
            if hit {
                return seen;
            }
        }
        panic!("no matching message within {secs} s; saw {seen:?}");
    }

    /// The close code the connector sent (waits for its Close frame).
    pub async fn close_code(&mut self, secs: u64) -> Option<u16> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(left, self.ws.next()).await {
                Ok(Some(Ok(Message::Close(f)))) => return Some(f.map(|f| u16::from(f.code)).unwrap_or(1005)),
                Ok(Some(Ok(_))) => continue,
                _ => return None,
            }
        }
    }

    /// After the connector's close frame: it ends the connection in order (the rest of what this
    /// Hub sent read, then its FIN), within `secs`: the stream ends (`None`), never with a reset.
    /// A connector that drops its socket with the Hub's bytes unread resets the connection, and on
    /// Windows a reset drops what the Hub had not read yet, the close frame too (S17's first
    /// Windows run: `an_oversized_message_closes_4413_and_bad_frames_close_4400`).
    pub async fn ends_in_order(&mut self, secs: u64) {
        match tokio::time::timeout(Duration::from_secs(secs), self.ws.next()).await {
            Ok(None) => {}
            other => panic!("the connector did not end the connection in order: {other:?}"),
        }
    }

    /// Sends a challenge signed by `key` for `hub_id` at `ts`.
    pub async fn challenge(&mut self, key: &KeyPair, hub_id: &str, ts: u64) -> AuthChallenge {
        let hub_nonce = auth::new_nonce();
        let c = AuthChallenge { v: 1, hub_id: hub_id.into(), hub_nonce: hub_nonce.clone(), ts, hub_sig: key.sign(&auth::challenge(hub_id, &hub_nonce, ts)) };
        self.send(&HubMsg::AuthChallenge(c.clone())).await;
        c
    }

    /// The whole Hub side of authentication and hello, as a well-behaved Hub.
    pub async fn handshake(&mut self, hub: &FakeHub, device_pubkey: &str) -> rea_protocol::wire_connector::Hello {
        let c = self.challenge(&hub.key, &hub.hub_id, paths::now_ms()).await;
        let Some(ConnectorMsg::AuthProof(p)) = self.recv(10).await else { panic!("no auth.proof") };
        auth::verify_proof(device_pubkey, &hub.hub_id, &c.hub_nonce, &p, paths::now_ms()).expect("the proof verifies");
        assert_eq!(p.device_id, hub.device_id);
        self.device_nonce = Some(p.device_nonce.clone());
        self.welcome(hub, &p.device_nonce).await;
        let Some(ConnectorMsg::Hello(h)) = self.recv(10).await else { panic!("no hello") };
        let mut m = ConnectorMsg::Hello(h.clone());
        m.normalize_inbound().expect("the Hub accepts the hello");
        self.send(&HubMsg::HelloAck(Default::default())).await;
        *h
    }

    pub async fn welcome(&mut self, hub: &FakeHub, bind_nonce: &str) {
        let session_id = ids::new_id(IdKind::ConnectorSession);
        let w = Welcome {
            session_id: session_id.clone(),
            machine_id: hub.machine_id.clone(),
            hub_epoch: "1".into(),
            server_time_ms: paths::now_ms(),
            heartbeat_ms: 15_000,
            limits: LinkLimits::default(),
            hub_sig2: auth::sign_welcome(&hub.key, &hub.hub_id, bind_nonce, &session_id, &hub.machine_id),
        };
        self.send(&HubMsg::Welcome(w)).await;
    }

    /// The snapshot after hello (until snapshot.end).
    pub async fn snapshot(&mut self) -> Vec<ConnectorMsg> {
        self.until(10, |m| matches!(m, ConnectorMsg::SnapshotEnd(_))).await
    }

    pub async fn request(&mut self, id: u64, op: &str, params: Value, op_id: Option<&str>, issued_at: u64) {
        self.request_as(client(), id, op, params, op_id, issued_at).await;
    }

    /// A request on behalf of another browser client.
    pub async fn request_as(&mut self, client: ClientRef, id: u64, op: &str, params: Value, op_id: Option<&str>, issued_at: u64) {
        let req = Request { id, op: op.into(), op_id: op_id.map(Into::into), issued_at, client, params };
        self.send(&HubMsg::Req(req)).await;
    }

    /// The reply to request `id` (other messages skipped).
    pub async fn res(&mut self, id: u64) -> Response {
        let msgs = self.until(10, |m| matches!(m, ConnectorMsg::Res(r) if r.id == id)).await;
        match msgs.into_iter().last() {
            Some(ConnectorMsg::Res(r)) => r,
            _ => unreachable!(),
        }
    }
}

pub fn client() -> ClientRef {
    ClientRef { client_id: "cl_01hzx4mmq2k7d9f3b8c6v5n4r2".into(), session: "0011aabb".into(), device_id: None, label: "Firefox · phone".into() }
}

pub fn op_id() -> String {
    ids::new_id(IdKind::Op)
}

// ---- a paired test home and a running daemon --------------------------------------------------

pub struct Env {
    pub home: Home,
    pub hub: FakeHub,
    pub core: Arc<FakeCore>,
    pub device_pubkey: String,
    pub seed: [u8; 32],
    pub ctl: mpsc::Sender<Control>,
    pub daemon: Option<tokio::task::JoinHandle<i32>>,
}

pub fn tmp_home(tag: &str) -> Home {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{tag}-{}", paths::random_hex(4)));
    let home = Home::resolve(Some(&dir));
    home.ensure().unwrap();
    home
}

/// A home paired with `hub` (file key store), with `policy`.
pub async fn paired_home(hub: &FakeHub, policy: &LocalPolicy, tag: &str) -> (Home, String, [u8; 32]) {
    let home = tmp_home(tag);
    let (key, seed) = KeyPair::generate();
    let keys = Keys::new(KeyStore::File, &hub.hub_id, &home);
    keys.put(Slot::Current, &seed).await.unwrap();
    let device = DeviceFile {
        v: 1,
        hub_url: hub.url(),
        hub_id: hub.hub_id.clone(),
        hub_pubkey: hub.key.public_b64u(),
        hub_name: "Test Hub".into(),
        device_id: hub.device_id.clone(),
        machine_id: hub.machine_id.clone(),
        ca_file: None,
        key_store: KeyStore::File,
        paired_at: paths::now_ms(),
        device_name: Some("Work PC".into()),
        key_created_at: Some(paths::now_ms()),
        insecure_loopback: true,
    };
    device.save(&home).unwrap();
    herdr_rea_connector::policy::save(&home, policy).unwrap();
    (home, key.public_b64u(), seed)
}

/// Starts the paired daemon loop on a fake core (with the policy and inbox watcher).
pub async fn start(policy: LocalPolicy, tag: &str) -> Env {
    start_on(FakeHub::new().await, policy, tag).await
}

/// [`start`] with a given Hub.
pub async fn start_on(hub: FakeHub, policy: LocalPolicy, tag: &str) -> Env {
    start_with(hub, policy, tag, None).await
}

/// [`start_on`] with the desktop's settings.json written before the daemon starts (S12).
pub async fn start_with(hub: FakeHub, policy: LocalPolicy, tag: &str, settings: Option<&str>) -> Env {
    let core = FakeCore::new();
    let (home, device_pubkey, seed) = paired_home(&hub, &policy, tag).await;
    if let Some(text) = settings {
        std::fs::write(home.app_home.join("settings.json"), text).unwrap();
    }
    let (ctl, mut rx) = mpsc::channel(64);
    tokio::spawn(herdr_rea_connector::daemon::watch_files(home.clone(), ctl.clone()));
    let (h, c) = (home.clone(), core.clone());
    let daemon = tokio::spawn(async move {
        let audit = Arc::new(Audit::new(&h));
        let mut status = StatusWriter::new(&h, Status::new(State::Local));
        herdr_rea_connector::daemon::paired(Arc::new(FakeConnector(c)), "rea-m08-test-x", &h, &audit, &mut status, &mut rx).await
    });
    Env { home, hub, core, device_pubkey, seed, ctl, daemon: Some(daemon) }
}

impl Env {
    /// Accepts the connector and completes authentication, hello and the snapshot.
    pub async fn online(&mut self) -> (HubConn, rea_protocol::wire_connector::Hello, Vec<ConnectorMsg>) {
        let mut conn = self.hub.accept().await;
        let hello = conn.handshake(&self.hub, &self.device_pubkey).await;
        let snap = conn.snapshot().await;
        (conn, hello, snap)
    }

    /// Waits until the lease arbiter's own reads of `rea.control` after the first [`Env::online`]
    /// are done: the read it starts with the session, the hello snapshot's, and (capability
    /// `control` off) its first clear's at its next tick; then two quiet ticks. Its ticker makes
    /// them at a time no test controls, so a test that counts the core's calls from right after
    /// going online ("the core saw only this") takes its `before` after this (S12 review round 2:
    /// they landed in such windows in 2 of 22 runs of malicious_hub; filtering every
    /// `rea.control` read out of [`FakeCore::methods_since`] instead hid them from all callers).
    pub async fn arbiter_settled(&self) {
        let control = herdr_rea_connector::policy::effective(&self.home).capabilities.control;
        let want = if control { 2 } else { 3 };
        let quiet = Duration::from_millis(2 * herdr_rea_connector::leases::TICK_MS);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut last = (self.core.control_reads(), Instant::now());
        while Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(25)).await;
            let n = self.core.control_reads();
            if n != last.0 {
                last = (n, Instant::now());
            }
            if n >= want && last.1.elapsed() >= quiet {
                return;
            }
        }
        panic!("the arbiter's reads of rea.control did not settle: {} of {want}", self.core.control_reads());
    }

    pub fn status(&self) -> Value {
        paths::read_json(&self.home.status_json(), 1 << 20).unwrap().unwrap_or(Value::Null)
    }

    pub fn audit(&self) -> Vec<Value> {
        Audit::new(&self.home).tail(1000)
    }

    pub async fn stop(mut self) -> i32 {
        let _ = self.ctl.send(Control::Shutdown("stop")).await;
        let code = match self.daemon.take() {
            Some(d) => tokio::time::timeout(Duration::from_secs(5), d).await.map(|r| r.unwrap_or(-1)).unwrap_or(-2),
            None => 0,
        };
        let _ = std::fs::remove_dir_all(&self.home.app_home);
        code
    }

    /// Stops the daemon (graceful) and starts it again on the same home and core, as an update,
    /// a crash recovery or `stop` then `ensure-running` would; accept it again with [`Env::online`].
    pub async fn restart(&mut self) {
        let _ = self.ctl.send(Control::Shutdown("restart")).await;
        if let Some(d) = self.daemon.take() {
            let _ = tokio::time::timeout(Duration::from_secs(5), d).await;
        }
        let (ctl, mut rx) = mpsc::channel(64);
        tokio::spawn(herdr_rea_connector::daemon::watch_files(self.home.clone(), ctl.clone()));
        let (h, c) = (self.home.clone(), self.core.clone());
        self.daemon = Some(tokio::spawn(async move {
            let audit = Arc::new(Audit::new(&h));
            let mut status = StatusWriter::new(&h, Status::new(State::Local));
            herdr_rea_connector::daemon::paired(Arc::new(FakeConnector(c)), "rea-m08-test-x", &h, &audit, &mut status, &mut rx).await
        }));
        self.ctl = ctl;
    }

    /// Waits for the daemon task to end on its own.
    pub async fn ended(&mut self, secs: u64) -> i32 {
        let d = self.daemon.take().expect("running");
        tokio::time::timeout(Duration::from_secs(secs), d).await.expect("the daemon ends").unwrap_or(-1)
    }
}

/// A test's home holds a throwaway file-store key: it never outlives the test.
impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home.app_home);
    }
}

pub fn now() -> u64 {
    paths::now_ms()
}
