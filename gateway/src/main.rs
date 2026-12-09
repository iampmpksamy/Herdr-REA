//! OpTermix Hub (formerly the Herdr REA web gateway of M07 and Hub of M08): authenticated browser
//! access to herdr-core, plus the Hub identity, pairing and devices (`/api/v2`, S4), and the sync
//! bus, the Hub-core watcher, the machine registry, leases and `rea-terminal.v2` (S5), and the
//! `rea-connector.v1` endpoint for desktop connectors with its terminal relay (S7).
//!
//! Browser → (HTTPS proxy) → this gateway → `hc connect` (private pipe) → herdr-core.
//! The core's socket is never exposed; every operation is an explicit, validated API call.

mod agents;
mod api;
mod api_v2;
mod attach_v2;
mod auth;
mod bus;
mod config;
mod core;
mod corewatch;
mod db;
mod devices;
mod endpoint;
mod files_v2;
mod hostkey;
mod hubkey;
mod import;
mod leases;
mod link;
mod machines;
mod mobile;
mod pairing;
mod prefs;
mod proxy;
mod registry;
mod relay;
mod sync_ws;
mod workspace;
mod workspace_ops;
mod ws;

use anyhow::{Context, Result};
use axum::Router;
use axum::extract::{DefaultBodyLimit, Request};
use axum::http::{HeaderName, HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use std::sync::Arc;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

pub struct State {
    pub cfg: config::Config,
    pub auth: auth::Auth,
    pub core: Arc<core::CoreHandle>,
    pub terminals: ws::Terminals,
    // M08 (S4)
    pub db: Arc<db::Db>,
    pub hub: hubkey::Hub,
    pub devices: devices::Devices,
    pub pairing: pairing::Pairing,
    /// Pairing, device and Hub changes for the sync bus and the connector links (later slices).
    pub notices: tokio::sync::broadcast::Sender<devices::Notice>,
    // M08 (S5)
    /// The rea-sync.v1 event ring.
    pub bus: Arc<bus::Bus>,
    /// What the Hub knows of its own cores (core watcher).
    pub watch: Arc<corewatch::Watch>,
    /// rea.control arbitration for Hub-owned cores (v1 and v2 terminal streams).
    pub leases: Arc<leases::LeaseBook>,
    /// Set when the Hub stops: open sockets say so (`lost` hub_restart, close 1001).
    pub shutdown: tokio::sync::watch::Sender<bool>,
    // M08 (S7)
    /// The authenticated rea-connector.v1 links, by device.
    pub links: link::Links,
    // M10 (ADR-21)
    /// Phones and tablets: their devices and signed requests.
    pub mobile: mobile::Mobile,
}

impl State {
    /// The S5 parts of the state around a core handle and the database.
    fn s5(core: &Arc<core::CoreHandle>, db: &Arc<db::Db>) -> (Arc<bus::Bus>, Arc<corewatch::Watch>, Arc<leases::LeaseBook>, tokio::sync::watch::Sender<bool>) {
        let bus = Arc::new(bus::Bus::new());
        let watch = Arc::new(corewatch::Watch::default());
        let leases = Arc::new(leases::LeaseBook::new(core.clone(), bus.clone(), watch.clone(), db.clone()));
        (bus, watch, leases, tokio::sync::watch::channel(false).0)
    }
}
pub type AppState = Arc<State>;

#[cfg(test)]
impl State {
    /// A Hub state over a fresh data folder, for router tests (no core is contacted). Origin
    /// `http://127.0.0.1:8787`, plain cookies (`rea_session`); `connectors` sets both the
    /// environment flag and the owner toggle. Slices that add `State` fields extend this.
    pub fn for_tests(data_dir: &std::path::Path, connectors: bool) -> AppState {
        State::for_tests_with(data_dir, connectors, |_| {})
    }

    /// [`State::for_tests`] with the configuration changed by `f` first (roots, `REA_GW_GIT_WRITE`).
    pub fn for_tests_with(data_dir: &std::path::Path, connectors: bool, f: impl FnOnce(&mut config::Config)) -> AppState {
        let mut cfg = config::Config {
            bind: "127.0.0.1:8787".parse().unwrap(),
            data_dir: data_dir.to_owned(),
            web_dir: None,
            // No unit test reaches a core: a route that tried would get 503 core_unavailable
            // instead of starting the `hc` on PATH (S13 review: the rebind tests rely on it).
            hc: "/nonexistent/optermix-unit-tests/hc".into(),
            core_session: "rea-m08-unit-hub".into(),
            origins: vec!["http://127.0.0.1:8787".into()],
            roots: vec![],
            git_write: vec![],
            cookie_secure: false,
            session_max: 3600,
            session_idle: 600,
            max_terminals: 4,
            hub_connectors: connectors,
            hub_mobile: false,
            hub_name: None,
            trusted_proxies: vec![],
            client_ip_header: proxy::ClientIpHeader::default(),
        };
        f(&mut cfg);
        let opened = db::open(data_dir, None).unwrap();
        let auth = auth::Auth::new(opened.db.clone(), data_dir, cfg.session_max, cfg.session_idle).unwrap();
        let core = Arc::new(core::CoreHandle::new(cfg.hc.clone(), cfg.core_session.clone(), core::OPTIONS).unwrap());
        let (notices, _) = tokio::sync::broadcast::channel(64);
        let hub = hubkey::Hub::new(opened.hub.hub_id.clone(), opened.hub.name.clone(), connectors, opened.key);
        let devices = devices::Devices::new(opened.db.clone(), notices.clone());
        let pairing = pairing::Pairing::new(opened.db.clone(), notices.clone());
        let (bus, watch, leases, shutdown) = State::s5(&core, &opened.db);
        let mobile = mobile::Mobile::new(opened.db.clone(), notices.clone());
        // Tests turn phones and tablets on with `f` (`hub_mobile`) and the owner toggle.
        hub.set_mobile_enabled(cfg.hub_mobile);
        Arc::new(State { cfg, auth, core, terminals: ws::Terminals::new(4), db: opened.db, hub, devices, pairing, notices, bus, watch, leases, shutdown, links: link::Links::default(), mobile })
    }
}

/// Restrictive by default: scripts, connections and workers from this origin only. Inline styles
/// are allowed because Angular and xterm.js set element styles; no inline or remote script.
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
font-src 'self'; connect-src 'self'; worker-src 'self'; manifest-src 'self'; object-src 'none'; base-uri 'self'; \
frame-ancestors 'none'; form-action 'self'";

async fn request_id(req: Request, next: Next) -> Response {
    let id = auth::random_token(9);
    let api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&id) {
        h.insert(HeaderName::from_static("x-request-id"), v);
    }
    if api {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

fn app(state: AppState) -> Router {
    let hsts = state.cfg.origins.iter().all(|o| o.starts_with("https://"));
    // Request bodies: 256 KiB on every API route (extractors honour DefaultBodyLimit), except the
    // workspace ops route (1.25 MiB) and the device routes (4 KiB), which set their own. The S5
    // POST routes read their bodies themselves after the session check (workspace_ops.rs
    // `read_body`); the outer limit sits 64 KiB above the largest route limit so those routes
    // answer an over-limit body with their own `413 too_large` (anything larger is cut here).
    let v1 = api::routes().layer(DefaultBodyLimit::max(api::MAX_BODY));
    // M10 (ADR-21): signed requests of phones and tablets are verified here, for `/api/v2` only
    // and only for the routes on mobile.rs's list; every other request passes through untouched.
    let v2 = api_v2::routes().layer(middleware::from_fn_with_state(state.clone(), mobile::guard));
    let mut router = Router::new().nest("/api/v1", v1).nest("/api/v2", v2).with_state(state.clone());
    if let Some(web) = &state.cfg.web_dir {
        // The single-page app: unknown paths fall back to index.html (client-side routes).
        router = router.fallback_service(ServeDir::new(web).fallback(ServeFile::new(web.join("index.html"))));
    }
    let set = |name: HeaderName, value: &'static str| SetResponseHeaderLayer::overriding(name, HeaderValue::from_static(value));
    let mut router = router
        .layer(RequestBodyLimitLayer::new(rea_protocol::limits::WORKSPACE_OPS_BODY_MAX + 64 * 1024))
        .layer(set(header::CONTENT_SECURITY_POLICY, CSP))
        .layer(set(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(set(header::X_FRAME_OPTIONS, "DENY"))
        .layer(set(header::REFERRER_POLICY, "no-referrer"))
        .layer(set(HeaderName::from_static("permissions-policy"), "camera=(), microphone=(), geolocation=(), usb=(), payment=()"))
        .layer(set(HeaderName::from_static("cross-origin-opener-policy"), "same-origin"))
        .layer(set(HeaderName::from_static("cross-origin-resource-policy"), "same-origin"))
        .layer(middleware::from_fn(request_id));
    if hsts {
        router = router.layer(set(header::STRICT_TRANSPORT_SECURITY, "max-age=31536000"));
    }
    router
}

#[tokio::main]
async fn main() -> Result<()> {
    #[cfg(unix)]
    restore_default_signals();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("REA_GW_LOG").unwrap_or_else(|_| "info".into()))
        .with_target(false)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("optermix-hub {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let cfg = config::Config::from_env()?;
    match args.first().map(String::as_str) {
        // Container health check without curl: GET /api/v1/health on the configured port.
        Some("healthcheck") => return healthcheck(cfg.bind.port()),
        // A consistent online copy of the database (SQLite backup API), for backup.sh.
        Some("backup") => {
            let to = args.get(1).context("usage: optermix-hub backup <file>")?;
            match db::backup(&cfg.data_dir, std::path::Path::new(to))? {
                Some(key) => println!("backed up to {to}, and the Hub identity key to {} (sensitive; a restore needs both)", key.display()),
                None => println!("backed up to {to} (no hub.key yet: this database gets its key when the Hub migrates it)"),
            }
            return Ok(());
        }
        Some(other) => anyhow::bail!("unknown command {other} (commands: --version, healthcheck, backup <file>)"),
        None => {}
    }
    #[cfg(unix)]
    if unsafe { libc_geteuid() } == 0 && std::env::var("REA_GW_ALLOW_ROOT").as_deref() != Ok("1") {
        anyhow::bail!("refusing to run as root: run the gateway as an ordinary user (REA_GW_ALLOW_ROOT=1 overrides)");
    }
    let opened = db::open(&cfg.data_dir, cfg.hub_name.as_deref()).context("open the gateway database")?;
    if let Some(m) = &opened.migration {
        match (&m.backup, &m.backup_sha256) {
            (Some(b), Some(sha)) => tracing::warn!("gateway.db migrated from schema {} to {}; the previous database is backed up at {} (sha256 {sha})", m.from, m.to, b.display()),
            _ => tracing::info!("gateway.db created at schema {}", m.to),
        }
    }
    if opened.key_created {
        tracing::info!("created the Hub identity key {} (fingerprint {}); keep it with the data folder's backups", opened.key.path.display(), opened.key.fingerprint);
    }
    // No desktop link exists yet: desktops the last process left "online" are offline until
    // their link connects again (S19).
    match machines::connectors_offline_at_start(&opened.db.lock(), db::now_ms()) {
        Ok(0) => {}
        Ok(n) => tracing::info!("{n} desktop machine(s) offline until their link connects again"),
        Err(e) => tracing::warn!("could not reset desktop machine states: {e:#}"),
    }
    let auth = auth::Auth::new(opened.db.clone(), &cfg.data_dir, cfg.session_max, cfg.session_idle)?;
    if let Some(path) = auth.ensure_setup_token()? {
        // Appliance installs (CasaOS / 6DAiNAS-OS) show container logs to the admin but give no
        // shell: there the token is printed until the owner exists (it is deleted after setup).
        if std::env::var("REA_GW_LOG_SETUP_TOKEN").as_deref() == Ok("1") {
            let token = std::fs::read_to_string(&path).context("read the setup token")?;
            tracing::warn!("first run: open the web page and create the owner account with this one-time setup token: {}", token.trim());
        } else {
            tracing::warn!("first run: create the owner account with the setup token in {} (readable only by this user)", path.display());
        }
    }
    if !cfg.bind.ip().is_loopback() {
        tracing::warn!("listening on {} (not loopback): put HTTPS in front and keep the port private", cfg.bind);
    }
    let core = Arc::new(core::CoreHandle::new(cfg.hc.clone(), cfg.core_session.clone(), core::OPTIONS).context("REA_GW_CORE_SESSION")?);
    match core.get().await {
        Ok(c) => tracing::info!("herdr-core {} (session {})", c.hello["version"].as_str().unwrap_or("?"), cfg.core_session),
        Err(e) => tracing::warn!("herdr-core not reachable yet: {e:#}"),
    }
    let terminals = ws::Terminals::new(cfg.max_terminals);
    let bind = cfg.bind;
    let (notices, _) = tokio::sync::broadcast::channel(256);
    let hub = hubkey::Hub::new(opened.hub.hub_id.clone(), opened.hub.name.clone(), opened.hub.connectors_enabled, opened.key);
    hub.set_mobile_enabled(opened.hub.mobile_enabled);
    tracing::info!(
        "Hub {} \"{}\" (fingerprint {}); desktop connections: environment {}, owner toggle {}; phones and tablets: environment {}, owner toggle {}",
        hub.id,
        hub.name(),
        hub.key.fingerprint,
        if cfg.hub_connectors { "on" } else { "off (REA_HUB_CONNECTORS=0)" },
        if hub.connectors_enabled() { "on" } else { "off" },
        if cfg.hub_mobile { "on" } else { "off (REA_HUB_MOBILE=0)" },
        if hub.mobile_enabled() { "on" } else { "off" }
    );
    let devices = devices::Devices::new(opened.db.clone(), notices.clone());
    let pairing = pairing::Pairing::new(opened.db.clone(), notices.clone());
    let (bus, watch, leases, shutdown) = State::s5(&core, &opened.db);
    let mobile = mobile::Mobile::new(opened.db.clone(), notices.clone());
    let state = Arc::new(State { cfg, auth, core, terminals, db: opened.db, hub, devices, pairing, notices, bus, watch, leases, shutdown, links: link::Links::default(), mobile });
    // S5: the Hub-core watcher, the notices → bus forwarder and the lease expiry ticker.
    corewatch::spawn(state.clone());
    sync_ws::spawn_notices(state.clone());
    state.leases.spawn_ticker();
    // S7: revocations cut their link, registry pushes, pairing expiry marks.
    link::spawn(state.clone());
    let stopping = state.shutdown.clone();
    let after = state.clone();
    let listener = tokio::net::TcpListener::bind(bind).await.with_context(|| format!("bind {bind}"))?;
    tracing::info!("optermix-hub {} on http://{bind}", env!("CARGO_PKG_VERSION"));
    axum::serve(listener, app(state).into_make_service_with_connect_info::<std::net::SocketAddr>())
        .with_graceful_shutdown(async move {
            // Whichever comes first: Ctrl+C, or SIGTERM (what `docker stop` sends). Windows (the
            // test-only gateway.exe of ci-connector) has Ctrl+C only.
            #[cfg(unix)]
            {
                let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM handler");
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            #[cfg(not(unix))]
            let _ = tokio::signal::ctrl_c().await;
            tracing::info!("shutting down: browsers detach, terminals keep running in herdr-core");
            // Open terminal and sync sockets say goodbye (lost hub_restart, close 1001).
            stopping.send_replace(true);
        })
        .await?;
    // axum does not wait for upgraded sockets: give the terminal sockets up to 3 s to finish, so
    // a v1 controller's lease is released before the process ends (TM-22; the next Hub process
    // would otherwise find it and its M07 client would come back as an observer).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while after.terminals.in_use() > 0 && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    if after.terminals.in_use() > 0 {
        tracing::warn!("{} terminal socket(s) still closing at exit; the next start clears what they held", after.terminals.in_use());
    }
    Ok(())
}

fn healthcheck(port: u16) -> Result<()> {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    s.write_all(b"GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    if out.starts_with("HTTP/1.1 200") { Ok(()) } else { anyhow::bail!("unhealthy: {}", out.lines().next().unwrap_or("")) }
}

/// A Hub started in the background by a non-interactive shell (`nohup hub &`, as the sandbox and
/// M07 launch scripts do) inherits SIGINT and SIGQUIT as ignored, and ignored signals survive
/// exec. The `hc connect` the Hub spawns at start, the core server that autostarts from it, and
/// every shell and program in every terminal would then ignore them too: Ctrl+C and Ctrl+\ typed
/// in the browser would stop working. Restore the defaults before anything is spawned (graceful
/// shutdown installs its own SIGINT handler later; a handler is reset to the default on exec).
/// SIGHUP is left as inherited (`nohup` means it).
#[cfg(unix)]
fn restore_default_signals() {
    const SIGINT: i32 = 2;
    const SIGQUIT: i32 = 3;
    const SIG_DFL: usize = 0;
    // SAFETY: signal(2) with SIG_DFL only changes this process's disposition; nothing else in
    // the process has installed a handler for these signals yet.
    unsafe {
        libc_signal(SIGINT, SIG_DFL);
        libc_signal(SIGQUIT, SIG_DFL);
    }
}

#[cfg(unix)]
unsafe extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
    #[link_name = "signal"]
    fn libc_signal(signum: i32, handler: usize) -> usize;
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    /// Whether `sig` is ignored, from a `SigIgn:` line of /proc/<pid>/status.
    fn ignored_in(status: &str, sig: u32) -> bool {
        let line = status.lines().find(|l| l.starts_with("SigIgn:")).expect("SigIgn line");
        let mask = u64::from_str_radix(line["SigIgn:".len()..].trim(), 16).expect("hex mask");
        mask & (1 << (sig - 1)) != 0
    }

    #[test]
    fn inherited_ignored_sigint_and_sigquit_are_restored_for_children() {
        const SIG_IGN: usize = 1;
        let child = || String::from_utf8(std::process::Command::new("cat").arg("/proc/self/status").output().unwrap().stdout).unwrap();
        // As if started with `nohup gateway &` from a non-interactive shell.
        unsafe {
            super::libc_signal(2, SIG_IGN);
            super::libc_signal(3, SIG_IGN);
        }
        let before = child();
        assert!(ignored_in(&before, 2) && ignored_in(&before, 3), "a child inherits ignored signals");
        super::restore_default_signals();
        let own = std::fs::read_to_string("/proc/self/status").unwrap();
        let after = child();
        assert!(!ignored_in(&own, 2) && !ignored_in(&own, 3));
        assert!(!ignored_in(&after, 2) && !ignored_in(&after, 3), "the core and terminals the Hub starts get Ctrl+C and Ctrl+\\ back");
    }
}
