// HERDR REA M08 (S15): Settings > Ecosystem, the desktop side of the Hub connection.
//
// Everything here goes through the `optermix-connector` command line (`exec`, `--json`, 15 s)
// and the files the connector writes in <app home>/connector/: status.json, registry.json,
// prefs-applied.json and connector.log. None of them holds a secret. This page never reads key
// material: not the key file, not the OS key store, not the Cloudflare Access token (`exec` has no
// standard input and an argument is readable by every local user, so that token is stored from a
// terminal). Nothing here changes how the app works on its own: with no connector, or not
// paired, the page says "Local mode" and offers pairing.

import { div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { exec, appHome, readTextFile, watchFolder, pickFolder, pickFiles, window, checking, updates } from "herdr";

/** The connector program; the app puts its own folder on PATH when the connector is in it (R1). */
export const CONNECTOR = "optermix-connector";
/** Every connector command answers within 15 s (contract: Every exec uses timeout 15000). */
export const TIMEOUT = 15000;

// The values status.json `state` takes (connector status.rs).
export const STATES = ["local", "pairing_pending", "connecting", "online", "offline", "disabled", "revoked", "auth_required", "server_disabled", "identity_conflict", "update_needed", "denied", "expired", "error"];

const CHIP = {
  local: ["Local mode", "neutral"],
  pairing_pending: ["Waiting for approval", "working"],
  connecting: ["Connecting…", "working"],
  online: ["Online", "ok"],
  offline: ["Offline", "warn"],
  disabled: ["Remote access off", "neutral"],
  revoked: ["Revoked device", "bad"],
  auth_required: ["Authentication required", "bad"],
  server_disabled: ["Server disabled", "warn"],
  identity_conflict: ["Identity conflict", "bad"],
  update_needed: ["Update needed", "warn"],
  denied: ["Request denied", "bad"],
  expired: ["Request expired", "warn"],
  error: ["Error", "bad"],
};

/** The chips status.json shows: the connection, then (when paired) synchronization. */
export function statusChips(s) {
  if (!s) return [{ label: "Local mode", tone: "neutral" }];
  // A link the Hub holds (`hold`: the owner reviews this computer first) is up, but nothing
  // syncs over it yet: Connected, not Online.
  if (s.state === "online" && s.held) return [{ label: "Connected", tone: "working" }, { label: "Held for review", tone: "warn" }];
  const [label, tone] = CHIP[s.state] ?? [`Unknown state (${String(s.state).slice(0, 24)})`, "warn"];
  const chips = [{ label, tone }];
  const paired = isPaired(s);
  const conflicts = Array.isArray(s.conflicts) ? s.conflicts.length : 0;
  if (paired && conflicts) chips.push({ label: conflicts === 1 ? "Conflict" : `Conflicts · ${conflicts}`, tone: "warn" });
  if (s.state === "online" && !conflicts) chips.push(s.sync === "synchronizing" ? { label: "Synchronizing", tone: "working" } : { label: "Up to date", tone: "ok" });
  return chips;
}

const errorCode = (s) => s?.error?.code ?? null;
const errorText = (s) => (s?.error?.message ? String(s.error.message) : "");
/** The link's last refusal in words: the daemon reports an HTTP answer to its upgrade as `Http(<status>)`. */
const linkError = (s) => {
  const m = /^Http\((\d{3})\)$/.exec(errorText(s).trim());
  if (!m) return errorText(s) ? ` (${errorText(s)})` : "";
  if (m[1] === "501") return " (the Hub answered HTTP 501: this Hub version doesn't accept desktop links yet; update the Hub)";
  return ` (the Hub answered HTTP ${m[1]})`;
};

/** One plain sentence under the chips: what the state means and what to do. */
export function explain(s, hubName) {
  const hub = hubName || "the Hub";
  if (!s) return "This computer works on its own. Pair it with your OpTermix Hub to reach its terminals from your other devices. They keep running here.";
  switch (s.state) {
    case "local": return "This computer works on its own. Pair it with your OpTermix Hub to reach its terminals from your other devices. They keep running here.";
    case "pairing_pending": return `Waiting for the owner to approve this computer on ${hub}.`;
    case "connecting": return `Dialing out to ${hub}. Terminals keep running here either way.`;
    case "online":
      if (s.held === "core_identity_changed") return `Connected to ${hub}, but this computer's herdr-core isn't the one that was paired (its state was reset or moved). The owner confirms it on the Hub, under Machines; until then nothing is shared.`;
      if (s.held) return `Connected to ${hub}, which holds this computer for review (${String(s.held).replace(/_/g, " ")}). The owner confirms it on the Hub, under Machines; until then nothing is shared.`;
      return `This computer is paired with ${hub}, so your other devices can reach its terminals. They keep running here.`;
    case "offline":
      // No daemon: stopped (Stop connector, a signal, logout: error `stopped`), crashed, or it
      // died during a backoff wait. Nothing runs and nothing retries.
      if (s.stale || s.running === false) {
        return errorCode(s) === "stopped"
          ? "The connector is stopped, so the Hub can't reach this computer. Start it under Server connection."
          : "The connector isn't running, so the Hub can't reach this computer. Start it under Server connection.";
      }
      if (errorCode(s) === "core_unavailable") return "Waiting for this computer's herdr-core. Terminals keep running.";
      if (errorCode(s) === "auth_failed") return `${hub} refused this computer's credential; the connector tries again a few times.${errorText(s) ? ` (${errorText(s)})` : ""}`;
      return `${hub} can't be reached right now. Terminals keep running here and the connector keeps trying.${linkError(s)}`;
    case "disabled": return "Remote access is off: no device can reach this computer's terminals. Turn it on to connect again.";
    case "revoked":
      return errorCode(s) === "revoked_unconfirmed"
        ? "The Hub refused this computer as revoked before it proved its identity, so the device key is kept. Forget server removes it; a restart of the connector tries again."
        : "This device was revoked on the Hub and its key was deleted here. Terminals keep running in Local mode; pair again with a new code to reconnect.";
    case "auth_required":
      if (errorCode(s) === "server_identity_changed") return "The server's identity changed since pairing: it may be a different server. Nothing more was sent. Check the address, then pair again.";
      if (errorCode(s) === "no_key") return "This device's key is missing from the key store. Pair again with a new code from the Hub.";
      if (errorCode(s) === "credential_expired") return "This device's credential expired. Pair again with a new code from the Hub.";
      return "The Hub refused this computer's credential. Pair again with a new code from the Hub.";
    case "server_disabled": return `${hub} has desktop connections turned off. The connector tries again every 5 minutes.`;
    case "identity_conflict": return "Another device or machine on the Hub claims this computer's identity. Resolve it on the Hub.";
    case "update_needed": return "The Hub needs a newer connector. Update OpTermix on this computer.";
    case "denied": return "The Hub's owner denied this request. Nothing changed here; you can pair again with a new code.";
    case "expired": return "The pairing request expired before anyone approved it. Get a new code on the Hub and pair again.";
    case "error":
      if (errorCode(s) === "claimed") return "The Hub approved this computer, but the answer was lost on the way. Remove it on the Hub, then pair again.";
      if (errorCode(s) === "no_secure_store") return `No secure key store answered. ${errorText(s)}`;
      if (errorCode(s) === "no_core") return "The connector can't find herdr-core on this computer.";
      return errorText(s) || "The connector stopped with an error.";
    default: return errorText(s);
  }
}

/** Paired: device.json exists (the CLI says so), or the status names this computer's machine. */
export function isPaired(s) {
  if (!s) return false;
  if (typeof s.paired === "boolean") return s.paired;
  return Boolean(s.machine_id) && !["local", "pairing_pending", "denied", "expired"].includes(s.state);
}

/** The last JSON object a connector command printed, as {ok, json} or {ok:false, code, message}. */
export function parseResult(r) {
  const first = (s) => String(s ?? "").split(/\r?\n/).map((l) => l.trim()).find(Boolean) ?? "";
  const lines = String(r?.stdout ?? "").split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  let json = null;
  for (let i = lines.length - 1; i >= 0 && !json; i--) {
    try {
      const v = JSON.parse(lines[i]);
      if (v && typeof v === "object" && !Array.isArray(v)) json = v;
    } catch {}
  }
  if (!json) return { ok: false, code: r?.code === 2 ? "usage" : "bad_output", message: first(r?.stderr) || first(r?.stdout) || `exit code ${r?.code}` };
  if (json.ok === false || r.code !== 0) return { ok: false, code: String(json.error?.code ?? "error"), message: String(json.error?.message ?? `exit code ${r.code}`), json };
  return { ok: true, json };
}

/** A Hub address as the connector takes it; `loopback` when plain http may be allowed. */
export function hubAddress(raw) {
  let s = String(raw ?? "").trim().replace(/\/+$/, "");
  if (!s) return { error: "Enter the Hub's address, like https://hub.example.com" };
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(s)) s = `https://${s}`;
  const m = /^(https?):\/\/(\[[0-9a-fA-F:.]+\]|[A-Za-z0-9.-]+)(?::(\d{1,5}))?(\/[^\s]*)?$/.exec(s);
  if (!m) return { error: "That isn't a Hub address. Use https://, a host name and an optional port." };
  const host = m[2].toLowerCase();
  const loopback = host === "localhost" || host === "[::1]" || /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host);
  return { url: s, scheme: m[1].toLowerCase(), host, loopback };
}

const CODE_FORMAT = "The pairing code is 10 letters and digits, like K7QP2-M9XRD.";

/** A pairing code as the Hub shows it (10 characters, like K7QP2-M9XRD). The same check as the
 * connector's (rea-protocol ids.rs: Crockford base32, I and L read as 1, O as 0), so the only
 * `bad_code` a pairing gets back is the Hub's own (a wrong code). */
export function codeProblem(raw) {
  const c = String(raw ?? "").replace(/[\s-]/g, "").toUpperCase().replace(/[IL]/g, "1").replace(/O/g, "0");
  if (!c) return "Enter the pairing code shown on the Hub.";
  if (!/^[0-9A-Z]{10}$/.test(c)) return CODE_FORMAT;
  if (c.includes("U")) return `${CODE_FORMAT} Hub codes never contain the letter U: check the code.`;
  return null;
}

// Shared preferences (rea-protocol wire_sync.rs) and what never syncs (HUB-ARCHITECTURE).
export const SYNCED_PREFS = ["theme", "appearance", "colors", "font", "font_weight", "font_weight_bold", "font_ligatures", "terminal_line_height", "terminal_cell_width", "ui_font", "copy_on_select", "pane_scrollbars", "minimum_contrast", "favorites"];
export const LOCAL_ONLY = ["zoom", "core", "font_size", "sounds", "option_as_alt", "terminal_scroll_speed", "telemetry", "clipboard_write", "view.json", "window.json", "layouts", "keys.json"];

export const SYNC_TOPICS = [
  ["prefs", "Preferences", "The shared settings listed under Shared preferences."],
  ["theme", "Theme", "Theme, light or dark, and colors."],
  ["fonts", "Fonts", "Terminal and interface fonts, weights and ligatures."],
  ["terminal", "Terminal look", "Line height, cell width, scrollbars, contrast and copy on select."],
];

// Local consent (DEVICE-PAIRING 6): view and layout_edit on after pairing, the rest off.
export const CAPABILITIES = [
  ["view", "See and watch", "See this computer's spaces, tabs and terminals, and watch terminals. Nobody can type."],
  ["layout_edit", "Arrange", "Rename, move and arrange spaces, tabs and panes."],
  ["control", "Take control and type", "Another device takes control of a terminal and types into it. Off until you turn it on."],
  ["start", "Start terminals", "Start new terminals, only in folders under the start roots below. Off until you turn it on."],
  ["end", "End terminals", "End running terminals. Off until you turn it on."],
  ["files", "Files", "Browse and change files inside the roots below. Files and folders whose names start with '.' (.git, .config, .bashrc...) are read-only from the Hub. Off until you turn it on."],
  ["git", "Git", "See git repositories inside the roots below: status, changes, branches and worktrees. Read-only. Off until you turn it on."],
  // S14 narrowing (2026-11-28): git writes are a separate consent; a policy without the key is off.
  ["git_write", "Git: commits and branches", "Stage, unstage and commit, and make new worktrees and branches, inside the roots below (also needs Git). Off until you turn it on."],
  ["agent_answer", "Answer agents", "Answer an agent's question from another device (also needs Take control). Off until you turn it on."],
];

// OpTermix 0.11.0: Get the apps. Every app is a file of one release on GitHub; the names are
// the packagers' own and are pinned for the web app, the Android app and this page by
// protocol/rea-protocol/fixtures/downloads/files.json.
export const RELEASES = "https://github.com/iampmpksamy/OpTermix/releases";
const DOWNLOAD_NAMES = {
  windows_msi: (v) => `OpTermix-${v}-x64.msi`,
  windows_zip: (v) => `OpTermix-${v}-x64.zip`,
  linux_deb: (v) => `optermix_${v}_amd64.deb`,
  linux_tar: (v) => `OpTermix-${v}-linux-x86_64.tar.gz`,
  android_apk: (v) => `OpTermix-${v}.apk`,
};
/** The address of one file of release `version`, or the newest release's page when the version is not a plain x.y.z. */
export function downloadUrl(file, version) {
  const v = typeof version === "string" ? version : "";
  return /^\d{1,4}\.\d{1,4}\.\d{1,4}$/.test(v) && Object.hasOwn(DOWNLOAD_NAMES, file) ? `${RELEASES}/download/v${v}/${DOWNLOAD_NAMES[file](v)}` : `${RELEASES}/latest`;
}
export const DOWNLOADS = [
  ["windows_msi", "Windows", "x64 · installer (.msi)"],
  ["windows_zip", "Windows, portable", "x64 · .zip: nothing is installed"],
  ["linux_deb", "Linux", "Ubuntu 24.04, x86-64 · package (.deb)"],
  ["linux_tar", "Linux, portable", "x86-64 · .tar.gz"],
  ["android_apk", "Android", "Phones and tablets with Android 13 or later · .apk. Pair it by scanning the QR code on your Hub's Pair a device page."],
];

export const PAGES = [
  ["account", "Account"],
  ["server", "Server connection"],
  ["devices", "My devices"],
  ["machines", "Machines"],
  ["sync", "Synchronization"],
  ["prefs", "Shared preferences"],
  ["security", "Security"],
  ["audit", "Audit history"],
  ["diagnostics", "Diagnostics"],
  ["privacy", "Privacy"],
  ["apps", "Get the apps"],
];

const KEY_STORES = { "secret-service": "the Secret Service (GNOME Keyring or KWallet)", credman: "Windows Credential Manager", file: "a key file (weaker: anyone who can read your files can copy it)" };

// Human text for the connector's error codes (cli.rs, pairing.rs).
const ERRORS = {
  not_installed: "The connector (optermix-connector) isn't installed beside OpTermix.",
  bad_url: "That Hub address can't be used. Use https://, or plain http only to this computer.",
  // The Hub's 403 (code hash mismatch); a malformed code never leaves this page (codeProblem).
  bad_code: "The Hub didn't accept this pairing code. Check it, or get a new one on the Hub: after 5 wrong codes the Hub closes pairing.",
  bad_name: "Enter a device name.",
  already_paired: "This computer is already paired. Forget the server first.",
  // `tls` is a CA file the connector can't use; a failed handshake (an unknown issuer, say) comes
  // back as `unreachable` with "TLS with <host> failed" and is shown with this text too.
  tls: "The Hub's certificate couldn't be verified, or the chosen CA file can't be used. A Hub on your network with its own certificate authority needs its CA file (PEM).",
  unreachable: "The Hub didn't answer. Check the address and your connection.",
  // Not an error code: a failed TLS handshake that isn't about the certificate.
  tls_failed: "A secure (TLS) connection with that address couldn't be made. Check the address and port.",
  bad_hub: "That address answered, but not as an OpTermix Hub.",
  update_needed: "The Hub speaks a newer protocol. Update OpTermix on this computer.",
  pairing_closed: "Pairing isn't open on the Hub. On the Hub, open Devices and choose Pair a device.",
  // The pairing window closed between the probe and the request (the Hub's 404 not_found).
  not_found: "Pairing isn't open on the Hub. On the Hub, open Devices and choose Pair a device.",
  refused: "The Hub refused the pairing request.",
  core_unavailable: "This computer's herdr-core didn't answer.",
  no_secure_store: "No secure key store is available on this computer.",
  rate_limited: "Too many attempts. Wait a few minutes, then try again.",
  nonce_seen: "The Hub saw this request already. Try again.",
  key_in_use: "The Hub already knows this key. Forget the server, then pair again.",
  bad_signature: "The Hub refused the request's signature.",
  stale_timestamp: "This computer's clock is more than 2 minutes off. Fix the clock, then try again.",
  not_running: "The connector isn't running.",
  timeout: "The connector didn't finish within 15 seconds.",
  invalid_policy: "policy.json can't be read. Turn remote access off or on to replace it.",
  // `prefs resolve` (S12).
  no_conflict: "That preference has no conflict any more: it was settled meanwhile.",
  not_done: "The connector hasn't applied that choice yet. Look again in a moment.",
  not_applied: "settings.json couldn't be changed (it's missing, isn't valid JSON, names that setting twice, or can't be written). Fix the file, then choose again.",
  // S12 review round 3: the file was edited after the conflict was listed; nothing was written.
  changed: "settings.json changed after that conflict was listed, so nothing was written. Look at the conflict again, then choose.",
};

// Open item 8: the connector sends no Cloudflare Access headers while probing or pairing, so a
// Hub behind Access answers GET /api/v2/hub with a redirect to its sign-in page, 401 or 403.
export const ACCESS_HINT = "If this Hub is behind Cloudflare Access: pairing through Access isn't supported yet. Pair over your network or an address without Access.";
export const behindAccess = (r) => r?.code === "bad_hub" && /answered (30[1278]|401|403)\b/.test(String(r.message ?? ""));

/** A certificate problem: `tls`, or the connector's `unreachable` for a TLS handshake that
 * refused the Hub's certificate (tls.rs: "TLS with <host> failed: invalid peer certificate: UnknownIssuer"). */
export const tlsFailure = (r) => r?.code === "tls" || (r?.code === "unreachable" && /certificate/i.test(String(r.message ?? "")));
/** Any other failed handshake ("TLS with <host> failed: received corrupt message", say: no TLS there). */
const tlsOther = (r) => r?.code === "unreachable" && !tlsFailure(r) && /TLS with .* failed/i.test(String(r.message ?? ""));

// `probe` doesn't read device.json, so a test from the paired Server page goes without the CA
// file chosen at pairing (the link itself uses it).
export const PAIRED_CA_NOTE = "If you chose a CA file when pairing: this test doesn't use it yet, while the connector's own link does.";

const ago = (ms) => {
  if (!ms) return "never";
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 5) return "just now";
  if (s < 60) return `${s} s ago`;
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  return new Date(ms).toLocaleString();
};

const countdown = (expires) => {
  const left = Math.max(0, Math.floor((Number(expires) - Date.now()) / 1000));
  return `${String(Math.floor(left / 60)).padStart(2, "0")}:${String(left % 60).padStart(2, "0")}`;
};

const short = (s, n = 160) => { const t = String(s ?? ""); return t.length > n ? `${t.slice(0, n - 1)}…` : t; };
const base = (p) => String(p).split(/[\\/]/).filter(Boolean).pop() ?? String(p);
const pretty = (v) => (v === undefined ? "not synced yet" : short(typeof v === "string" ? v : JSON.stringify(v), 80));

export class Ecosystem {
  constructor() {
    this.status = null; // the last status (CLI `status`, or status.json between calls)
    this.installed = null; // false when the connector program isn't there
    this.version = null;
    this.policy = null;
    this.rootWarnings = []; // the connector's warnings about the shared folders (S14 review round 4)
    this.registry = null;
    this.applied = null; // prefs-applied.json {revs, values}
    this.page = "account";
    this.busy = null;
    this.message = null; // {ok, text}
    this.probed = null; // {ok, json} or {ok:false, code, message}
    this.confirm = null; // "forget"
    this.plan = null; // repair --dry-run
    this.audit = null;
    this.log = null;
    this.needFileStore = false;
    this.showForm = false; // "Pair again" after a final answer
    this.insecure = false;
    this.caFile = null;
    this.shown = false;
    this.watching = false;
    this.ticks = 0;
    this.urlInput = InputState.new({ placeholder: "https://hub.example.com" });
    this.codeInput = InputState.new({ placeholder: "K7QP2-M9XRD" });
    this.nameInput = InputState.new({ placeholder: "This computer's name" });
    for (const input of [this.urlInput, this.codeInput, this.nameInput]) input.on("change", (_e, cx) => cx.notify());
    this.codeInput.on("submit", (_e, cx) => this.pair(cx));
  }

  dir() {
    return `${appHome()}/connector`;
  }

  // Life -------------------------------------------------------------------

  /** The section is shown: read everything, then follow status.json. */
  open(cx) {
    this.shown = true;
    if (checking()) return; // `herdr-app check` runs init for real: start nothing
    cx.spawn(async (cx) => {
      await this.refresh(true);
      if (!this.nameInput.value()) await this.defaultName();
      cx.notify();
      this.follow(cx);
    });
  }

  close() {
    this.shown = false;
    this.watch?.cancel();
    this.watch = null;
  }

  /** Called every second while the section is shown (the countdown, and a status check every 5 s). */
  tick(cx) {
    if (!this.shown || checking()) return;
    this.ticks++;
    if (!this.watching && this.installed !== false && this.ticks % 2 === 0) {
      cx.spawn(async (cx) => {
        await this.readFiles();
        cx.notify();
        this.follow(cx);
      });
    }
    if (this.ticks % 5 === 0 && !this.busy && !this.refreshing) {
      cx.spawn(async (cx) => {
        await this.refresh(false);
        cx.notify();
      });
    }
    if (this.status?.state === "pairing_pending") cx.notify();
  }

  /** Watches connector/ (status.json, registry.json, policy.json) while the section is shown. */
  follow(cx) {
    if (this.watching || !this.shown || this.installed === false) return;
    this.watching = true;
    cx.spawn(async (cx) => {
      try {
        while (this.shown) {
          const w = watchFolder(this.dir());
          this.watch = w;
          const changed = await w;
          this.watch = null;
          // [] is a cancelled or reclaimed watch: tick() takes over until the next follow().
          if (!this.shown || !changed?.length) break;
          await this.readFiles();
          cx.notify();
        }
      } catch {
        // No connector/ folder yet (Local mode): tick() reads status.json every 2 s instead.
      }
      this.watching = false;
    });
  }

  async defaultName() {
    try {
      const r = await exec("hostname", [], { timeout: TIMEOUT });
      const name = r.code === 0 ? String(r.stdout).trim().split(/\r?\n/)[0].slice(0, 64) : "";
      if (name && !this.nameInput.value()) this.nameInput.set_value(name);
    } catch {}
  }

  // The connector ----------------------------------------------------------

  /** One connector command for this app home, with --json and the 15 s limit. */
  async call(args) {
    let r;
    try {
      r = await exec(CONNECTOR, ["--home", appHome(), ...args, "--json"], { timeout: TIMEOUT });
    } catch (e) {
      const text = String(e?.message ?? e);
      if (/no such file|not found|cannot find|os error 2\b|os error 3\b/i.test(text)) {
        this.installed = false;
        return { ok: false, code: "not_installed", message: ERRORS.not_installed };
      }
      return { ok: false, code: /took longer/.test(text) ? "timeout" : "exec_failed", message: short(text) };
    }
    this.installed = true;
    return parseResult(r);
  }

  /** `status`, `version` once, `policy get` when paired, and the files. */
  async refresh(full) {
    if (this.refreshing) return;
    this.refreshing = true;
    try {
      const s = await this.call(["status"]);
      if (s.ok) this.status = s.json;
      else if (s.code === "not_installed") this.status = null;
      if (this.installed && (full || !this.version)) {
        const v = await this.call(["version"]);
        if (v.ok) this.version = v.json;
      }
      if (this.installed && isPaired(this.status)) {
        const p = await this.call(["policy", "get"]);
        if (p.ok) {
          this.policy = p.json.policy ?? null;
          this.rootWarnings = Array.isArray(p.json.warnings) ? p.json.warnings.map(String) : [];
        }
      }
      if (this.installed) await this.readFiles(true);
    } finally {
      this.refreshing = false;
    }
  }

  async readJson(name) {
    try {
      const text = await readTextFile(`${this.dir()}/${name}`);
      if (text == null) return null;
      const v = JSON.parse(text);
      return v && typeof v === "object" ? v : null;
    } catch {
      return null;
    }
  }

  /** status.json between `status` calls (it keeps running/paired from the last call), registry.json and prefs-applied.json. */
  async readFiles(skipStatus) {
    if (!skipStatus) {
      const s = await this.readJson("status.json");
      if (s) {
        const last = this.status;
        const keep = last ? { running: last.running, paired: last.paired, key_store: last.key_store, autostart: last.autostart } : {};
        // The CLI's verdict on the daemon (its lock file) holds until the next `status`, as in
        // cli.rs status_value: after a crash status.json still says online. A pid the last
        // `status` didn't see is a daemon that started since (every daemon writes its pid).
        const started = s.pid != null && s.pid !== last?.pid;
        const running = started ? true : keep.running;
        const stale = running === false && ["online", "connecting"].includes(s.state);
        this.status = { ...keep, ...s, running, stale, ...(stale ? { state: "offline" } : {}) };
        if (["local", "denied", "expired"].includes(s.state)) this.status.paired = false;
        if (["online", "connecting"].includes(s.state)) this.status.paired = true;
      }
    }
    this.registry = await this.readJson("registry.json");
    this.applied = await this.readJson("prefs-applied.json");
  }

  /** Runs one connector command for a button; `done(result, cx)` acts on its answer. */
  act(cx, name, args, done) {
    if (this.busy) return;
    this.busy = name;
    this.message = null;
    cx.notify();
    cx.spawn(async (cx) => {
      let r;
      try {
        r = await this.call(args);
        await done?.(r, cx);
        if (!r.ok && !this.message) this.message = { ok: false, text: this.errorText(r) };
      } catch (e) {
        this.message = { ok: false, text: short(e?.message ?? e) };
      }
      this.busy = null;
      await this.refresh(false);
      // The audit list on screen follows what the command recorded.
      if (this.page === "audit" && name !== "audit" && Array.isArray(this.audit)) {
        const a = await this.call(["audit", "tail", "--n", "200"]);
        if (a.ok) this.audit = Array.isArray(a.json.lines) ? a.json.lines : [];
      }
      cx.notify();
      // Pairing creates connector/: follow it from now on.
      this.follow(cx);
    });
  }

  errorText(r) {
    let known = tlsFailure(r) ? ERRORS.tls : tlsOther(r) ? ERRORS.tls_failed : ERRORS[r.code];
    // The connector's own bad_code (a code it can't read); codeProblem keeps it from happening.
    if (r.code === "bad_code" && !/refused/.test(String(r.message ?? ""))) known = CODE_FORMAT;
    if (!known) return short(r.message || r.code);
    const text = r.message && r.code !== "not_installed" ? `${known} (${short(r.message, 140)})` : known;
    return behindAccess(r) ? `${text} ${ACCESS_HINT}` : text;
  }

  // Pairing ----------------------------------------------------------------

  probeArgs(url) {
    const a = hubAddress(url);
    if (a.error) return { error: a.error };
    if (a.scheme === "http" && !a.loopback) return { error: "Plain http is only for a Hub on this computer. Use https://." };
    const args = ["probe", "--hub", a.url];
    if (this.caFile) args.push("--ca-file", this.caFile);
    if (a.scheme === "http" && (this.insecure || isPaired(this.status))) args.push("--allow-insecure-loopback");
    if (a.scheme === "http" && !this.insecure && !isPaired(this.status)) return { error: "Plain http to this computer is for test Hubs only: turn on “Allow plain http to this computer” first." };
    return { args, address: a };
  }

  probe(cx, url) {
    const p = this.probeArgs(url ?? this.urlInput.value());
    if (p.error) {
      this.probed = { ok: false, code: "bad_url", message: p.error };
      cx.notify();
      return;
    }
    this.probed = null;
    const paired = isPaired(this.status);
    this.act(cx, "probe", p.args, (r) => {
      const note = paired && !this.caFile && tlsFailure(r) ? ` ${PAIRED_CA_NOTE}` : "";
      this.probed = r.ok ? r : { ...r, message: `${this.errorText(r)}${note}` };
      // Shown with the probe, not twice.
      if (!r.ok) this.message = { ok: false, text: "" };
    });
  }

  pair(cx, fileStore = false) {
    const a = hubAddress(this.urlInput.value());
    const code = this.codeInput.value().trim();
    const name = this.nameInput.value().trim();
    const problem = a.error
      ?? (a.scheme === "http" && !a.loopback ? "Plain http is only for a Hub on this computer. Use https://." : null)
      ?? (a.scheme === "http" && !this.insecure ? "Plain http to this computer is for test Hubs only: turn on “Allow plain http to this computer” first." : null)
      ?? codeProblem(code)
      ?? (!name ? "Enter a device name." : name.length > 64 ? "The device name is 64 characters or fewer." : null);
    if (problem) {
      this.message = { ok: false, text: problem };
      cx.notify();
      return;
    }
    const args = ["pair", "--hub", a.url, "--code", code, "--name", name];
    if (this.caFile) args.push("--ca-file", this.caFile);
    if (fileStore) args.push("--key-store", "file");
    if (a.scheme === "http") args.push("--allow-insecure-loopback");
    this.act(cx, "pair", args, (r) => {
      if (r.ok) {
        // The code worked once; it is not kept anywhere.
        this.codeInput.set_value("");
        this.needFileStore = false;
        this.showForm = false;
        this.message = null;
      } else if (r.code === "no_secure_store") {
        this.needFileStore = true;
      }
    });
  }

  cancelPairing(cx) {
    this.act(cx, "cancel", ["forget"], (r) => {
      if (r.ok) this.message = { ok: true, text: "Pairing cancelled. Nothing changed on this computer." };
    });
  }

  pairAgain(cx) {
    this.showForm = true;
    this.message = null;
    this.probed = null;
    cx.notify();
  }

  async pickCa(cx) {
    try {
      const files = await pickFiles({ prompt: "Use" });
      if (files?.length) this.caFile = files[0];
    } catch (e) {
      this.message = { ok: false, text: short(e?.message ?? e) };
    }
    cx.notify();
  }

  // Paired -----------------------------------------------------------------

  setPolicy(cx, key, value) {
    this.act(cx, `policy:${key}`, ["policy", "set", `${key}=${value}`], (r) => {
      if (r.ok && r.json.policy) this.policy = r.json.policy;
      // S14 review rounds 3 and 4: what sharing these folders lets Files and Git do, shown as
      // warnings next to the roots (not as a passing message), for every change of the policy.
      if (r.ok && Array.isArray(r.json.warnings)) this.rootWarnings = r.json.warnings.map(String);
    });
  }

  remoteAccess(cx, on) {
    this.act(cx, on ? "enable" : "disable", [on ? "enable" : "disable"], (r) => {
      if (r.ok) this.message = { ok: true, text: on ? "Remote access is on." : "Remote access is off. Terminals keep running here." };
    });
  }

  /** `forget`; `again` ("Pair again" on a refused credential) then shows the form for the same Hub. */
  forget(cx, again = false) {
    const url = this.status?.hub?.url;
    this.confirm = null;
    this.act(cx, "forget", ["forget"], (r) => {
      if (!r.ok) return;
      const hub = r.json.hub;
      const keys = r.json.keys_deleted === false ? " The device key couldn't be removed from the key store yet; Forget server again removes it." : "";
      const next = again ? " Get a new pairing code on the Hub and enter it below." : " Terminals keep running here in Local mode.";
      this.message = { ok: true, text: `This computer left the Hub${hub && hub.revoked === false ? " (the Hub wasn't told; remove it there too)" : ""}.${next}${keys}` };
      this.policy = null;
      this.rootWarnings = [];
      this.registry = null;
      this.page = "account";
      if (again) {
        this.showForm = true;
        this.probed = null;
        if (url && !hubAddress(url).error) this.urlInput.set_value(url);
      }
    });
  }

  /** A paired state that only a new pairing ends: a refused or expired credential, a changed
   * server identity, a missing key, or an unproven revocation (DEVICE-PAIRING 9). */
  needsPairAgain(s) {
    return s?.state === "auth_required" || (s?.state === "revoked" && errorCode(s) === "revoked_unconfirmed");
  }

  repair(cx, dry) {
    this.act(cx, dry ? "repair-plan" : "repair", dry ? ["repair", "--dry-run"] : ["repair"], (r) => {
      if (!r.ok) return;
      if (dry) this.plan = Array.isArray(r.json.would) ? r.json.would : [];
      else {
        this.plan = null;
        this.message = { ok: true, text: "Repair asked for: documents re-read and a fresh snapshot sent. Nothing was removed." };
      }
    });
  }

  /** Shared preferences (S12): a connector that lists "prefs" in `version` resolves conflicts
   *  (`prefs resolve --key <k> --use server|local`); an older one gets the buttons disabled. */
  prefsSupported() {
    const f = this.version?.features;
    return Array.isArray(f) && f.includes("prefs");
  }

  resolve(cx, key, use) {
    if (!this.prefsSupported()) return;
    this.act(cx, `resolve:${key}`, ["prefs", "resolve", "--key", key, "--use", use], (r) => {
      if (r.ok) this.message = { ok: true, text: use === "server" ? `${key}: the server's value is used.` : `${key}: this computer's value is used.` };
    });
  }

  roots() {
    return Array.isArray(this.policy?.roots) ? this.policy.roots : [];
  }

  startRoots() {
    return Array.isArray(this.policy?.start_roots) ? this.policy.start_roots : [];
  }

  async addRoot(cx, which) {
    let folder;
    try {
      folder = await pickFolder({ prompt: "Allow" });
    } catch (e) {
      this.message = { ok: false, text: short(e?.message ?? e) };
      cx.notify();
      return;
    }
    if (!folder) return;
    if (which === "start") {
      if (this.startRoots().includes(folder)) return;
      this.setPolicy(cx, "start_roots", JSON.stringify([...this.startRoots(), folder]));
      return;
    }
    const used = new Set(this.roots().map((r) => r.id));
    let n = 1;
    while (used.has(`r${n}`)) n++;
    const next = [...this.roots().map(({ id, label, path }) => ({ id, label, path })), { id: `r${n}`, label: base(folder).slice(0, 64), path: folder }];
    this.setPolicy(cx, "roots", JSON.stringify(next));
  }

  removeRoot(cx, which, value) {
    if (which === "start") this.setPolicy(cx, "start_roots", JSON.stringify(this.startRoots().filter((p) => p !== value)));
    else this.setPolicy(cx, "roots", JSON.stringify(this.roots().filter((r) => r.id !== value).map(({ id, label, path }) => ({ id, label, path }))));
  }

  loadAudit(cx) {
    this.act(cx, "audit", ["audit", "tail", "--n", "200"], (r) => {
      if (r.ok) this.audit = Array.isArray(r.json.lines) ? r.json.lines : [];
    });
  }

  loadLog(cx) {
    cx.spawn(async (cx) => {
      const path = `${this.dir()}/connector.log`;
      // Lines start with a millisecond timestamp (log.rs): shown as local time.
      const when = (l) => l.replace(/^(\d{13}) /, (_m, ms) => `${new Date(Number(ms)).toLocaleString()} `);
      const tail = (text) => text.split(/\r?\n/).filter(Boolean).slice(-60).map(when);
      try {
        const text = await readTextFile(path);
        this.log = text == null ? { lines: [], note: "No connector.log yet." } : { lines: tail(text) };
      } catch (e) {
        const why = short(e?.message ?? e, 100);
        // readTextFile stops at 1 MiB and the connector rotates its log at 5 MiB: in between,
        // `tail` (no shell; not on Windows) reads the end.
        let lines = null;
        if (/exceeds/i.test(why) && window()?.platform !== "windows") {
          try {
            const r = await exec("tail", ["-n", "60", path], { timeout: TIMEOUT });
            if (r.code === 0) lines = tail(String(r.stdout ?? ""));
          } catch {}
        }
        this.log = lines ? { lines, note: "The last 60 lines (connector.log is over 1 MiB)." } : { lines: [], note: `connector.log can't be shown here (${why}). It is in ${this.dir()}.` };
      }
      cx.notify();
    });
  }

  /** A Hub page in the browser: only the paired Hub's own address. */
  openHub(path = "") {
    const url = this.status?.hub?.url;
    const a = hubAddress(url);
    if (!url || a.error || a.url !== url.replace(/\/+$/, "")) return;
    const target = `${a.url}${path}`;
    const p = window()?.platform;
    const [cmd, args] = p === "windows" ? ["rundll32", ["url.dll,FileProtocolHandler", target]] : p === "macos" ? ["open", [target]] : ["xdg-open", [target]];
    exec(cmd, args, { timeout: TIMEOUT }).catch(() => {});
  }

  /** Opens a file or the newest page of the project's releases in the browser. Nothing else is ever opened from here. */
  openRelease(url) {
    if (typeof url !== "string" || !(url === `${RELEASES}/latest` || url.startsWith(`${RELEASES}/download/v`))) return;
    const p = window()?.platform;
    const [cmd, args] = p === "windows" ? ["rundll32", ["url.dll,FileProtocolHandler", url]] : p === "macos" ? ["open", [url]] : ["xdg-open", [url]];
    exec(cmd, args, { timeout: TIMEOUT }).catch(() => {});
  }

  /** Keyboard focus back on the Settings window, so Esc reaches it (and closes a question first). */
  refocus() {
    this.ui?.handle?.focus?.();
  }

  /** A question on screen that Esc closes before the Settings overlay: Forget (or Pair again), or the repair plan. */
  question() {
    return Boolean(this.confirm || this.plan);
  }

  /** Esc first closes the open question (main.js routes the host's `overlay.close` here). */
  escape(cx) {
    if (!this.question()) return false;
    this.confirm = null;
    this.plan = null;
    cx.notify();
    return true;
  }

  // Pieces -----------------------------------------------------------------

  tone(t, tone) {
    return { ok: t.ansi2, working: t.working, warn: t.working, bad: t.blocked, neutral: t.muted }[tone] ?? t.muted;
  }

  chip(t, c, i) {
    const color = this.tone(t, c.tone);
    return h_flex().id(`eco-chip-${i}`).gap(6).px(9).py(3).rounded(10).items_center().border_1().border_color(t.border).bg(t.raised)
      .child(div().w(7).h(7).rounded(4).bg(color))
      .child(div().text_size(12).text_color(t.foreground).child(c.label));
  }

  primary(t, id, label, onClick) {
    return div().id(id).px(14).py(6).rounded(7).cursor_pointer().bg(t.accent).text_color(t.accent_foreground).text_size(13).font_semibold()
      .hover((s) => s.opacity(0.9)).on_click(onClick).child(label);
  }

  /** A button that can't be used, with the reason on hover and beside it. */
  off(t, id, label, reason) {
    return div().id(id).px(12).py(5).rounded(7).border_1().border_color(t.border).bg(t.raised).text_size(13).text_color(t.dim)
      .opacity(0.55).cursor_not_allowed().disabled(true).tooltip(reason).child(label);
  }

  /** A button, or "…" while its command runs. */
  btn(t, ui, id, label, action, onClick) {
    if (this.busy === action) return div().px(12).py(5).text_size(13).text_color(t.dim).child(`${label}…`);
    if (this.busy) return this.off(t, id, label, "Another connector command is running.");
    return ui.button(t, id, label, onClick);
  }

  input(t, state, id) {
    return Input.new(state).flex_1().min_w(0).h(32).px(10).rounded(7).border_1().border_color(t.input).bg(t.background).text_size(13).text_color(t.foreground);
  }

  note(t, text, color) {
    return div().pt(8).text_size(12.5).line_height("18px").text_color(color ?? t.dim).child(text);
  }

  facts(t, rows) {
    return v_flex().w_full().gap(4).p(10).rounded(8).border_1().border_color(t.border).bg(t.background)
      .children(rows.filter(([, v]) => v !== null && v !== undefined && v !== "").map(([k, v]) => h_flex().gap(10).items_center()
        .child(div().w(150).flex_none().text_size(12).text_color(t.dim).child(k))
        .child(div().flex_1().min_w(0).text_size(12.5).text_color(t.foreground).child(String(v)))));
  }

  messageLine(t) {
    if (!this.message?.text) return null;
    return div().id("eco-message").py(8).text_size(12.5).line_height("18px").text_color(this.message.ok ? t.ansi2 : t.blocked).child(this.message.text);
  }

  fingerprint(t, fpr) {
    const groups = String(fpr ?? "").split("-").filter(Boolean);
    return h_flex().id("eco-fingerprint").gap(8).flex_wrap()
      .children(groups.map((g, i) => div().id(`eco-fpr-${i}`).px(8).py(4).rounded(6).border_1().border_color(t.border).bg(t.raised)
        .font_family("JetBrains Mono").text_size(15).font_semibold().text_color(t.foreground).child(g)));
  }

  // Render -----------------------------------------------------------------

  /** The status as shown. `disable` with no daemon running writes only policy.json (status.json
   * keeps saying offline), and the daemon reads a missing or broken policy.json as remote access
   * off: either way remote access is off, which the page says. */
  shownStatus() {
    const s = this.status;
    if (s && this.policy?.remote_access === false && ["online", "connecting", "offline"].includes(s.state)) return { ...s, state: "disabled", error: null, stale: false, held: null };
    return s;
  }

  render(t, ui, cx) {
    this.ui = ui;
    const s = this.shownStatus();
    const paired = isPaired(s);
    const body = v_flex().w_full().id("eco");
    body.child(ui.heading(t, "Ecosystem"));
    if (this.installed === false) {
      return body
        .child(h_flex().gap(6).pb(6).child(this.chip(t, { label: "Local mode", tone: "neutral" }, 0)))
        .child(this.note(t, "The connector (optermix-connector) isn't installed beside OpTermix, so this computer works in Local mode only. Install an OpTermix package that includes it to pair with a Hub."))
        .child(this.privacy(t, true))
        .child(this.appsLink(t, ui, s));
    }
    if (!paired) return body.child(this.unpaired(t, ui, cx, s)).child(this.appsLink(t, ui, s));
    return body
      .child(this.header(t, ui, s))
      .child(this.messageLine(t) ?? div())
      .child(this.tabs(t))
      .child(this.pageBody(t, ui, cx, s));
  }

  header(t, ui, s) {
    const hub = s.hub ?? {};
    const sub = [hub.version ? `Hub ${hub.version}` : null, s.protocol ? `protocol ${s.protocol}` : null, `last sync ${ago(s.last_sync_ms)}`].filter(Boolean).join(" · ");
    const disabled = s.state === "disabled" || this.policy?.remote_access === false;
    const again = this.needsPairAgain(s);
    return v_flex().w_full().gap(8).pb(10).border_b(1).border_color(t.border)
      .child(h_flex().gap(10).items_center().flex_wrap()
        .child(v_flex().flex_1().min_w(0).gap(2)
          .child(div().text_size(15).font_semibold().text_color(t.foreground).child(hub.name || "OpTermix Hub"))
          .child(div().text_size(12).text_color(t.dim).child(hub.url || "")))
        .child(h_flex().gap(6).children(statusChips(s).map((c, i) => this.chip(t, c, i)))))
      .child(div().text_size(12).text_color(t.dim).child(sub))
      .child(div().text_size(12.5).line_height("18px").text_color(t.muted).child(explain(s, hub.name)))
      .child(h_flex().gap(8).pt(2)
        .when(again, (h) => h.child(this.busy ? this.off(t, "eco-pair-again", "Pair again…", "Another connector command is running.")
          : this.primary(t, "eco-pair-again", "Pair again…", (_e, cx) => { this.confirm = "pair-again"; this.page = "server"; this.refocus(); cx.notify(); })))
        .child(disabled
          ? this.btn(t, ui, "eco-enable", "Connect again", "enable", (_e, cx) => this.remoteAccess(cx, true))
          : this.btn(t, ui, "eco-disconnect", "Disconnect", "disable", (_e, cx) => this.remoteAccess(cx, false)))
        .child(this.btn(t, ui, "eco-forget", "Forget server", "forget", (_e, cx) => { this.confirm = "forget"; this.page = "server"; this.refocus(); cx.notify(); })));
  }

  tabs(t) {
    return h_flex().id("eco-tabs").w_full().flex_wrap().gap(4).py(10)
      .children(PAGES.map(([id, title]) => {
        const on = id === this.page;
        return div().id(`eco-p-${id}`).px(10).py(4).rounded(6).cursor_pointer().text_size(12.5)
          .bg(on ? t.raised : "#00000000").text_color(on ? t.foreground : t.muted)
          .when(on, (el) => el.border_1().border_color(t.border))
          .hover((st) => st.bg(t.raised))
          .on_click((_e, cx) => {
            this.page = id;
            this.confirm = null;
            this.plan = null; // a question only stays while its page is shown (Esc closes it)
            this.refocus();
            if (id === "audit" && !this.audit && !this.busy) this.loadAudit(cx);
            if (id === "diagnostics" && !this.log) this.loadLog(cx);
            cx.notify();
          })
          .child(title);
      }));
  }

  pageBody(t, ui, cx, s) {
    switch (this.page) {
      case "server": return this.server(t, ui, s);
      case "devices": return this.devices(t, ui, s);
      case "machines": return this.machines(t, ui, s);
      case "sync": return this.sync(t, ui, s);
      case "prefs": return this.prefs(t);
      case "security": return this.security(t, ui, s);
      case "audit": return this.auditPage(t, ui);
      // What status.json and the CLI say, not the derived "Remote access off".
      case "diagnostics": return this.diagnostics(t, ui, this.status ?? s);
      case "privacy": return this.privacy(t, false);
      case "apps": return this.apps(t, ui, s);
      default: return this.account(t, ui, s);
    }
  }

  // Local mode and pairing ---------------------------------------------------

  unpaired(t, ui, cx, s) {
    const state = s?.state ?? "local";
    const final = ["denied", "expired", "revoked"].includes(state) || (state === "error" && errorCode(s) === "claimed");
    const el = v_flex().w_full()
      .child(h_flex().gap(6).pb(6).children(statusChips(s ?? { state: "local" }).map((c, i) => this.chip(t, c, i))));
    // A final answer explains itself in its card.
    if (!final || this.showForm) el.child(div().pb(10).text_size(12.5).line_height("18px").text_color(t.dim).child(explain(s, s?.hub?.name)));
    // What just happened (Forget, Cancel) goes on top; a problem with the form stays by its button.
    if (this.message?.ok) el.child(this.messageLine(t) ?? div());
    if (state === "pairing_pending") el.child(this.waiting(t, ui, s));
    else if (final && !this.showForm) el.child(this.finalAnswer(t, ui, s));
    else el.child(this.form(t, ui, s));
    return el.child((!this.message?.ok && this.messageLine(t)) || div()).child(this.privacy(t, true));
  }

  form(t, ui, s) {
    const a = hubAddress(this.urlInput.value());
    const httpLocal = !a.error && a.scheme === "http" && a.loopback;
    const probed = this.probed;
    const el = v_flex().w_full().gap(2).id("eco-form");
    el.child(this.field(t, "Hub URL", "The address of your OpTermix Hub.",
      h_flex().gap(8).items_center().child(this.input(t, this.urlInput, "eco-url")).child(this.btn(t, ui, "eco-test", "Test connection", "probe", (_e, cx) => this.probe(cx)))));
    if (probed) el.child(this.probeResult(t, probed));
    if (httpLocal) el.child(ui.row(t, "Allow plain http to this computer", "For a test Hub on this computer only. Nothing leaves this computer, but the connection isn't encrypted.",
      ui.toggle(t, "eco-insecure", this.insecure, (_e, cx) => { this.insecure = !this.insecure; cx.notify(); })));
    el.child(ui.row(t, "Certificate authority", this.caFile ? `Uses ${this.caFile}` : "Only for a Hub on your network with its own certificate authority (Caddy's internal CA, say).",
      h_flex().gap(6)
        .child(ui.button(t, "eco-ca", this.caFile ? "Change…" : "Choose CA file…", (_e, cx) => { cx.spawn(async (cx) => this.pickCa(cx)); }))
        .when(Boolean(this.caFile), (h) => h.child(ui.button(t, "eco-ca-clear", "Clear", (_e, cx) => { this.caFile = null; cx.notify(); })))));
    el.child(this.field(t, "Pairing code from the Hub", "On the Hub, open Devices and choose Pair a device. Each code works once.", this.input(t, this.codeInput, "eco-code")));
    el.child(this.field(t, "Device name", "Shown on the Hub and on your other devices.", this.input(t, this.nameInput, "eco-name")));
    el.child(v_flex().gap(3).mt(10).p(10).rounded(8).bg(t.raised)
      .child(div().text_size(13).text_color(t.foreground).child("Standalone mode keeps working while you pair"))
      .child(div().text_size(12.5).text_color(t.dim).child("Terminals and agents on this computer keep running. If you cancel, nothing changes.")));
    if (this.needFileStore) {
      el.child(v_flex().gap(6).mt(10).p(10).rounded(8).border_1().border_color(t.blocked)
        .child(div().text_size(12.5).line_height("18px").text_color(t.foreground).child("No secure key store (Secret Service or Credential Manager) answered, so the device key has nowhere safe to go. Unlock or install one and pair again, or keep the key in a file: weaker, because anyone who can read your files can copy it. The Hub shows such a device with a badge."))
        .child(h_flex().child(this.btn(t, ui, "eco-pair-file", "Pair with a key file", "pair", (_e, cx) => this.pair(cx, true)))));
    }
    el.child(h_flex().gap(8).pt(14).items_center()
      .child(this.busy === "pair" ? div().px(12).py(5).text_size(13).text_color(t.dim).child("Sending the request…") : this.busy ? this.off(t, "eco-pair", "Pair this computer", "Another connector command is running.") : this.primary(t, "eco-pair", "Pair this computer", (_e, cx) => this.pair(cx))));
    el.child(this.note(t, "After approval, a small connector on this computer dials out to the Hub. It never listens for incoming connections."));
    el.child(this.note(t, "A Hub behind Cloudflare Access: pairing through Access isn't supported yet. Pair over your network or an address without Access; the Access service token is then stored from a terminal with optermix-connector access set --client-id <id> --client-secret-stdin. This window never handles it."));
    return el;
  }

  field(t, title, about, control) {
    return v_flex().w_full().gap(4).py(10).border_b(1).border_color(t.border)
      .child(div().text_size(14).text_color(t.foreground).child(title))
      .child(div().text_size(12.5).text_color(t.dim).child(about))
      .child(div().pt(4).w_full().child(control));
  }

  probeResult(t, r) {
    if (!r.ok) return div().id("eco-probe").py(8).text_size(12.5).line_height("18px").text_color(t.blocked).child(r.message || this.errorText(r));
    const h = r.json.hub ?? {};
    const tls = r.json.tls ?? {};
    const fpr = String(h.hub_fpr ?? "");
    const short4 = fpr ? `${fpr.slice(0, 4)}…${fpr.slice(-4)}` : "unknown";
    const head = tls.plain_http_loopback ? `Plain http to this computer · Hub identity ${short4}` : tls.verified ? `HTTPS certificate valid · Hub identity ${short4}` : `Certificate not verified · Hub identity ${short4}`;
    const ok = r.json.compatible && h.connectors_enabled && h.pairing_open;
    return v_flex().id("eco-probe").w_full().gap(6).py(8)
      .child(div().text_size(12.5).text_color(tls.verified || tls.plain_http_loopback ? t.ansi2 : t.blocked).child(head))
      .child(this.facts(t, [
        ["Hub", `${h.name ?? ""}${h.version ? ` · ${h.version}` : ""}`],
        ["Protocol", r.json.compatible ? "compatible (rea-connector.v1)" : `not compatible (${(h.protocols ?? []).join(", ") || "none"})`],
        ["Hub fingerprint", fpr],
        ["Desktop connections", h.connectors_enabled ? (h.pairing_open ? "on · pairing open" : "on · pairing not open: choose Pair a device on the Hub") : "off on the Hub"],
        ["TLS", tls.plain_http_loopback ? "none (plain http to this computer)" : tls.verified ? "verified" : "not verified"],
        ["Issuer", tls.issuer],
        ["Expires", tls.not_after],
        ["SPKI SHA-256", tls.spki_sha256],
      ]))
      .when(!ok, (el) => el.child(div().text_size(12.5).text_color(t.working).child(r.json.compatible ? "Pairing isn't open on the Hub yet." : "This Hub speaks another protocol: update OpTermix.")));
  }

  waiting(t, ui, s) {
    const hub = s.hub ?? {};
    const name = s.device?.name || "this computer";
    const stopped = s.running === false;
    return v_flex().id("eco-waiting").w_full().gap(10).p(14).rounded(10).border_1().border_color(t.border).bg(t.background)
      .child(h_flex().gap(8).items_center()
        .child(svg("mods/workspace-chrome/spinner.svg").size(13).text_color(t.working).spin(900))
        .child(div().text_size(14).font_semibold().text_color(t.foreground).child("Waiting for approval on the Hub…")))
      .child(div().text_size(12.5).text_color(t.muted).child(`The owner approves ${name} on ${hub.name || hub.url || "the Hub"}, under Devices.`))
      .child(div().pt(4).text_size(12).font_semibold().text_color(t.dim).child("FINGERPRINT"))
      .child(this.fingerprint(t, s.fingerprint))
      .child(div().text_size(12.5).text_color(t.foreground).child("Check that the Hub shows the same fingerprint"))
      .child(div().text_size(12.5).text_color(t.dim).child("If it doesn't match, cancel: you may be reaching a different server."))
      .child(div().id("eco-countdown").text_size(12.5).text_color(t.muted).child(s.expires_at ? `Code expires in ${countdown(s.expires_at)}` : ""))
      .when(stopped, (el) => el.child(h_flex().gap(8).items_center()
        .child(div().text_size(12.5).text_color(t.blocked).child("The connector isn't running, so nobody collects the approval."))
        .child(this.btn(t, ui, "eco-start", "Start it", "start", (_e, cx) => this.act(cx, "start", ["ensure-running"])))))
      .child(h_flex().gap(8).child(this.btn(t, ui, "eco-cancel", "Cancel", "cancel", (_e, cx) => this.cancelPairing(cx))));
  }

  finalAnswer(t, ui, s) {
    return v_flex().id("eco-final").w_full().gap(10).p(14).rounded(10).border_1().border_color(t.border).bg(t.background)
      .child(div().text_size(14).font_semibold().text_color(t.foreground).child({ denied: "The request was denied", expired: "The request expired", revoked: "This device was revoked" }[s.state] ?? "The approval didn't arrive"))
      .child(div().text_size(12.5).line_height("18px").text_color(t.muted).child(explain(s, s.hub?.name)))
      .child(h_flex().gap(8).child(this.primary(t, "eco-pair-again", "Pair again", (_e, cx) => this.pairAgain(cx))));
  }

  // Paired pages -------------------------------------------------------------

  keyStore(s) {
    return KEY_STORES[s?.key_store] ?? (s?.key_store ? String(s.key_store) : "the key store");
  }

  account(t, ui, s) {
    const os = { windows: "Windows x64", linux: "Linux x86-64", macos: "macOS" }[window()?.platform] ?? "This computer";
    const remote = this.policy ? this.policy.remote_access !== false : s.state !== "disabled";
    return v_flex().w_full()
      .child(ui.row(t, "Hub", `${s.hub?.name ?? ""} · ${s.hub?.url ?? ""}`, ui.button(t, "eco-open-hub", "Open the Hub", () => this.openHub())))
      .child(ui.row(t, "Owner", "The Hub has one owner account. You sign in to it in a browser; this computer holds only its own device key.", div()))
      .child(ui.row(t, "This device", `${s.device?.name || "This computer"} · ${os} · OpTermix ${updates()?.app?.version ?? ""} · key in ${this.keyStore(s)}`,
        s.key_store === "file" ? div().px(8).py(2).rounded(8).border_1().border_color(t.blocked).text_size(11.5).text_color(t.blocked).child("key in a file") : div()))
      .child(ui.row(t, "Allow remote access to this computer's terminals", "Other devices can watch; they need Take control to type. Turn off to work locally only.",
        this.busy === "enable" || this.busy === "disable" ? div().text_size(12).text_color(t.dim).child("…") : ui.toggle(t, "eco-remote", remote, (_e, cx) => this.remoteAccess(cx, !remote))));
  }

  server(t, ui, s) {
    const hub = s.hub ?? {};
    const el = v_flex().w_full();
    if (this.confirm === "forget" || this.confirm === "pair-again") {
      const again = this.confirm === "pair-again";
      el.child(v_flex().id("eco-confirm").gap(8).p(12).mb(8).rounded(8).border_1().border_color(t.blocked)
        .child(div().text_size(13).text_color(t.foreground).child(again ? `Pair again with ${hub.name || "this Hub"}?` : `Forget ${hub.name || "this Hub"}?`))
        .child(div().text_size(12.5).line_height("18px").text_color(t.muted).child(again
          ? "This computer forgets the server first: the connector stops, tells the Hub, and deletes the device key. Then enter a new pairing code from the Hub. Terminals keep running here."
          : "This computer leaves the Hub: the connector stops, tells the Hub, and deletes the device key. Terminals keep running here in Local mode. Pairing again needs a new code."))
        .child(h_flex().gap(6)
          .child(ui.button(t, "eco-forget-cancel", "Cancel", (_e, cx) => { this.confirm = null; cx.notify(); }))
          .child(this.btn(t, ui, "eco-forget-confirm", again ? "Forget and pair again" : "Forget server", "forget", (_e, cx) => this.forget(cx, again)))));
    }
    el.child(ui.row(t, "Hub address", hub.url ?? "", this.btn(t, ui, "eco-test", "Test connection", "probe", (_e, cx) => this.probe(cx, hub.url))));
    if (this.probed) el.child(this.probeResult(t, this.probed));
    el.child(ui.row(t, "Hub identity", `Pinned at pairing · ${hub.fpr || "unknown"}`, div()));
    el.child(ui.row(t, "Device key", `Stored in ${this.keyStore(s)}. The private key never leaves this computer.`,
      this.btn(t, ui, "eco-rotate", "Rotate key", "rotate", (_e, cx) => this.act(cx, "rotate", ["rotate"], (r) => { if (r.ok) this.message = { ok: true, text: "A new key is being registered with the Hub. This computer stays paired." }; }))));
    el.child(ui.row(t, "Connector", s.running ? `Running · outbound only${s.pid ? ` · pid ${s.pid}` : ""} · reconnects by itself` : "Not running: the Hub can't reach this computer.",
      s.running
        ? this.btn(t, ui, "eco-stop", "Stop connector", "stop", (_e, cx) => this.act(cx, "stop", ["stop"]))
        : this.btn(t, ui, "eco-start", "Start connector", "start", (_e, cx) => this.act(cx, "start", ["ensure-running"], (r) => { if (r.ok && r.json.reason === "disabled") this.message = { ok: false, text: "Remote access is off: turn it on first." }; }))));
    el.child(ui.row(t, "Ids", `device ${s.device?.id || "?"} · machine ${s.machine_id || "?"}`, div()));
    el.child(ui.row(t, "Unpair this device", "Deletes the device key and stops the connector. Terminals keep running here in Local mode.",
      ui.button(t, "eco-unpair", "Forget server…", (_e, cx) => { this.confirm = "forget"; this.refocus(); cx.notify(); })));
    return el;
  }

  devices(t, ui, s) {
    const list = Array.isArray(this.registry?.devices) ? this.registry.devices : null;
    return v_flex().w_full()
      .child(h_flex().pb(6).gap(10).items_center().child(div().flex_1().min_w(0).text_size(12.5).line_height("18px").text_color(t.dim).child("Read-only: devices are approved, renamed and revoked on the Hub."))
        .child(ui.button(t, "eco-manage-devices", "Manage on the Hub", () => this.openHub("/settings/devices"))))
      .when(!list, (el) => el.child(this.note(t, "The Hub sends the device list once this computer is online.")))
      .children((list ?? []).map((d) => ui.row(t, `${d.name}${d.device_id === s.device?.id ? " · this device" : ""}`,
        [d.os, d.online ? "online" : `last seen ${ago(d.last_seen)}`].filter(Boolean).join(" · "),
        div().w(7).h(7).rounded(4).bg(d.online ? t.ansi2 : t.dim))));
  }

  machines(t, ui, s) {
    const list = Array.isArray(this.registry?.machines) ? this.registry.machines : null;
    return v_flex().w_full()
      .child(div().pb(6).text_size(12.5).line_height("18px").text_color(t.dim).child("The Hub's machines, read-only. Their terminals open in the browser; this window shows only this computer's own."))
      .when(!list, (el) => el.child(this.note(t, "The Hub sends its machines once this computer is online.")))
      .children((list ?? []).map((m) => ui.row(t, `${m.display_name}${m.machine_id === s.machine_id ? " · This computer" : ""}`,
        [m.role, String(m.state ?? "").replace(/_/g, " "), m.os, m.last_seen ? `seen ${ago(m.last_seen)}` : null].filter(Boolean).join(" · "),
        ui.button(t, `eco-m-${m.machine_id}`, "Open in browser", () => this.openHub(`/machines/${encodeURIComponent(m.machine_id)}`)))));
  }

  sync(t, ui, s) {
    const sync = this.policy?.sync ?? {};
    const supported = this.prefsSupported();
    const why = "Needs a connector with shared preferences (M08 S12). This one can't resolve conflicts yet.";
    const conflicts = Array.isArray(s.conflicts) ? s.conflicts : [];
    const el = v_flex().w_full().child(ui.heading(t, "What this computer shares"));
    for (const [key, title, about] of SYNC_TOPICS) {
      el.child(ui.row(t, title, about, this.busy === `policy:sync.${key}` ? div().text_size(12).text_color(t.dim).child("…")
        : ui.toggle(t, `eco-sync-${key}`, sync[key] === true, (_e, cx) => this.setPolicy(cx, `sync.${key}`, sync[key] === true ? "false" : "true"))));
    }
    if (!supported) el.child(this.note(t, "This connector doesn't sync preferences yet: these choices are kept and apply once it does."));
    el.child(div().h(14)).child(ui.heading(t, "Status"))
      .child(this.facts(t, [
        ["Last sync", ago(s.last_sync_ms)],
        ["Pending", String(s.pending_prefs ?? 0)],
        ["Conflicts", String(conflicts.length)],
        ["Hub", s.hub?.version],
        ["Connector", s.connector_version ?? this.version?.connector_version],
        ["Protocol", s.protocol ?? this.version?.protocol],
      ]));
    // S12 review: why preferences wait, and keys whose value here the Hub would refuse.
    if (s.prefs_error) el.child(this.note(t, `Shared preferences wait: ${String(s.prefs_error)}`));
    const unsupported = Array.isArray(s.prefs_unsupported) ? s.prefs_unsupported.map(String) : [];
    if (unsupported.length) el.child(this.note(t, `Not shared from this computer (its value is not one the Hub accepts): ${unsupported.join(", ")}.`));
    if (conflicts.length) {
      el.child(div().pt(12).text_size(13).text_color(t.foreground).child("Changed elsewhere: use the server's or this computer's?"));
      conflicts.forEach((c, i) => {
        const key = String(c.key ?? "");
        const use = (which, label) => supported
          ? this.btn(t, ui, `eco-resolve-${which}-${i}`, label, `resolve:${key}`, (_e, cx) => this.resolve(cx, key, which))
          : this.off(t, `eco-resolve-${which}-${i}`, label, why);
        el.child(v_flex().id(`eco-conflict-${i}`).gap(6).py(10).border_b(1).border_color(t.border)
          .child(div().text_size(13.5).text_color(t.foreground).child(key))
          .child(div().text_size(12.5).text_color(t.dim).child(`Server (rev ${c.server_rev ?? "?"}): ${pretty(c.server)} · This computer: ${pretty(c.local)}`))
          .child(h_flex().gap(6).items_center().child(use("server", "Use server")).child(use("local", "Use this computer"))
            .when(!supported, (h) => h.child(div().text_size(12).text_color(t.dim).child(why)))));
      });
    }
    el.child(h_flex().gap(8).pt(14)
      .child(this.btn(t, ui, "eco-sync-now", "Sync now", "sync-now", (_e, cx) => this.act(cx, "sync-now", ["sync-now"], (r) => { if (r.ok) this.message = { ok: true, text: "A fresh snapshot was asked for." }; })))
      .child(this.btn(t, ui, "eco-repair", "Repair…", "repair-plan", (_e, cx) => { this.refocus(); this.repair(cx, true); })));
    if (this.plan) {
      el.child(v_flex().id("eco-repair-plan").gap(6).mt(10).p(10).rounded(8).bg(t.raised)
        .child(div().text_size(13).text_color(t.foreground).child("Repair would:"))
        .children(this.plan.map((line, i) => div().id(`eco-plan-${i}`).text_size(12.5).text_color(t.muted).child(`· ${line}`)))
        .child(h_flex().gap(6)
          .child(ui.button(t, "eco-repair-cancel", "Cancel", (_e, cx) => { this.plan = null; cx.notify(); }))
          .child(this.btn(t, ui, "eco-repair-now", "Repair now", "repair", (_e, cx) => this.repair(cx, false)))));
    }
    return el;
  }

  prefs(t) {
    const values = this.applied?.values && typeof this.applied.values === "object" ? this.applied.values : {};
    return v_flex().w_full()
      .child(div().pb(8).text_size(12.5).line_height("18px").text_color(t.dim).child("Only these settings can be shared through the Hub, and only with Preferences on under Synchronization. Each keeps its own revision on the Hub."))
      .child(this.facts(t, SYNCED_PREFS.map((k) => [k, pretty(values[k])])))
      .child(div().pt(12).text_size(12.5).text_color(t.dim).child(`Never shared: ${LOCAL_ONLY.join(", ")}.`));
  }

  security(t, ui, s) {
    const caps = this.policy?.capabilities ?? {};
    const remote = this.policy ? this.policy.remote_access !== false : s.state !== "disabled";
    const el = v_flex().w_full()
      .child(ui.row(t, "Allow remote access", remote ? "Paired devices can reach this computer's terminals, within what you allow below." : "This computer stays listed on the Hub, but no device can open its terminals.",
        this.busy === "enable" || this.busy === "disable" ? div().text_size(12).text_color(t.dim).child("…") : ui.toggle(t, "eco-sec-remote", remote, (_e, cx) => this.remoteAccess(cx, !remote))))
      .child(div().py(10).text_size(12.5).line_height("18px").text_color(t.working).child("Local programs on this computer can still type: Take control keeps other devices out, not programs running as you here."))
      .child(div().h(6)).child(ui.heading(t, "What other devices may do"));
    for (const [key, title, about] of CAPABILITIES) {
      el.child(ui.row(t, title, about, this.busy === `policy:capabilities.${key}` ? div().text_size(12).text_color(t.dim).child("…")
        : ui.toggle(t, `eco-cap-${key}`, caps[key] === true, (_e, cx) => this.setPolicy(cx, `capabilities.${key}`, caps[key] === true ? "false" : "true"))));
    }
    el.child(div().h(14)).child(ui.heading(t, "Folders"))
      .child(ui.row(t, "Roots", "Files and Git work only inside these folders.", this.btn(t, ui, "eco-root-add", "Add folder…", "policy:roots", (_e, cx) => { cx.spawn(async (cx) => this.addRoot(cx, "roots")); })))
      .children(this.roots().map((r) => h_flex().id(`eco-root-${r.id}`).gap(8).py(6).items_center()
        .child(div().flex_1().min_w(0).truncate().text_size(12.5).text_color(t.muted).child(`${r.label} · ${r.path}`))
        .child(ui.button(t, `eco-root-rm-${r.id}`, "Remove", (_e, cx) => this.removeRoot(cx, "roots", r.id)))))
      .children(this.rootWarnings.map((w, i) => div().id(`eco-root-warning-${i}`).mt(6).px(10).py(6).rounded(8).border_1().border_color(t.blocked)
        .text_size(12.5).line_height("18px").text_color(t.blocked).child(w)))
      .child(ui.row(t, "Start roots", "New terminals started from another device may only open in these folders.", this.btn(t, ui, "eco-start-root-add", "Add folder…", "policy:start_roots", (_e, cx) => { cx.spawn(async (cx) => this.addRoot(cx, "start")); })))
      .children(this.startRoots().map((p, i) => h_flex().id(`eco-start-root-${i}`).gap(8).py(6).items_center()
        .child(div().flex_1().min_w(0).truncate().text_size(12.5).text_color(t.muted).child(p))
        .child(ui.button(t, `eco-start-root-rm-${i}`, "Remove", (_e, cx) => this.removeRoot(cx, "start", p)))));
    const auto = s.autostart === true || this.policy?.autostart === true;
    el.child(div().h(14)).child(ui.heading(t, "Sign-in"))
      .child(ui.row(t, "Keep remote access after sign-in", "Starts the connector when you sign in, without opening OpTermix (a per-user entry; no system service).",
        this.busy === "autostart" ? div().text_size(12).text_color(t.dim).child("…") : ui.toggle(t, "eco-autostart", auto, (_e, cx) => this.act(cx, "autostart", ["autostart", auto ? "disable" : "enable"]))))
      .child(this.note(t, "A Hub behind Cloudflare Access needs its service token on this computer. Store it from a terminal: optermix-connector access set --client-id <id> --client-secret-stdin. This window never sees it."));
    return el;
  }

  auditPage(t, ui) {
    const lines = this.audit;
    return v_flex().w_full()
      .child(h_flex().pb(6).gap(10).items_center()
        .child(div().flex_1().min_w(0).text_size(12.5).line_height("18px").text_color(t.dim).child("This computer's own record of remote sessions, control changes, starts, ends and policy changes (the newest 200). The Hub can't erase it."))
        .child(this.btn(t, ui, "eco-audit-reload", "Reload", "audit", (_e, cx) => this.loadAudit(cx))))
      .when(lines === null, (el) => el.child(this.note(t, this.busy === "audit" ? "Loading…" : "Not loaded yet: press Reload.")))
      .when(Array.isArray(lines) && !lines.length, (el) => el.child(this.note(t, "Nothing recorded yet.")))
      .children((lines ?? []).slice().reverse().map((l, i) => h_flex().id(`eco-audit-${i}`).gap(10).py(4).border_b(1).border_color(t.border)
        .child(div().w(150).flex_none().text_size(12).text_color(t.dim).child(l.ts ? new Date(l.ts).toLocaleString() : ""))
        .child(div().flex_1().min_w(0).truncate().text_size(12.5).text_color(t.foreground).child([l.kind, l.client_label, l.address, l.detail].filter(Boolean).join(" · ")))
        .child(div().flex_none().text_size(12).text_color(l.result === "ok" ? t.ansi2 : t.blocked).child(String(l.result ?? "")))))
      .child(h_flex().pt(10).child(ui.button(t, "eco-audit-hub", "Open audit history in the Hub", () => this.openHub("/settings/audit"))));
  }

  report(s) {
    return [
      `state: ${s.state}${s.error ? ` (${s.error.code}: ${s.error.message})` : ""}`,
      `since: ${s.since_ms ? new Date(s.since_ms).toISOString() : "?"}`,
      `sync: ${s.sync ?? "?"} · last sync ${s.last_sync_ms ? new Date(s.last_sync_ms).toISOString() : "never"} · pending ${s.pending_prefs ?? 0} · conflicts ${(s.conflicts ?? []).length}`,
      `hub: ${s.hub?.name ?? "?"} ${s.hub?.version ?? ""} · ${s.hub?.url ?? "?"} · fpr ${s.hub?.fpr ?? "?"}`,
      `protocol: ${s.protocol ?? "?"} · connector ${s.connector_version ?? "?"} · core ${s.core ?? "?"}`,
      `rtt: ${s.rtt_ms ?? "?"} ms · running: ${s.running ? `yes (pid ${s.pid ?? "?"})` : "no"} · key store: ${s.key_store ?? "?"}`,
    ].join("\n");
  }

  diagnostics(t, ui, s) {
    const log = this.log;
    return v_flex().w_full()
      .child(this.facts(t, [
        ["State", `${s.state}${s.stale ? " (connector not running)" : ""}${this.policy?.remote_access === false ? " · remote access off in policy.json" : ""}`],
        ["Since", s.since_ms ? new Date(s.since_ms).toLocaleString() : null],
        ["Round trip", s.rtt_ms != null ? `${s.rtt_ms} ms` : "not measured yet"],
        ["Protocol", s.protocol],
        ["Connector", s.connector_version],
        ["Local core", s.core ?? null],
        ["Hub", s.hub ? `${s.hub.name} ${s.hub.version}` : null],
        ["Last error", s.error ? `${s.error.code}: ${s.error.message}` : "none"],
        ["Held by the Hub", s.held ?? null],
      ]))
      .child(h_flex().gap(8).pt(10)
        .child(ui.button(t, "eco-diag-copy", this.copied ? "Copied" : "Copy report", (_e, cx) => { cx.write_to_clipboard(this.report(s)); this.copied = true; cx.notify(); }))
        .child(ui.button(t, "eco-diag-log", "Show connector.log", (_e, cx) => this.loadLog(cx))))
      .when(Boolean(log), (el) => el.child(v_flex().id("eco-log").mt(10).p(10).rounded(8).border_1().border_color(t.border).bg(t.background)
        .when(Boolean(log.note), (e) => e.child(div().text_size(12).text_color(t.dim).child(log.note)))
        .children(log.lines.map((l, i) => div().id(`eco-log-${i}`).font_family("JetBrains Mono").text_size(11.5).text_color(t.muted).child(short(l, 220))))));
  }

  /** Get the apps: OpTermix for every kind of device, as files of this app's own release. */
  apps(t, ui, s) {
    const version = updates().app?.version;
    const paired = isPaired(s);
    const el = v_flex().w_full().id("eco-apps")
      .child(this.note(t, "OpTermix for your other devices. A desktop app works by itself; paired with your Hub, its terminals are reachable from every device."));
    for (const [file, title, about] of DOWNLOADS) {
      el.child(ui.row(t, title, about, ui.button(t, `eco-dl-${file}`, "Download", () => this.openRelease(downloadUrl(file, version)))));
    }
    el.child(ui.row(t, "Web app", paired ? `${s.hub?.url ?? ""} in any browser, on any device: nothing to install.` : "Your Hub's address in any browser: nothing to install. Pair this computer to open it from here.",
      paired ? ui.button(t, "eco-dl-web", "Open the Hub", () => this.openHub()) : div()));
    el.child(ui.row(t, "All files and release notes", `${RELEASES.replace("https://", "")}, with the SHA-256 checksums. The desktop builds are not code-signed yet: compare them.`,
      ui.button(t, "eco-dl-all", "Open", () => this.openRelease(`${RELEASES}/latest`))));
    return el;
  }

  /** Where the apps are, for a computer that is not paired (the paired page has it as a tab). */
  appsLink(t, ui, s) {
    if (this.appsOpen) return v_flex().w_full().pt(14).child(ui.heading(t, "Get the apps")).child(this.apps(t, ui, s));
    return v_flex().w_full().pt(14).child(ui.row(t, "Get the apps", "OpTermix for Windows, Linux and Android, and the web app.", ui.button(t, "eco-apps-show", "Show", (_e, cx) => { this.appsOpen = true; cx.notify(); })));
  }

  privacy(t, compact) {
    const syncs = ["Machine names and online status", "Spaces, tabs and pane layout", "Agent status and Needs you requests", "Paired devices and who approved them", "Shared preferences, only those you turn on"];
    const never = ["SSH keys", "Provider logins for Claude Code, Codex and Gemini CLI", "Shell history", "Terminal text: shown live only on a device you open it on, never stored on the Hub", `This computer's own settings: ${LOCAL_ONLY.join(", ")}`, "The device key: it never leaves this computer"];
    const list = (title, items, id) => v_flex().id(id).flex_1().min_w(0).gap(4)
      .child(div().text_size(12).font_semibold().text_color(t.dim).child(title.toUpperCase()))
      .children(items.map((x, i) => div().id(`${id}-${i}`).text_size(12.5).line_height("18px").text_color(t.muted).child(`· ${x}`)));
    return v_flex().w_full().pt(compact ? 18 : 0).gap(8)
      .child(h_flex().w_full().gap(18).items_start().child(list("What syncs with the Hub", syncs, "eco-syncs")).child(list("What never syncs", never, "eco-never")));
  }
}
