// HERDR REA M07 Phase I: real coding agents through the gateway. Trivial prompt only; trust
// prompts are observed and refused, never accepted. Claude Code runs in a folder it already
// trusts (no new trust is granted); Antigravity runs in an untrusted test folder.
//   node gateway/tests/agents-e2e.mjs <base> <token-file> <trusted-folder> <untrusted-folder> [out]
import { readFileSync, writeFileSync } from "node:fs";

const [base, tokenFile, trusted, untrusted, out] = process.argv.slice(2);
const origin = new URL(base).origin;
const results = [];
const record = (n, ok, d = "") => { results.push({ check: n, result: ok ? "PASS" : "FAIL", detail: String(d).slice(0, 500) }); console.log(`${ok ? "PASS" : "FAIL"}  ${n}${d ? ": " + String(d).slice(0, 200) : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let cookie = "", csrf = "";
async function api(method, path, body) {
  const headers = { "content-type": "application/json", origin, ...(cookie ? { cookie } : {}), ...(csrf ? { "x-csrf-token": csrf } : {}) };
  const r = await fetch(base + "/api/v1" + path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  return { status: r.status, json: await r.json().catch(() => null), headers: r.headers };
}
function attach(address) {
  const sock = new WebSocket(base.replace(/^http/, "ws") + `/api/v1/attach/${address}?cols=120&rows=40`, { protocols: ["rea-terminal.v1"], headers: { origin, cookie } });
  sock.binaryType = "arraybuffer";
  const t = { text: "", control: [], sock };
  const dec = new TextDecoder();
  sock.onmessage = (e) => (typeof e.data === "string" ? t.control.push(JSON.parse(e.data)) : (t.text += dec.decode(e.data, { stream: true })));
  sock.onerror = () => {};
  t.until = async (p, ms = 30000) => { const end = Date.now() + ms; while (Date.now() < end) { if (p(t)) return true; await sleep(100); } return false; };
  t.keys = (s) => sock.send(new TextEncoder().encode(s));
  return t;
}
async function status(address) {
  const r = await api("GET", "/terminals");
  return r.json.terminals.find((t) => t.address === address)?.status ?? null;
}

const pw = "correct horse battery staple";
await api("POST", "/setup", { token: readFileSync(tokenFile, "utf8").trim(), username: "owner", password: pw });
const login = await api("POST", "/auth/login", { username: "owner", password: pw });
cookie = (login.headers.get("set-cookie") || "").split(";")[0];
csrf = login.json.csrf;

const ag = await api("GET", "/agents");
const installed = ag.json.agents.filter((a) => a.installed).map((a) => a.id);
const missing = ag.json.agents.filter((a) => a.installed === false).map((a) => a.id);
record("detection on this machine", ag.json.checked && installed.includes("claude") && installed.includes("codex") && installed.includes("antigravity"), `installed: ${installed.join(",")}; e.g. not installed: ${missing.slice(0, 6).join(",")}`);
record("missing agents shown as not installed", ["opencode", "pi", "gemini", "copilot"].every((id) => missing.includes(id)));
let r = await api("POST", "/terminals", { kind: "agent", agent: "claude; rm -rf ~" });
record("only registry ids start agents", r.status === 400, r.json?.error?.message);

// Claude Code: live turn in a folder it already trusts.
r = await api("POST", "/terminals", { kind: "agent", agent: "claude", task: "Reply with only the word OK. Do not use any tools.", cwd: trusted, name: "claude-web" });
const claude = r.json?.address;
record("Claude Code launched from the browser API", r.status === 200 && !!claude, JSON.stringify(r.json));
const seen = [];
const t0 = Date.now();
while (Date.now() - t0 < 120000) {
  const s = (await status(claude))?.state ?? "none";
  if (seen.at(-1) !== s) seen.push(s);
  if (s === "done" || s === "idle") break;
  await sleep(500);
}
record("reported status: working → done", seen.includes("working") && (seen.at(-1) === "done" || seen.at(-1) === "idle"), seen.join(" → "));
const c = attach(claude);
await c.until((t) => t.control.some((x) => x.type === "hello"));
// Claude Code marks its reply with ● (or ⏺); strip escapes and look for exactly that line.
const plain = () => c.text.replace(/\x1b\[[0-9;?]*[a-zA-Z]|\x1b\][^\x07]*\x07/g, "");
const ok = await c.until(() => /[●⏺]\s*OK\b/.test(plain()), 15000);
record("the agent's reply reaches the browser", ok, (plain().match(/[●⏺]\s*OK\b.*/) || ["(no reply line) " + plain().slice(-160)])[0]);
c.keys("/exit\r");
const exited = await (async () => { for (let i = 0; i < 40; i++) { if (!(await status(claude))) return true; await sleep(500); } return false; })();
record("agent exit clears its status (shell remains)", exited);
c.sock.close();

// Antigravity: untrusted folder → blocked trust prompt; refuse it.
r = await api("POST", "/terminals", { kind: "agent", agent: "antigravity", task: "Reply with only the word OK.", cwd: untrusted, name: "agy-web" });
const agy = r.json?.address;
let blocked = null;
for (let i = 0; i < 60 && !blocked; i++) { const s = await status(agy); if (s?.state === "blocked") blocked = s; await sleep(500); }
// Whatever it asks first (folder trust, or sign-in when its account is not visible here), the
// core's reported state must be "blocked" with that reason; the test answers nothing and quits.
record("Antigravity's question reported as blocked (as the agent says)", blocked?.state === "blocked" && !!blocked?.kind, JSON.stringify(blocked));
const a = attach(agy);
await a.until((t) => t.control.some((x) => x.type === "hello"));
await sleep(800);
a.keys("\x03"); await sleep(400); a.keys("\x03"); // quit without answering
let gone = false;
for (let i = 0; i < 30 && !gone; i++) { gone = !(await status(agy)); await sleep(500); }
record("cancelled without answering: agent exited, nothing trusted or signed in", gone);
a.sock.close();

for (const t of [claude, agy]) await api("DELETE", `/terminals/${t}?confirm=end`);
const failed = results.filter((x) => x.result === "FAIL");
console.log(`\n${results.length - failed.length} pass, ${failed.length} fail`);
if (out) writeFileSync(out, JSON.stringify({ results }, null, 2) + "\n");
process.exit(failed.length ? 1 : 0);
