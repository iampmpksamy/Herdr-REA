//! Gateway configuration, from environment variables only (no config file to leak or misparse).
//! Every value is validated at start; a bad value stops the gateway instead of running loosely.

use anyhow::{Context, Result, bail};
use std::net::SocketAddr;
use std::path::PathBuf;

/// A folder the browser may browse and change, on this machine (`machine: None`) or on a machine
/// the core has added. Everything outside the configured roots is refused, on the machine that
/// owns the files (the check runs there, not only in the gateway).
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    pub machine: Option<String>,
    pub path: String,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Where the gateway listens. Default loopback: a reverse proxy or tunnel adds HTTPS.
    pub bind: SocketAddr,
    /// SQLite database and the first-run setup token.
    pub data_dir: PathBuf,
    /// The built web app (served from the same origin), if any.
    pub web_dir: Option<PathBuf>,
    /// herdr-core's `hc` executable.
    pub hc: PathBuf,
    /// The core session the gateway uses (`HC_SESSION`): routing and isolation, not authentication.
    pub core_session: String,
    /// Origins allowed to call mutating APIs and open WebSockets (exact match).
    pub origins: Vec<String>,
    pub roots: Vec<Root>,
    /// `Secure` cookies with the `__Host-` prefix. Only turn off for plain-HTTP localhost tests.
    pub cookie_secure: bool,
    /// Absolute session lifetime and idle timeout, seconds.
    pub session_max: u64,
    pub session_idle: u64,
    /// Concurrent terminal WebSockets, all sessions together.
    pub max_terminals: usize,
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

pub fn parse_roots(spec: &str) -> Result<Vec<Root>> {
    let mut roots = Vec::new();
    for item in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        // `machine:/path` for another machine, `/path` for this one.
        let (machine, path) = match item.split_once(":/") {
            Some((m, rest)) if !m.is_empty() => (Some(m.to_owned()), format!("/{rest}")),
            _ => (None, item.to_owned()),
        };
        if !path.starts_with('/') || path.split('/').any(|s| s == ".." || s == ".") {
            bail!("workspace root must be an absolute path without . or ..: {item}");
        }
        if let Some(m) = &machine
            && !valid_name(m)
        {
            bail!("bad machine name in workspace root: {item}");
        }
        let path = if path.len() > 1 { path.trim_end_matches('/').to_owned() } else { path };
        roots.push(Root { machine, path });
    }
    Ok(roots)
}

/// Machine names as herdr-core prints them; never options or paths.
pub fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

impl Config {
    pub fn from_env() -> Result<Config> {
        let bind: SocketAddr = env("REA_GW_BIND").unwrap_or_else(|| "127.0.0.1:8787".into()).parse().context("REA_GW_BIND")?;
        let port = bind.port();
        let origins = match env("REA_GW_ORIGINS") {
            Some(o) => o.split(',').map(|s| s.trim().trim_end_matches('/').to_owned()).filter(|s| !s.is_empty()).collect(),
            None => vec![format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}")],
        };
        for o in &origins {
            if !(o.starts_with("https://") || o.starts_with("http://")) || o.contains('*') {
                bail!("REA_GW_ORIGINS entries are exact origins like https://rea.example.lan (no wildcards): {o}");
            }
        }
        let core_session = env("REA_GW_CORE_SESSION").unwrap_or_else(|| "herdr-rea-web".into());
        if !valid_name(&core_session) {
            bail!("REA_GW_CORE_SESSION must be a plain name");
        }
        let num = |k: &str, d: u64| -> Result<u64> { env(k).map(|v| v.parse().with_context(|| k.to_owned())).transpose().map(|v| v.unwrap_or(d)) };
        Ok(Config {
            bind,
            data_dir: env("REA_GW_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("data")),
            web_dir: env("REA_GW_WEB").map(PathBuf::from),
            hc: env("REA_GW_HC").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("hc")),
            core_session,
            origins,
            roots: parse_roots(&env("REA_GW_ROOTS").unwrap_or_default())?,
            cookie_secure: env("REA_GW_COOKIE_SECURE").map(|v| v != "0" && v != "false").unwrap_or(true),
            session_max: num("REA_GW_SESSION_HOURS", 12)? * 3600,
            session_idle: num("REA_GW_IDLE_MINUTES", 120)? * 60,
            max_terminals: num("REA_GW_MAX_TERMINALS", 32)? as usize,
        })
    }

    pub fn cookie_name(&self) -> &'static str {
        if self.cookie_secure { "__Host-rea_session" } else { "rea_session" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_are_absolute_and_name_their_machine() {
        let r = parse_roots("/srv/work/, box-1:/home/rea/work").unwrap();
        assert_eq!(r, vec![Root { machine: None, path: "/srv/work".into() }, Root { machine: Some("box-1".into()), path: "/home/rea/work".into() }]);
        for bad in ["relative/path", "/srv/../etc", "-o:/x", "box:relative"] {
            assert!(parse_roots(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn machine_names_are_never_options_or_paths() {
        assert!(valid_name("rea-m07-a"));
        for bad in ["", "-x", "a/b", "a b", "a;b", "../x"] {
            assert!(!valid_name(bad), "{bad}");
        }
    }
}
