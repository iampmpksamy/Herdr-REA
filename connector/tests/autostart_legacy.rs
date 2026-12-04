//! M09 S3 (design M3), the real connector binary in a throwaway HOME: a 0.8.0 autostart entry of
//! the default home is replaced by the first start after the M1 move; entries the connector did
//! not write, and the entries of non-default homes, are left and reported by `autostart status`.
//!
//! Every run gets its own HOME, with XDG_CONFIG_HOME, HERDR_APP_HOME and the HC_* variables
//! removed, XDG_RUNTIME_DIR an empty folder and no session bus, and a `systemctl` stub first on
//! PATH that only records its arguments: the person's HOME, folders and systemd are never read,
//! written or reloaded. No core, Hub or daemon is started (`autostart status` only).
#![cfg(target_os = "linux")]

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_optermix-connector");
const SESSION: &str = "rea-m09-s3-unit";
const OLD_EXE: &str = "/opt/herdr-rea/herdr-rea-connector";

struct Sandbox {
    base: PathBuf,
    home: PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Sandbox {
    fn new(tag: &str) -> Sandbox {
        let base = std::env::temp_dir().join(format!("rea-m09-s3-{tag}-{}", optermix_connector::paths::random_hex(4)));
        let home = base.join("home");
        for d in [home.join(".config"), base.join("run"), base.join("bin")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let stub = base.join("bin/systemctl");
        std::fs::write(&stub, format!("#!/bin/sh\necho \"$*\" >> '{}'\n", base.join("systemctl.log").display())).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        Sandbox { base, home }
    }

    fn cfg(&self) -> PathBuf {
        self.home.join(".config")
    }

    /// A paired-looking 0.8.0 home at `~/.config/herdr-rea`.
    fn seed_legacy_home(&self) {
        let c = self.cfg().join("herdr-rea/connector");
        std::fs::create_dir_all(&c).unwrap();
        std::fs::write(c.join("device.json"), "{}").unwrap();
    }

    fn unit_dir(&self) -> PathBuf {
        self.cfg().join("systemd/user")
    }

    fn reloads(&self) -> usize {
        std::fs::read_to_string(self.base.join("systemctl.log")).map(|s| s.lines().filter(|l| *l == "--user daemon-reload").count()).unwrap_or(0)
    }

    /// The connector with this sandbox's environment.
    fn command(&self, args: &[&str]) -> Command {
        let path = format!("{}:{}", self.base.join("bin").display(), std::env::var("PATH").unwrap_or_default());
        let mut c = Command::new(BIN);
        c.args(args)
            .env("HOME", &self.home)
            .env("XDG_RUNTIME_DIR", self.base.join("run"))
            .env("PATH", path)
            .env("HISTFILE", "")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("HERDR_APP_HOME")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env_remove("HC_SESSION")
            .env_remove("HC_SOCKET")
            .env_remove("HC_TERMINAL_ID")
            .stdin(Stdio::null());
        c
    }

    /// `<args> --json`: (exit code, JSON, stderr).
    fn run(&self, args: &[&str]) -> (i32, Value, String) {
        self.run_with(args, &[])
    }

    /// `run` with extra environment variables.
    fn run_with(&self, args: &[&str], vars: &[(&str, &std::ffi::OsStr)]) -> (i32, Value, String) {
        let mut c = self.command(args);
        c.env_remove("REA_TEST_PROC_CGROUP");
        for (k, v) in vars {
            c.env(k, v);
        }
        let out = c.arg("--json").output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let v = serde_json::from_str(text.trim()).unwrap_or_else(|e| panic!("{args:?}: no JSON ({e}): {text:?}"));
        (out.status.code().unwrap_or(-1), v, String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%"))
}

/// A unit word for word as 0.8.0's `autostart enable` wrote it.
fn unit_080(home: &Path, session: &str) -> String {
    format!(
        "# Written by herdr-rea-connector autostart enable (Keep remote access after sign-in).\n[Unit]\nDescription=Herdr REA connector\n# Skipped, not restarted every 10 s, once the program is gone (package removed).\nConditionFileIsExecutable={OLD_EXE}\n\n[Service]\nType=simple\nExecStart={} run --home {} --session {}\nRestart=on-failure\nRestartSec=10\nRestartPreventExitStatus=3\nKillMode=process\n\n[Install]\nWantedBy=default.target\n",
        q(OLD_EXE),
        q(&home.to_string_lossy()),
        q(session)
    )
}

fn seed_unit(b: &Sandbox, name: &str, text: &str) {
    std::fs::create_dir_all(b.unit_dir().join("default.target.wants")).unwrap();
    std::fs::write(b.unit_dir().join(format!("{name}.service")), text).unwrap();
    std::os::unix::fs::symlink(format!("../{name}.service"), b.unit_dir().join(format!("default.target.wants/{name}.service"))).unwrap();
}

#[test]
fn the_first_start_after_the_move_replaces_the_080_unit() {
    let b = Sandbox::new("unit");
    b.seed_legacy_home();
    seed_unit(&b, "herdr-rea-connector", &unit_080(&b.cfg().join("herdr-rea"), SESSION));
    let (rc, v, _) = b.run(&["autostart", "status", "--session", SESSION]);
    assert_eq!(rc, 0, "{v}");
    let new_home = b.cfg().join("optermix");
    assert!(new_home.join("connector/device.json").is_file() && !b.cfg().join("herdr-rea").exists(), "M1 moved the home first");
    let unit = std::fs::read_to_string(b.unit_dir().join("optermix-connector.service")).expect("the new unit");
    let exe = std::fs::canonicalize(BIN).unwrap();
    assert!(unit.starts_with("# Written by optermix-connector autostart enable"), "{unit}");
    assert!(unit.contains("Description=OpTermix connector\n"), "{unit}");
    assert!(unit.contains(&format!("ExecStart={} run --home {} --session {}\n", q(&exe.to_string_lossy()), q(&new_home.to_string_lossy()), q(SESSION))), "{unit}");
    assert_eq!(std::fs::read_link(b.unit_dir().join("default.target.wants/optermix-connector.service")).unwrap(), PathBuf::from("../optermix-connector.service"));
    for gone in ["herdr-rea-connector.service", "default.target.wants/herdr-rea-connector.service"] {
        assert!(std::fs::symlink_metadata(b.unit_dir().join(gone)).is_err(), "{gone} removed");
    }
    assert_eq!(b.reloads(), 1, "systemctl --user daemon-reload once");
    assert_eq!((v["autostart"].clone(), v["legacy"].as_array().map(Vec::len)), (Value::Bool(true), Some(0)), "{v}");
    // Later starts change nothing and reload nothing.
    let before = unit.clone();
    let (_, v, _) = b.run(&["status"]);
    assert_eq!(v["autostart"], true, "{v}");
    assert!(v.get("autostart_legacy").is_none(), "{v}");
    assert_eq!(std::fs::read_to_string(b.unit_dir().join("optermix-connector.service")).unwrap(), before);
    assert_eq!(b.reloads(), 1);
    // `autostart disable` removes the new entry.
    let (rc, v, _) = b.run(&["autostart", "disable", "--session", SESSION]);
    assert_eq!(rc, 0, "{v}");
    assert!(std::fs::read_dir(b.unit_dir()).unwrap().flatten().all(|e| e.path().is_dir()), "no unit left");
    assert!(std::fs::read_dir(b.unit_dir().join("default.target.wants")).unwrap().next().is_none(), "no link left");
}

/// M09 S3 review: the first boot after the upgrade, where the 0.8.0 unit itself starts this
/// program (its cgroup is that unit's service, faked through REA_TEST_PROC_CGROUP, which only
/// debug builds read): the new unit and link are written and the old ones removed, but there is
/// no daemon-reload, which would strip the running service of its settings.
#[test]
fn no_reload_when_running_as_the_080_service() {
    let b = Sandbox::new("cgrp");
    b.seed_legacy_home();
    seed_unit(&b, "herdr-rea-connector", &unit_080(&b.cfg().join("herdr-rea"), SESSION));
    let cg = b.base.join("cgroup");
    std::fs::write(&cg, "0::/user.slice/user-1000.slice/user@1000.service/app.slice/herdr-rea-connector.service\n").unwrap();
    let (rc, v, _) = b.run_with(&["autostart", "status", "--session", SESSION], &[("REA_TEST_PROC_CGROUP", cg.as_os_str())]);
    assert_eq!(rc, 0, "{v}");
    let new_home = b.cfg().join("optermix");
    let unit = std::fs::read_to_string(b.unit_dir().join("optermix-connector.service")).expect("the new unit");
    assert!(unit.contains(&format!(" run --home {} --session {}\n", q(&new_home.to_string_lossy()), q(SESSION))), "{unit}");
    assert_eq!(std::fs::read_link(b.unit_dir().join("default.target.wants/optermix-connector.service")).unwrap(), PathBuf::from("../optermix-connector.service"));
    for gone in ["herdr-rea-connector.service", "default.target.wants/herdr-rea-connector.service"] {
        assert!(std::fs::symlink_metadata(b.unit_dir().join(gone)).is_err(), "{gone} removed");
    }
    assert_eq!(b.reloads(), 0, "no daemon-reload under the 0.8.0 unit");
    // A later start from elsewhere (a terminal) has nothing more to replace, so no reload either.
    let (_, v, _) = b.run(&["status"]);
    assert_eq!(v["autostart"], true, "{v}");
    assert_eq!(b.reloads(), 0);
}

#[test]
fn the_080_desktop_file_is_replaced_without_a_reload() {
    let b = Sandbox::new("xdg");
    b.seed_legacy_home();
    let dir = b.cfg().join("autostart");
    std::fs::create_dir_all(&dir).unwrap();
    let old = format!(
        "[Desktop Entry]\nType=Application\nName=Herdr REA connector\nExec=\"/usr/bin/herdr-rea-connector\" run --home \"{}\" --session \"{SESSION}\"\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        b.cfg().join("herdr-rea").display()
    );
    std::fs::write(dir.join("herdr-rea-connector.desktop"), old).unwrap();
    let (rc, v, _) = b.run(&["autostart", "status", "--session", SESSION]);
    assert_eq!((rc, v["autostart"].clone()), (0, Value::Bool(true)), "{v}");
    let text = std::fs::read_to_string(dir.join("optermix-connector.desktop")).expect("the new desktop file");
    assert!(text.contains("Name=OpTermix connector\n") && text.contains(&format!(" run --home \"{}\" --session \"{SESSION}\"", b.cfg().join("optermix").display())), "{text}");
    assert!(!dir.join("herdr-rea-connector.desktop").exists());
    assert_eq!(b.reloads(), 0);
}

#[test]
fn units_the_connector_did_not_write_and_other_homes_are_left() {
    let b = Sandbox::new("left");
    b.seed_legacy_home();
    // The person's own unit of the old name (no marker).
    let mine = unit_080(&b.cfg().join("herdr-rea"), SESSION).replacen("# Written by", "# My copy of", 1);
    seed_unit(&b, "herdr-rea-connector", &mine);
    // A sandbox home's 0.8.0 unit (`-<tag>`).
    let other = b.base.join("sandbox-home");
    std::fs::create_dir_all(&other).unwrap();
    let tag = optermix_connector::paths::Home::resolve(Some(&other)).home_tag();
    let tagged = format!("herdr-rea-connector-{tag}");
    let other_unit = unit_080(&other, SESSION);
    seed_unit(&b, &tagged, &other_unit);
    let (rc, v, err) = b.run(&["status"]);
    assert_eq!(rc, 0, "{v}");
    assert_eq!(v["autostart"], false, "{v}");
    assert!(v["autostart_legacy"][0]["note"].as_str().unwrap().contains("no marker"), "{v}");
    assert!(err.is_empty(), "--json: nothing on stderr: {err}");
    assert_eq!(std::fs::read_to_string(b.unit_dir().join("herdr-rea-connector.service")).unwrap(), mine);
    assert!(!b.unit_dir().join("optermix-connector.service").exists());
    assert_eq!(std::fs::read_to_string(b.unit_dir().join(format!("{tagged}.service"))).unwrap(), other_unit);
    assert_eq!(b.reloads(), 0);
    // Without --json the left entry is named on stderr.
    let out = b.command(&["status"]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("no marker"), "{}", String::from_utf8_lossy(&out.stderr));
    // The sandbox home: its 0.8.0 entry counts as its own and is reported as left ...
    let o = other.to_string_lossy().into_owned();
    let (_, v, _) = b.run(&["--home", &o, "autostart", "status", "--session", SESSION]);
    assert_eq!(v["autostart"], true, "{v}");
    assert!(v["legacy"][0]["note"].as_str().unwrap().contains("other than the default"), "{v}");
    // ... and its own `autostart disable` removes it, link included.
    let (rc, v, _) = b.run(&["--home", &o, "autostart", "disable", "--session", SESSION]);
    assert_eq!(rc, 0, "{v}");
    assert_eq!(v["entry"]["removed"].as_array().map(Vec::len), Some(2), "{v}");
    assert!(!b.unit_dir().join(format!("{tagged}.service")).exists());
    assert!(b.unit_dir().join("herdr-rea-connector.service").exists(), "the person's unit is still there");
}
