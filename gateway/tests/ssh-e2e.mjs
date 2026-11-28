// HERDR REA M07 Phase G: SSH machines through the gateway, against disposable sshd containers
// (scripts/m06-ssh-fixture.sh: rea-m06-a trusted on 2222, rea-m06-c untrusted on 2224) and a
// gateway started with REA_SSH_FIXTURE=1 and REA_EXTRA_ROOTS=rea-m06-a:/home/rea/work.
//   node gateway/tests/ssh-e2e.mjs <base> <setup-token-file> [out.json]
import { readFileSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";

const [base, tokenFile, out] = process.argv.slice(2);
const origin = new URL(base).origin;
const results = [];
const record = (n, ok, d = "") => { results.push({ check: n, result: ok ? "PASS" : "FAIL", detail: String(d).slice(0, 400) }); console.log(`${ok ? "PASS" : "FAIL"}  ${n}${d ? ": " + String(d).slice(0, 170) : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let cookie = "", csrf = "";
async function api(method, path, body) {
  const headers = { "content-type": "application/json", origin };
  if (cookie) headers.cookie = cookie;
  if (csrf) headers["x-csrf-token"] = csrf;
  const r = await fetch(base + "/api/v1" + path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  return { status: r.status, json: await r.json().catch(() => null), headers: r.headers };
}
function attach(address) {
  const sock = new WebSocket(base.replace(/^http/, "ws") + `/api/v1/attach/${address}?cols=100&rows=30`, { protocols: ["rea-terminal.v1"], headers: { origin, cookie } });
  sock.binaryType = "arraybuffer";
  const t = { sock, text: "", control: [], closed: null };
  const dec = new TextDecoder();
  sock.onmessage = (e) => (typeof e.data === "string" ? t.control.push(JSON.parse(e.data)) : (t.text += dec.decode(e.data, { stream: true })));
  sock.onclose = (e) => (t.closed = e.code);
  sock.onerror = () => {};
  t.until = async (p, ms = 15000) => { const end = Date.now() + ms; while (Date.now() < end) { if (p(t)) return true; await sleep(50); } return false; };
  t.type = (s) => sock.send(new TextEncoder().encode(s));
  return t;
}
const remote = (cmd) => execFileSync("docker", ["exec", "-u", "rea", "rea-m06-a", "sh", "-c", cmd]).toString();
const pw = "correct horse battery staple";

await api("POST", "/setup", { token: readFileSync(tokenFile, "utf8").trim(), username: "owner", password: pw });
let r = await api("POST", "/auth/login", { username: "owner", password: pw });
cookie = (r.headers.get("set-cookie") || "").split(";")[0];
csrf = r.json.csrf;

r = await api("POST", "/machines", { target: "rea-m06-a" });
record("add a machine (ssh alias, key auth, port 2222)", r.status === 200 && r.json.machine?.version === "0.1.22", JSON.stringify(r.json));
r = await api("POST", "/machines", { target: "rea-m06-c" });
record("unknown host key refused", r.status !== 200 && /Host key verification failed/.test(r.json?.error?.message), r.json?.error?.message);
r = await api("POST", "/machines", { target: "rea@127.0.0.1:2299", name: "wrong-port" });
record("wrong port refused", r.status !== 200 && /refused|reach/i.test(r.json?.error?.message), r.json?.error?.message);
r = await api("POST", "/machines", { target: "nobodyhere@127.0.0.1:2222", name: "wrong-user" });
record("wrong user refused (needs a typed login)", r.status !== 200, r.json?.error?.message);
r = await api("POST", "/machines", { target: "-oProxyCommand=touch /tmp/pwned rea-m06-a" });
record("option injection in the target refused", r.status === 400, r.json?.error?.message);
r = await api("GET", "/machines");
record("machine list holds only the good one", r.json.machines.length === 1 && r.json.machines[0].name === "rea-m06-a", r.json.machines.map((m) => `${m.name}:${m.state}`).join(","));

r = await api("GET", "/agents?machine=rea-m06-a");
record("remote agent detection (none installed there)", r.status === 200 && r.json.checked && r.json.agents.every((a) => a.installed === false));

r = await api("POST", "/terminals", { kind: "shell", machine: "rea-m06-a", cwd: "/home/rea", name: "remote" });
const addr = r.json?.address;
record("remote terminal created", r.status === 200 && addr?.startsWith("rea-m06-a/"), addr);
const a = attach(addr);
await a.until((t) => t.control.some((c) => c.type === "hello"));
a.type("echo HOST=$(uname -n) USER=$(id -un); mkdir -p ~/work; cd ~/work; echo $$ > shell.pid; (while :; do date +%s >> tick.log; sleep 1; done) & echo REMOTE_READY\r");
const hostOk = await a.until((t) => /REMOTE_READY\r?\n/.test(t.text));
const containerHost = execFileSync("docker", ["inspect", "-f", "{{.Config.Hostname}}", "rea-m06-a"]).toString().trim();
record("remote shell runs on the machine", hostOk && a.text.includes(`HOST=${containerHost} USER=rea`), (a.text.match(/HOST=\S+ USER=\S+/) || [""])[0]);
a.sock.send(JSON.stringify({ type: "resize", cols: 61, rows: 19 }));
await sleep(400);
a.type("stty size\r");
record("remote resize", await a.until((t) => /\b19 61\b/.test(t.text)));

// Remote files: the confinement check runs on the remote side.
remote("printf 'remote text\\n' > ~/work/r.txt; mkdir -p /tmp/outside; echo secret > /tmp/outside/s.txt; ln -sfn /tmp/outside ~/work/link");
r = await api("GET", `/files/list?machine=rea-m06-a&path=${encodeURIComponent("/home/rea/work")}`);
record("remote files list", r.status === 200 && r.json.entries.some((e) => e.name === "r.txt"), r.json?.entries?.map((e) => e.name).join(","));
r = await api("GET", `/files/preview?machine=rea-m06-a&path=${encodeURIComponent("/home/rea/work/r.txt")}`);
record("remote preview", r.json?.text === "remote text\n");
r = await api("GET", `/files/preview?machine=rea-m06-a&path=${encodeURIComponent("/home/rea/work/link/s.txt")}`);
record("remote symlink escape refused (preview)", r.status !== 200 && !JSON.stringify(r.json).includes("secret"), r.json?.error?.message);
r = await api("POST", "/files/change", { machine: "rea-m06-a", op: "new-file", path: "/home/rea/work/link/planted" });
record("remote symlink escape refused (create)", r.status !== 200 && !remote("ls /tmp/outside").includes("planted"), r.json?.error?.message);

// Connection interruption: the gateway sees the loss, reconnects, the remote program survives.
const pid1 = remote("cat ~/work/shell.pid").trim();
const net = execFileSync("docker", ["inspect", "-f", "{{range $k,$v := .NetworkSettings.Networks}}{{$k}}{{end}}", "rea-m06-a"]).toString().trim();
execFileSync("docker", ["network", "disconnect", net, "rea-m06-a"]);
let down = false;
for (let i = 0; i < 40 && !down; i++) { await sleep(1000); const m = await api("GET", "/machines"); down = m.json.machines.some((x) => x.state && x.state !== "connected"); }
record("loss reported while the network is cut", down);
execFileSync("docker", ["network", "connect", net, "rea-m06-a"]);
const t0 = Date.now();
let up = false;
for (let i = 0; i < 60 && !up; i++) { await sleep(1000); await api("POST", "/machines/rea-m06-a/connect"); const m = await api("GET", "/machines"); up = m.json.machines.some((x) => x.name === "rea-m06-a" && x.state === "connected"); }
record("reconnected after the network returned", up, `${((Date.now() - t0) / 1000).toFixed(0)} s`);
// The first browser may have stayed attached through the outage (then it still controls);
// close it, as a page that lost its connection does, and reattach.
const aSawLost = a.control.some((c) => c.type === "lost");
a.sock.close();
await sleep(500);
const b = attach(addr);
await b.until((t) => t.control.some((c) => c.type === "hello"), 20000);
b.type("echo SAME=$$\r");
await b.until((t) => /SAME=\d+\r?\n/.test(t.text));
const ticks = remote("cat ~/work/tick.log").trim().split("\n").map(Number);
const gaps = ticks.slice(1).filter((v, i) => v - ticks[i] > 2).length;
record("remote program survived the interruption (same pid, no gap)", b.text.includes(`SAME=${pid1}`) && gaps === 0, `pid ${pid1}, ${ticks.length} ticks, gaps ${gaps}; first stream saw lost=${aSawLost}; reattached as ${b.control[0]?.mode}`);

// Changed host key: refused, never accepted through the browser.
execFileSync("bash", ["scripts/m06-ssh-fixture.sh", "rekey", "rea-m06-a"]);
await sleep(4000);
r = await api("POST", "/machines/rea-m06-a/connect");
const st = await api("GET", "/machines");
record("changed host key refused", (r.status !== 200 || /Host key verification failed/.test(JSON.stringify(r.json))) && !st.json.machines.some((x) => x.name === "rea-m06-a" && x.state === "connected"), r.json?.error?.message ?? JSON.stringify(r.json?.result));

r = await api("DELETE", "/machines/rea-m06-a");
record("remove needs confirmation", r.status === 400);
r = await api("DELETE", "/machines/rea-m06-a?confirm=remove");
const after = await api("GET", "/machines");
record("remove with confirmation", r.status === 200 && after.json.machines.length === 0);

const failed = results.filter((x) => x.result === "FAIL");
console.log(`\n${results.length - failed.length} pass, ${failed.length} fail`);
if (out) writeFileSync(out, JSON.stringify({ results }, null, 2) + "\n");
process.exit(failed.length ? 1 : 0);
