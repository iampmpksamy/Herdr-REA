// HERDR REA M07: end-to-end test of the real gateway against a real herdr-core
// (start it with scripts/m07-gateway-run.sh). Node 22: built-in fetch and WebSocket.
//   node gateway/tests/e2e.mjs <base-url> <setup-token-file> <workspace-dir> [out.json]
// M08 S14 narrowing: the git stage and commit checks need the gateway started with
// REA_GW_GIT_WRITE=@hub (Git is read-only on Hub-owned machines otherwise).
import { readFileSync, writeFileSync, mkdirSync, symlinkSync, existsSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { resolve } from "node:path";

const [base, tokenFile, wsArg, out] = process.argv.slice(2);
const ws = resolve(wsArg);
const origin = new URL(base).origin;
const results = [];
const record = (name, ok, detail = "") => {
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: String(detail).slice(0, 400) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + String(detail).slice(0, 160) : ""}`);
};
let cookie = "", csrf = "";
async function api(method, path, body, { auth = true, withCsrf = true, originHeader = origin } = {}) {
  const headers = { "content-type": "application/json" };
  if (originHeader) headers.origin = originHeader;
  if (auth && cookie) headers.cookie = cookie;
  if (auth && withCsrf && csrf) headers["x-csrf-token"] = csrf;
  const r = await fetch(base + "/api/v1" + path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  let json = null;
  try { json = await r.json(); } catch {}
  return { status: r.status, json, headers: r.headers };
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// One terminal WebSocket; collects output text and control messages.
function attach(address, { mode = "", cols = 120, rows = 30, cookieValue = cookie, originHeader = origin, resumed = false } = {}) {
  const q = new URLSearchParams({ cols, rows, ...(mode ? { mode } : {}), ...(resumed ? { resumed: "true" } : {}) });
  const url = base.replace(/^http/, "ws") + `/api/v1/attach/${address}?${q}`;
  const headers = { origin: originHeader };
  if (cookieValue) headers.cookie = cookieValue;
  const sock = new WebSocket(url, { protocols: ["rea-terminal.v1"], headers });
  sock.binaryType = "arraybuffer";
  const t = { sock, text: "", control: [], closed: null, bytes: 0 };
  const dec = new TextDecoder();
  sock.onmessage = (e) => {
    if (typeof e.data === "string") t.control.push(JSON.parse(e.data));
    else { t.bytes += e.data.byteLength; t.text += dec.decode(e.data, { stream: true }); }
  };
  sock.onclose = (e) => (t.closed = e.code);
  sock.onerror = () => {};
  t.open = new Promise((res) => { sock.onopen = () => res(true); setTimeout(() => res(false), 8000); });
  t.until = async (pred, ms = 15000) => { const end = Date.now() + ms; while (Date.now() < end) { if (pred(t)) return true; await sleep(50); } return false; };
  t.type = (s) => sock.send(new TextEncoder().encode(s));
  return t;
}

const health = await api("GET", "/health", undefined, { auth: false });
record("health without a session", health.status === 200 && health.json?.status === "ok", JSON.stringify(health.json));
const noAuth = await api("GET", "/terminals", undefined, { auth: false });
record("terminals refused without a session", noAuth.status === 401, noAuth.status);
const st = await api("GET", "/setup", undefined, { auth: false });
record("first run needs setup", st.json?.needs_setup === true);
const pw = "correct horse battery staple";
let r = await api("POST", "/setup", { token: "guess", username: "owner", password: pw }, { auth: false });
record("setup with a wrong token refused", r.status === 403, r.status);
r = await api("POST", "/setup", { token: "x", username: "owner", password: "short" }, { auth: false });
record("weak password refused", r.status === 400, r.json?.error?.message);
const token = readFileSync(tokenFile, "utf8").trim();
r = await api("POST", "/setup", { token, username: "owner", password: pw }, { auth: false, originHeader: "https://evil.example" });
record("setup from another origin refused", r.status === 403, r.json?.error?.code);
r = await api("POST", "/setup", { token, username: "owner", password: pw }, { auth: false });
record("setup with the local token", r.status === 200, r.status);
r = await api("POST", "/setup", { token, username: "intruder", password: pw }, { auth: false });
record("second setup refused", r.status === 403, r.status);

r = await api("POST", "/auth/login", { username: "owner", password: "wrong password here" }, { auth: false });
record("wrong password refused", r.status === 401, r.status);
r = await api("POST", "/auth/login", { username: "owner", password: pw }, { auth: false });
const setCookie = r.headers.get("set-cookie") || "";
cookie = setCookie.split(";")[0];
csrf = r.json?.csrf;
record("login sets an HttpOnly SameSite=Strict cookie", r.status === 200 && /HttpOnly/.test(setCookie) && /SameSite=Strict/.test(setCookie) && !!csrf, setCookie.replace(/=[^;]+/, "=<redacted>"));
const sec = await fetch(base + "/api/v1/health");
record("security headers", /frame-ancestors 'none'/.test(sec.headers.get("content-security-policy") || "") && sec.headers.get("x-frame-options") === "DENY" && sec.headers.get("x-content-type-options") === "nosniff" && sec.headers.get("cache-control") === "no-store", sec.headers.get("content-security-policy"));

r = await api("POST", "/terminals", { kind: "shell" }, { withCsrf: false });
record("change without CSRF token refused", r.status === 403 && r.json?.error?.code === "bad_csrf", r.json?.error?.code);
r = await api("POST", "/terminals", { kind: "shell" }, { originHeader: "https://evil.example" });
record("change from another origin refused", r.status === 403 && r.json?.error?.code === "bad_origin", r.json?.error?.code);
r = await api("POST", "/terminals", { kind: "program", argv: ["rm", "-rf", "/"] });
record("arbitrary argv refused (no generic exec)", r.status === 400, r.json?.error?.message);
r = await api("POST", "/terminals", { kind: "agent", agent: "/bin/sh" });
record("unregistered agent refused", r.status === 400, r.json?.error?.message);

r = await api("POST", "/terminals", { kind: "shell", cwd: ws, name: "e2e" });
const addr = r.json?.address;
record("real shell terminal created", r.status === 200 && !!addr, JSON.stringify(r.json));

// WebSocket security first.
const noCookie = attach(addr, { cookieValue: "" });
await noCookie.open; await noCookie.until((t) => t.closed !== null, 4000);
record("WebSocket without a session refused", noCookie.control.length === 0 && noCookie.bytes === 0, `closed ${noCookie.closed}`);
const evil = attach(addr, { originHeader: "https://evil.example" });
await evil.open; await evil.until((t) => t.closed !== null, 4000);
record("cross-site WebSocket (other Origin) refused", evil.control.length === 0 && evil.bytes === 0, `closed ${evil.closed}`);

const a = attach(addr);
record("WebSocket attaches", await a.open && await a.until((t) => t.control.some((c) => c.type === "hello")), JSON.stringify(a.control[0]));
record("first viewer controls", a.control[0]?.mode === "control");
a.type("echo E2E_$((6*7))\r");
record("real command output", await a.until((t) => /E2E_42/.test(t.text)), a.text.slice(-80));
a.type("printf '%s\\n' 'தமிழ் 日本語 ✓'\r");
record("Tamil and Unicode round trip", await a.until((t) => t.text.includes("தமிழ் 日本語 ✓")));
a.type("printf '\\033[38;2;0;200;120mTRUE\\033[0m\\n'; echo COLOR_DONE\r");
record("true-colour sequence passes through", await a.until((t) => t.text.includes("\x1b[38;2;0;200;120mTRUE")));
a.sock.send(JSON.stringify({ type: "resize", cols: 77, rows: 21 }));
await sleep(500);
a.type("stty size\r");
record("resize reaches the program", await a.until((t) => /\b21 77\b/.test(t.text)), (a.text.match(/\d+ \d+\s*$/m) || [""])[0]);
a.type("sleep 300\r"); await sleep(600); a.type("\x03"); await sleep(300); a.type("echo INT=$?\r");
record("Ctrl+C interrupts (130)", await a.until((t) => /INT=130/.test(t.text)));
const t0 = Date.now(), bytes0 = a.bytes;
a.type("seq 1 50000 | sed 's/^/L/'; echo BULK_END\r");
const bulk = await a.until((t) => /BULK_END\r?\n/.test(t.text.slice(-2000)) && /L50000/.test(t.text), 60000);
const secs = (Date.now() - t0) / 1000;
record("50,000 lines through the browser stream", bulk, `${secs.toFixed(2)} s, ${((a.bytes - bytes0) / 1024 / secs).toFixed(0)} KiB/s`);
const lt = [];
for (let i = 0; i < 20; i++) {
  const mark = `LAT${i}_${Date.now()}`;
  const s = performance.now(); a.type(`echo ${mark}\r`);
  await a.until((t) => t.text.includes(mark + "\r\n") || t.text.split(mark).length > 2, 5000);
  lt.push(performance.now() - s);
}
lt.sort((x, y) => x - y);
record("round-trip latency (type → echo back)", lt[10] < 500, `median ${lt[10].toFixed(1)} ms, p95 ${lt[18].toFixed(1)} ms (loopback)`);

// Observers and control.
const b = attach(addr);
await b.open; await b.until((t) => t.control.some((c) => c.type === "hello"));
record("second viewer watches", b.control[0]?.mode === "observe");
b.type("touch OBSERVER_RAN\r");
await b.until((t) => t.control.some((c) => c.type === "error"), 3000);
await sleep(800);
// The effect decides: the file exists only if the observer's keys reached the shell.
record("observer cannot type", b.control.some((c) => c.type === "error") && !existsSync(`${ws}/OBSERVER_RAN`));
const c2 = attach(addr, { mode: "take" });
await c2.open; await c2.until((t) => t.control.some((c) => c.type === "hello"));
record("take control moves it", c2.control[0]?.mode === "control" && await a.until((t) => t.control.some((c) => c.type === "control")), JSON.stringify(a.control.at(-1)));
c2.type("echo FROM_TAKER\r");
record("new controller types", await c2.until((t) => /FROM_TAKER\r?\n/.test(t.text)));
b.sock.close(); c2.sock.close();

// Persistence: closing the browser detaches, the program keeps running, reattach shows history.
const list1 = await api("GET", "/terminals");
const pid1 = list1.json?.terminals?.find((t) => t.address === addr)?.pid;
const d = attach(addr);
await d.open; await d.until((t) => t.control.some((c) => c.type === "hello"));
d.type("echo once >> runs.txt; echo $$ > shellpid.txt; (while :; do date +%s >> tick.txt; sleep 1; done) & echo TICKER_STARTED\r");
await d.until((t) => /TICKER_STARTED\r?\n/.test(t.text));
d.sock.close();
await sleep(3000);
const e = attach(addr, { resumed: true });
await e.open; await e.until((t) => t.control.some((c) => c.type === "hello"));
const histOk = await e.until((t) => t.text.includes("TICKER_STARTED"), 5000);
const list2 = await api("GET", "/terminals");
const pid2 = list2.json?.terminals?.find((t) => t.address === addr)?.pid;
const ticks = readFileSync(`${ws}/tick.txt`, "utf8").trim().split("\n").map(Number);
const gaps = ticks.slice(1).filter((v, i) => v - ticks[i] > 2).length;
record("browser close keeps the program; reattach restores history", histOk && pid1 && pid1 === pid2 && ticks.length >= 3 && gaps === 0, `pid ${pid1} -> ${pid2}, ${ticks.length} ticks, gaps ${gaps}`);
e.type("echo NOT_REPLAYED_CHECK\r");
await e.until((t) => /NOT_REPLAYED_CHECK\r?\n/.test(t.text));
// History shows earlier output once; what matters is that nothing ran again: the command typed
// before the disconnect wrote one line, and still has exactly one after reattaching.
const runs = readFileSync(`${ws}/runs.txt`, "utf8").trim().split("\n");
record("no command replay after reconnect", runs.length === 1, `runs.txt lines: ${runs.length}`);

// Files.
writeFileSync(`${ws}/hello.txt`, "hello from disk\n");
mkdirSync(`${ws}/../outside-m07`, { recursive: true });
writeFileSync(`${ws}/../outside-m07/secret.txt`, "secret");
try { symlinkSync(`${ws}/../outside-m07`, `${ws}/escape`); } catch {}
r = await api("GET", `/files/list?path=${encodeURIComponent(ws)}`);
record("files: list a workspace", r.status === 200 && r.json.entries.some((x) => x.name === "hello.txt"), r.json?.entries?.map((x) => x.name).join(","));
r = await api("GET", `/files/preview?path=${encodeURIComponent(ws + "/hello.txt")}`);
record("files: preview", r.json?.text === "hello from disk\n");
for (const [name, p] of [["traversal", ws + "/../outside-m07/secret.txt"], ["absolute outside", "/etc/passwd"], ["symlinked folder", ws + "/escape/secret.txt"]]) {
  const x = await api("GET", `/files/preview?path=${encodeURIComponent(p)}`);
  record(`files: ${name} refused`, x.status !== 200 && !JSON.stringify(x.json).includes("secret"), `${x.status} ${x.json?.error?.message}`);
}
r = await api("POST", "/files/change", { op: "new-file", path: ws + "/escape/planted.txt" });
record("files: create through a symlinked folder refused", r.status !== 200, r.json?.error?.message);
const meta = "x $(touch PWNED) & ; `id`.txt";
r = await api("POST", "/files/change", { op: "new-file", path: `${ws}/${meta}` });
record("files: metacharacter name created literally", r.status === 200 && !execFileSync("ls", [ws]).toString().includes("PWNED\n"), r.json?.path);
r = await api("POST", "/files/change", { op: "duplicate", path: ws + "/hello.txt" });
record("files: duplicate", r.status === 200 && r.json.path.endsWith("hello copy.txt"), r.json?.path);
r = await api("POST", "/files/change", { op: "rename", path: ws + "/hello copy.txt", to: ws + "/hello.txt" });
record("files: rename onto existing refused", r.status !== 200, r.json?.error?.message);
r = await api("POST", "/files/change", { op: "delete", path: ws + "/hello copy.txt" });
record("files: delete goes to trash", r.status === 200);
// M08 S14 narrowing: dotfiles and dot-folders are never written from the Hub (422 protected_path).
r = await api("POST", "/files/change", { op: "new-file", path: ws + "/.bashrc" });
const dot1 = r;
r = await api("POST", "/files/change", { op: "rename", path: ws + "/hello.txt", to: ws + "/.gitattributes" });
record("files: a dotfile is never written from the Hub (S14 narrowing: 422 protected_path, nothing made)", dot1.status === 422 && dot1.json?.error?.code === "protected_path" && r.status === 422 && r.json?.error?.code === "protected_path" && !existsSync(ws + "/.bashrc") && existsSync(ws + "/hello.txt"), `${dot1.json?.error?.code} ${r.json?.error?.code}`);

// Git (disposable repository = the workspace).
execFileSync("git", ["-C", ws, "init", "-q", "-b", "main"]);
execFileSync("git", ["-C", ws, "config", "user.name", "E2E"]); execFileSync("git", ["-C", ws, "config", "user.email", "e2e@example.invalid"]);
r = await api("GET", `/git/status?path=${encodeURIComponent(ws)}`);
record("git: status", r.status === 200 && r.json.branch === "main" && r.json.files.some((f) => f.path === "hello.txt"), JSON.stringify(r.json).slice(0, 120));
r = await api("POST", "/git/stage", { root: ws, file: "hello.txt", stage: true });
record("git: stage", r.status === 200);
r = await api("POST", "/git/stage", { root: ws, file: "--output=/tmp/x", stage: true });
record("git: option-like path refused", r.status !== 200);
r = await api("POST", "/git/commit", { root: ws, message: "e2e commit" });
const log = execFileSync("git", ["-C", ws, "log", "--oneline", "-1"]).toString();
record("git: explicit commit", r.status === 200 && log.includes("e2e commit"), log.trim());

// Agents: registry ids only; installed only when detected on the machine.
r = await api("GET", "/agents");
record("agents: registry with detection", r.status === 200 && r.json.checked && r.json.agents[0].id === "claude", r.json.agents.filter((x) => x.installed).map((x) => x.id).join(",") || "none installed here");

// Ending a terminal needs explicit confirmation.
r = await api("DELETE", `/terminals/${addr}`);
record("end terminal needs confirm", r.status === 400);

// Revocation reaches open terminals.
const live = attach(addr);
await live.open; await live.until((t) => t.control.some((c) => c.type === "hello"));
const sessions = await api("GET", "/sessions");
const mine = sessions.json.sessions.find((s) => s.current);
r = await api("DELETE", `/sessions/${mine.id}`);
const after = await api("GET", "/terminals");
record("revoked session is refused at once", r.status === 200 && after.status === 401, after.status);
const kicked = await live.until((t) => t.closed === 4401, 40000);
record("revoked session's terminal WebSocket closes (≤ 30 s check)", kicked, `close ${live.closed}`);

// Rate limiting last: it locks this address out for ten minutes.
let limited = false;
for (let i = 0; i < 7; i++) {
  const x = await api("POST", "/auth/login", { username: "owner", password: "wrong " + i + " guess" }, { auth: false });
  if (x.status === 429) { limited = true; break; }
}
record("login rate limited", limited);

const failed = results.filter((x) => x.result === "FAIL");
console.log(`\n${results.length - failed.length} pass, ${failed.length} fail`);
if (out) writeFileSync(out, JSON.stringify({ base, results }, null, 2) + "\n");
process.exit(failed.length ? 1 : 0);
