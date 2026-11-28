// HERDR REA M08 S14: Files and Git on the machines that own them, end to end (MILESTONE-08-PLAN
// gate 23, ECOSYSTEM-SECURITY TM-19), against a real sandbox Hub (gateway/target/debug/
// herdr-rea-gateway or REA_GW_BIN) with its sandbox core, and a sandbox desktop (its own vendored
// herdr-core 0.1.22 and the REAL connector, connector/target/debug/herdr-rea-connector or
// REA_S14_CONNECTOR) whose shared folders are sandbox folders.
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s14 node gateway/tests/m08-files.mjs <hub port> [out.json]
//
// With REA_S14_SSH_DIR (an isolated ssh wrapper folder: scripts/m08/s13-machines-e2e.sh `wrapper`,
// its known_hosts empty), REA_S14_SSH_TARGET (user@127.0.0.1:port of the sshd fixture) and
// REA_S14_SSH_CONTAINER (its rea-m06-* container), the Hub-SSH leg runs too: the fixture is added
// with its host key confirmed (alias fxf, root fxf:/home/rea/work from REA_EXTRA_ROOTS) and the
// same v2 routes run there through the M07 scripts (`on: fxf`), including a root inside a larger
// repository on the remote machine.
//
// Checks: the web's /api/v2 files and git routes on the Hub's own core (the M07 scripts with the
// S14 git hardening: a workspace inside a larger repository is not a repository, no textconv) and
// on the desktop (native, confined): list, preview, create, mkdir, rename, move, duplicate, trash
// (to the device's own trash, never deleted), upload and download in chunks, git status (with a
// `u ` unmerged record), diff, stage, unstage and commit; `files`/`git` off on the desktop gives
// 403 capability_disabled; links out of a shared folder are refused for reads and writes; a root
// inside a larger repository never shows it; a commit runs only for its request (a repeat of its
// op_id gets the stored answer, a stale issued_at and a request without the CSRF token run
// nothing); the desktop's audit records writes without paths. S14 review: no write names `.git`
// (on the Hub core, the Hub-SSH machine and the desktop), a desktop root whose `.git` file names
// a repository elsewhere is not a repository, and every "no textconv" check has its positive
// control (plain git runs the driver). S14 review round 2: no write names HEAD, goes through an
// in-root link into .git, or lands in a folder that holds HEAD (a bare repository), on the Hub
// core and on the desktop. S14 review round 3: a git directory (or a folder holding one) is never
// duplicated, and a git directory never renamed or trashed, on the Hub core and the desktop; no
// write names commondir; a shared folder holding the desktop's app home is accepted with a
// warning and nothing in the app home is read, listed, uploaded, renamed or trashed. S14 review
// round 4: that folder's warnings name the app home, Git not offered and its configuration folders,
// and git status there is refused. S14 narrowing (2026-11-28): no write names a dotfile, a
// dot-folder or a short name (422 protected_path) on the Hub core and the desktop, a folder holding
// one is never duplicated, and a link into a dot-folder is refused on the Hub core; git writes are
// off by default (the desktop's git_write, the Hub's REA_GW_GIT_WRITE: 403 capability_disabled,
// nothing staged) and on once turned on (the Hub restarted with REA_GW_GIT_WRITE=@hub, the
// desktop's policy set capabilities.git_write=true). S14 narrowing review (F2, F3): every Hub restart
// keeps the isolated ssh wrapper first on the Hub's PATH, and run-m08.sh's isolated-ssh check
// (REA_SSH_CHECK_ONLY=1) passes before the Hub-SSH leg uses ssh (the leg is not run otherwise); on
// fxf dotfiles are refused (422 protected_path) and git writes are off with REA_GW_GIT_WRITE=@hub,
// then on with @hub,fxf. Run fl is destroyed at the end.
import { execFileSync } from "node:child_process";
import { randomBytes, createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const CONN_BIN = process.env.REA_S14_CONNECTOR || `${ROOT}/connector/target/debug/herdr-rea-connector`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "fl";
const [port, out] = process.argv.slice(2);
if (!port || !SB_ROOT) {
  console.error("usage: M08_SANDBOX_ROOT=<root> m08-files.mjs <port> [out.json]");
  process.exit(2);
}
if (!resolve(SB_ROOT).startsWith(`${ROOT}/.tools/m08/`)) throw new Error("M08_SANDBOX_ROOT must be inside <repo>/.tools/m08");
const SSH_DIR = process.env.REA_S14_SSH_DIR || "";
const SSH_TARGET = process.env.REA_S14_SSH_TARGET || "";
const SSH_CONTAINER = process.env.REA_S14_SSH_CONTAINER || "";
if (SSH_DIR && (!/^rea-m06-[a-z0-9-]+$/.test(SSH_CONTAINER) || !SSH_TARGET || !resolve(SSH_DIR).startsWith(`${ROOT}/.tools/m08/`))) throw new Error("the Hub-SSH leg needs REA_S14_SSH_TARGET, a rea-m06-* REA_S14_SSH_CONTAINER and a wrapper inside <repo>/.tools/m08");
const remote = (cmd) => execFileSync("docker", ["exec", "-u", "rea", SSH_CONTAINER, "sh", "-c", cmd], { encoding: "utf8", timeout: 30000 });
const results = [];
const metrics = {};
const redact = (s) => [[ROOT, "<repo>"], [process.env.HOME || "\u0000", "~"]].reduce((t, [a, b]) => t.split(a).join(b).split(encodeURIComponent(a)).join(encodeURIComponent(b)), String(s));
const record = (name, ok, detail = "") => {
  detail = redact(detail);
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: String(detail).slice(0, 500) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + String(detail).slice(0, 240) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const PW = "correct horse battery staple";
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const opId = () => "op_" + crock(26);
const until = async (pred, ms = 5000, step = 250) => { const end = Date.now() + ms; while (Date.now() < end) { if (await pred()) return true; await sleep(step); } return !!(await pred()); };
const sha = (buf) => createHash("sha256").update(buf).digest("hex");
const b64u = (buf) => Buffer.from(buf).toString("base64").replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const git = (dir, ...args) => execFileSync("git", ["-C", dir, ...args], { encoding: "utf8", env: { ...process.env, GIT_CONFIG_NOSYSTEM: "1" } });
const repo = (dir) => {
  mkdirSync(dir, { recursive: true });
  git(dir, "init", "-q", "-b", "main");
  for (const [k, v] of [["user.name", "S14"], ["user.email", "s14@example.invalid"], ["commit.gpgsign", "false"], ["core.hooksPath", "/dev/null"]]) git(dir, "config", k, v);
};

// ---- the sandbox -------------------------------------------------------------------------------------
function sandbox(args, env = {}) {
  return execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...process.env, ...env }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 90000 });
}
const devEnvs = {};
function devEnv(dev) {
  if (!devEnvs[dev]) devEnvs[dev] = JSON.parse(sandbox(["env", RUN, dev, "--json"]));
  return devEnvs[dev];
}
const appHome = () => `${SB_ROOT}/${RUN}/d1/apphome`;
const userHome = () => `${SB_ROOT}/${RUN}/d1-userhome`;
/** One connector command as device d1 (a throwaway HOME, SHELL=/bin/bash: no shell files of the person). */
function connector(args) {
  let text = "", code = 0;
  mkdirSync(appHome(), { recursive: true }); mkdirSync(userHome(), { recursive: true });
  try {
    text = execFileSync("bash", [SBX, "exec", RUN, "d1", "env", `HOME=${userHome()}`, "SHELL=/bin/bash", CONN_BIN, "--home", appHome(), "--session", devEnv("d1").env.HC_SESSION, "--hc", devEnv("d1").hc, ...args, "--json"],
      { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 30000 });
  } catch (e) { text = e.stdout?.toString() ?? ""; code = e.status ?? -1; }
  let json = null;
  try { json = JSON.parse(text.trim().split("\n").pop()); } catch {}
  return { code, json };
}

// ---- the owner's HTTP client ------------------------------------------------------------------------
function client(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
  c.raw = async (method, path, body, { csrf = true } = {}) => {
    const h = { origin };
    if (body !== undefined) h["content-type"] = "application/json";
    if (c.cookie) h.cookie = c.cookie;
    if (c.csrf && csrf) h["x-csrf-token"] = c.csrf;
    return fetch(base + path, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
  };
  c.call = async (method, path, body, opts) => {
    const r = await c.raw(method, path, body, opts);
    let json = null;
    try { json = await r.json(); } catch {}
    return { status: r.status, json };
  };
  c.login = async () => {
    const r = await fetch(base + "/api/v1/auth/login", { method: "POST", headers: { origin, "content-type": "application/json" }, body: JSON.stringify({ username: "owner", password: PW }) });
    c.cookie = (r.headers.get("set-cookie") || "").split(";")[0]; c.csrf = (await r.json())?.csrf;
    return r.status;
  };
  c.reauth = async () => (await c.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  return c;
}

let info;
const started = new Date().toISOString();
try {
  if (!existsSync(CONN_BIN)) throw new Error(`no connector binary at ${CONN_BIN}`);
  try { sandbox(["destroy", RUN]); } catch {}
  const sshEnv = SSH_DIR ? { PATH: `${SSH_DIR}/bin:${process.env.PATH}`, REA_EXTRA_ROOTS: "fxf:/home/rea/work" } : {};
  info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S14 Hub", SHELL: `${ROOT}/scripts/m08/neutral-shell.sh`, ...sshEnv }).trim().split("\n").pop());
  const A = client(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  let r = await fetch(info.hub + "/api/v1/setup", { method: "POST", headers: { origin: A.origin, "content-type": "application/json" }, body: JSON.stringify({ token, username: "owner", password: PW }) });
  const lst = await A.login();
  const re = await A.reauth();
  const on = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  const machines = async () => (await A.call("GET", "/api/v2/machines")).json ?? [];
  await until(async () => (await machines()).some((m) => m.route === "hub-core" && m.state === "online"), 20000);
  const HUB = (await machines()).find((m) => m.route === "hub-core")?.machine_id;
  record("sandbox Hub up: owner, step-up, connectors on, its own core online", r.status === 200 && lst === 200 && re === 200 && on.status === 200 && !!HUB, `${r.status} ${lst} ${re} ${on.status}`);
  const hubNow = async () => (await A.call("GET", "/api/v2/hub")).json.server_time_ms;
  const write = async (mid, path, body, opts) => A.call("POST", `/api/v2/machines/${mid}${path}`, { op_id: opId(), issued_at: await hubNow(), ...body }, opts);

  // ======================= the Hub's own core: v2 routes over the M07 scripts =======================
  const WS = info.workspace;
  r = await A.call("GET", `/api/v2/machines/${HUB}/files/roots`);
  const HR = r.json?.roots?.[0]?.id;
  record("Hub core: v2 roots are its REA_GW_ROOTS (stable ids, route hub-core, files and git on)",
    r.status === 200 && /^m07-[0-9a-f]{16}$/.test(HR ?? "") && r.json?.roots?.[0]?.label === WS && r.json?.route === "hub-core" && r.json?.files === true && r.json?.git === true, JSON.stringify(r.json));
  // The sandbox workspace lies inside this repository's own checkout (<repo>/.tools/...): plain
  // git finds <repo>; the Hub must not.
  const plainTop = git(WS, "rev-parse", "--show-toplevel").trim();
  r = await A.call("GET", `/api/v2/machines/${HUB}/git/status?root=${HR}`);
  record("Hub core: a workspace inside a larger repository is not a repository (GIT_CEILING_DIRECTORIES); plain git finds the larger one",
    plainTop === ROOT && r.status === 404 && r.json?.error?.code === "not_found" && /not a git repository/.test(r.json?.error?.message ?? "") && !JSON.stringify(r.json).includes("gateway/"), `${redact(plainTop)} ${r.status} ${r.json?.error?.message}`);
  writeFileSync(`${WS}/hello.txt`, "hello from the hub core\n");
  r = await write(HUB, "/files/change", { op: "create", root: HR, path: "made.txt" });
  const made = r;
  r = await write(HUB, "/files/change", { op: "mkdir", root: HR, path: "dir" });
  const mk = r;
  r = await write(HUB, "/files/change", { op: "duplicate", root: HR, path: "hello.txt" });
  const dup = r;
  r = await write(HUB, "/files/change", { op: "rename", root: HR, path: "made.txt", to: "renamed.txt" });
  const ren = r;
  r = await write(HUB, "/files/change", { op: "move", root: HR, path: "renamed.txt", to: "dir/renamed.txt" });
  const mv = r;
  r = await write(HUB, "/files/change", { op: "trash", root: HR, path: "hello copy.txt" });
  const tr = r;
  const hubTrash = `${devEnv("hub").env.XDG_DATA_HOME}/Trash/files/hello copy.txt`;
  r = await A.call("GET", `/api/v2/machines/${HUB}/files/list?root=${HR}&path=`);
  const names = (r.json?.entries ?? []).map((e) => e.name);
  record("Hub core: create, mkdir, duplicate, rename, move and trash (to the device's own trash) through v2 with op_ids; listing relative to the root",
    [made, mk, dup, ren, mv, tr].every((x) => x.status === 200) && dup.json?.path === "hello copy.txt" && mv.json?.path === "dir/renamed.txt" && existsSync(`${WS}/dir/renamed.txt`) && existsSync(hubTrash) &&
      names.includes("hello.txt") && names.includes("dir") && !names.includes("hello copy.txt"),
    `${[made, mk, dup, ren, mv, tr].map((x) => x.status).join(",")} ${JSON.stringify(names)}`);
  r = await A.call("GET", `/api/v2/machines/${HUB}/files/preview?root=${HR}&path=hello.txt`);
  const pv = r;
  r = await A.call("GET", `/api/v2/machines/${HUB}/files/preview?root=${HR}&path=..%2F..%2Fdata%2Fsetup-token`);
  record("Hub core: preview inside the root; '..' refused before anything runs", pv.status === 200 && pv.json?.text === "hello from the hub core\n" && r.status === 422 && r.json?.error?.code === "invalid", `${pv.status} ${r.status}`);
  r = await write(HUB, "/files/upload", { step: "begin", root: HR, path: "up.bin" });
  const upHub = r;
  r = await A.call("GET", `/api/v2/machines/${HUB}/files/download?root=${HR}&path=hello.txt`);
  record("Hub core: uploads and downloads are desktop-only (501 not_available)", upHub.status === 501 && r.status === 501 && r.json?.error?.code === "not_available", `${upHub.status} ${r.status}`);
  // Git on the Hub core: its own repository now; no textconv; a commit once per op_id.
  repo(WS);
  const hubMarker = `${SB_ROOT}/${RUN}/hub-textconv-ran`;
  git(WS, "config", "diff.evil.textconv", `touch ${hubMarker}; cat`);
  writeFileSync(`${WS}/.gitattributes`, "*.bin diff=evil\n");
  writeFileSync(`${WS}/t.bin`, "one\n");
  git(WS, "add", ".gitattributes", "t.bin");
  git(WS, "commit", "-q", "-m", "base");
  writeFileSync(`${WS}/t.bin`, "two\n");
  r = await A.call("GET", `/api/v2/machines/${HUB}/git/diff?root=${HR}&path=t.bin`);
  const hubNoTextconv = !existsSync(hubMarker);
  // The positive control: plain git (without the external diff) runs the driver.
  git(WS, "diff", "--no-ext-diff", "--", "t.bin");
  const hubControl = existsSync(hubMarker);
  record("Hub core: git diff without textconv (the repository's driver never runs; plain git runs it: the control)", r.status === 200 && /-one\n\+two/.test(r.json?.diff ?? "") && hubNoTextconv && hubControl, `${r.status} control=${hubControl}`);
  const hubGitCfg = readFileSync(`${WS}/.git/config`, "utf8");
  const hubDotGit = [];
  for (const body of [{ op: "create", root: HR, path: ".git/hooks/planted" }, { op: "mkdir", root: HR, path: ".GIT" }, { op: "move", root: HR, path: "hello.txt", to: ".git/hello.txt" }, { op: "rename", root: HR, path: ".git/config", to: ".git/config.old" }]) {
    const x = await write(HUB, "/files/change", body);
    hubDotGit.push(x.status);
  }
  record("Hub core: no write names .git (create, mkdir .GIT, move into it, rename its config): 422, .git unchanged",
    hubDotGit.every((st) => st === 422) && !existsSync(`${WS}/.git/hooks/planted`) && existsSync(`${WS}/hello.txt`) && readFileSync(`${WS}/.git/config`, "utf8") === hubGitCfg, hubDotGit.join(","));
  // S14 review round 2: HEAD, an in-root link into .git, a folder that holds HEAD.
  symlinkSync(".git", `${WS}/g`);
  mkdirSync(`${WS}/bare.git/objects`, { recursive: true });
  writeFileSync(`${WS}/bare.git/HEAD`, "ref: refs/heads/main\n");
  writeFileSync(`${WS}/bare.git/config`, "[core]\n");
  const hubHead = [];
  for (const body of [{ op: "create", root: HR, path: "HEAD" }, { op: "rename", root: HR, path: "hello.txt", to: "head" }, { op: "move", root: HR, path: "hello.txt", to: "g/hello.txt" }, { op: "create", root: HR, path: "g/planted" }, { op: "create", root: HR, path: "bare.git/planted" }, { op: "rename", root: HR, path: "bare.git/config", to: "bare.git/config.old" }]) {
    const x = await write(HUB, "/files/change", body);
    hubHead.push(`${x.status}:${x.json?.error?.code}`);
  }
  record("Hub core: no write names HEAD, goes through a link into .git or lands in a folder holding HEAD: 422, nothing changed",
    hubHead.every((x) => x.startsWith("422:")) && !existsSync(`${WS}/HEAD`) && !existsSync(`${WS}/.git/hello.txt`) && !existsSync(`${WS}/.git/planted`) && !existsSync(`${WS}/bare.git/planted`) &&
      readFileSync(`${WS}/bare.git/config`, "utf8") === "[core]\n" && existsSync(`${WS}/hello.txt`), hubHead.join(","));
  // S14 review round 3: a git directory (or a folder holding one) is never duplicated (the copy
  // would be built in the open at its final name), never renamed or trashed; no commondir.
  mkdirSync(`${WS}/holder/deeper`, { recursive: true });
  execFileSync("cp", ["-R", `${WS}/bare.git`, `${WS}/holder/deeper/inner.git`]);
  const hubDup = [];
  for (const body of [{ op: "duplicate", root: HR, path: "bare.git" }, { op: "duplicate", root: HR, path: "holder" }, { op: "rename", root: HR, path: "bare.git", to: "bare2.git" }, { op: "trash", root: HR, path: "bare.git" }, { op: "create", root: HR, path: "commondir" }]) {
    const x = await write(HUB, "/files/change", body);
    hubDup.push(`${x.status}:${x.json?.error?.code}`);
  }
  record("Hub core: a git directory or a folder holding one is never duplicated, a git directory never renamed or trashed, no commondir: 422, nothing copied or moved",
    hubDup.every((x) => x.startsWith("422:")) && !existsSync(`${WS}/bare.git copy`) && !existsSync(`${WS}/holder copy`) && !existsSync(`${WS}/bare2.git`) && existsSync(`${WS}/bare.git/HEAD`) && !existsSync(`${WS}/commondir`), hubDup.join(","));
  rmSync(`${WS}/holder`, { recursive: true });
  rmSync(`${WS}/g`);
  rmSync(`${WS}/bare.git`, { recursive: true });
  // S14 narrowing: dotfiles, dot-folders and short names are never written (422 protected_path),
  // a folder holding one never duplicated, a link into a dot-folder never written through.
  mkdirSync(`${WS}/cfg/.config`, { recursive: true });
  writeFileSync(`${WS}/cfg/.config/app.conf`, "keep\n");
  mkdirSync(`${WS}/plainhold/deep`, { recursive: true });
  writeFileSync(`${WS}/plainhold/deep/.envrc`, "echo hi\n");
  symlinkSync("cfg/.config", `${WS}/cl`);
  const hubProt = [];
  for (const body of [{ op: "create", root: HR, path: ".bashrc" }, { op: "mkdir", root: HR, path: ".config" }, { op: "rename", root: HR, path: "hello.txt", to: ".gitattributes" }, { op: "move", root: HR, path: "cfg/.config/app.conf", to: "app.conf" },
    { op: "trash", root: HR, path: ".gitattributes" }, { op: "create", root: HR, path: "GITIGN~1" }, { op: "duplicate", root: HR, path: "plainhold" }, { op: "create", root: HR, path: "cl/planted" }]) {
    const x = await write(HUB, "/files/change", body);
    hubProt.push(`${x.status}:${x.json?.error?.code}`);
  }
  record("S14 narrowing, Hub core: dotfiles, dot-folders and short names are never written, a folder holding one never duplicated, a link into a dot-folder never written through: 422 protected_path, nothing changed",
    hubProt.every((x) => x === "422:protected_path") && !existsSync(`${WS}/.bashrc`) && !existsSync(`${WS}/.config`) && existsSync(`${WS}/hello.txt`) && readFileSync(`${WS}/cfg/.config/app.conf`, "utf8") === "keep\n" &&
      !existsSync(`${WS}/plainhold copy`) && !existsSync(`${WS}/cfg/.config/planted`), hubProt.join(","));
  rmSync(`${WS}/cl`);
  rmSync(`${WS}/cfg`, { recursive: true });
  rmSync(`${WS}/plainhold`, { recursive: true });
  // S14 narrowing: Git is read-only on the Hub core until REA_GW_GIT_WRITE names it.
  const rootsOff = await A.call("GET", `/api/v2/machines/${HUB}/files/roots`);
  const stOff = await write(HUB, "/git/stage", { root: HR, paths: ["hello.txt"] });
  const cOff = await write(HUB, "/git/commit", { root: HR, message: "off" });
  const statusOff = await A.call("GET", `/api/v2/machines/${HUB}/git/status?root=${HR}`);
  record("S14 narrowing, Hub core: git writes off by default (roots git_write false; stage and commit 403 capability_disabled naming REA_GW_GIT_WRITE; nothing staged); status still answered",
    rootsOff.json?.git === true && rootsOff.json?.git_write === false && stOff.status === 403 && stOff.json?.error?.code === "capability_disabled" && /REA_GW_GIT_WRITE/.test(stOff.json?.error?.message ?? "") &&
      cOff.status === 403 && git(WS, "diff", "--cached", "--name-only").trim() === "" && git(WS, "rev-list", "--count", "HEAD").trim() === "1" && statusOff.status === 200,
    `${JSON.stringify(rootsOff.json)} ${stOff.status} ${cOff.status} ${statusOff.status}`);
  // Turned on: the Hub restarted with REA_GW_GIT_WRITE=@hub (its data kept, the session too; its
  // launch script keeps only REA_GW_* variables, so the hub-start environment goes in again).
  // S14 narrowing review F2: the restart gets the isolated ssh wrapper's PATH too (sshEnv), so the
  // restarted Hub's ssh never reads the person's ~/.ssh; the leg below checks that first.
  const restartHub = async (gitWrite) => {
    const launch = `${dirname(info.data)}/launch.sh`;
    const text = readFileSync(launch, "utf8").replace(/^export REA_GW_GIT_WRITE=.* # m08-files\n/m, "");
    writeFileSync(launch, text.replace("set -euo pipefail\n", `set -euo pipefail\nexport REA_GW_GIT_WRITE=${gitWrite} REA_HUB_CONNECTORS=1 REA_HUB_NAME='S14 Hub' SHELL='${ROOT}/scripts/m08/neutral-shell.sh' # m08-files\n`));
    sandbox(["hub-restart", RUN], sshEnv);
    await until(async () => { try { return (await A.call("GET", "/api/v2/machines")).json?.some?.((m) => m.route === "hub-core" && m.state === "online"); } catch { return false; } }, 20000);
    // The step-up lives in the Hub process: again after the restart (pairing needs it below).
    await A.reauth();
  };
  // run-m08.sh's isolated-ssh check (REA_SSH_CHECK_ONLY=1): the process listening on the Hub's
  // port must reach an ssh wrapper under <repo>/.tools/m08 whose known_hosts all lie there.
  const sshIsolated = () => {
    try {
      const o = execFileSync("bash", [`${ROOT}/web/e2e/run-m08.sh`, RUN, String(port), "chrome"], { cwd: ROOT, env: { ...process.env, M08_SANDBOX_ROOT: SB_ROOT, REA_SSH_TARGET: SSH_TARGET, REA_SSH_CHECK_ONLY: "1" }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 30000 });
      return { ok: /isolated-ssh check passed/.test(o), text: o.trim() };
    } catch (e) {
      return { ok: false, text: `${e.stdout ?? ""} ${e.stderr ?? ""}`.trim() };
    }
  };
  await restartHub("@hub");
  const rootsOn = await A.call("GET", `/api/v2/machines/${HUB}/files/roots`);
  record("S14 narrowing, Hub core: REA_GW_GIT_WRITE=@hub turns git writes on (roots git_write true)", rootsOn.status === 200 && rootsOn.json?.git_write === true, JSON.stringify(rootsOn.json));
  r = await write(HUB, "/git/stage", { root: HR, paths: ["hello.txt"] });
  const st1 = r;
  const commitOp = opId();
  const commitBody = { op_id: commitOp, issued_at: await hubNow(), root: HR, message: "hub commit" };
  r = await A.call("POST", `/api/v2/machines/${HUB}/git/commit`, commitBody);
  const c1 = r;
  writeFileSync(`${WS}/again.txt`, "x\n");
  git(WS, "add", "again.txt");
  r = await A.call("POST", `/api/v2/machines/${HUB}/git/commit`, commitBody);
  record("Hub core: stage and commit; the same op_id again gets the stored answer and commits nothing",
    st1.status === 200 && c1.status === 200 && /^[0-9a-f]{7,}$/.test(c1.json?.commit ?? "") && r.status === 200 && r.json?.commit === c1.json?.commit && git(WS, "rev-list", "--count", "HEAD").trim() === "2",
    `${st1.status} ${c1.status} ${c1.json?.commit} ${r.json?.commit} count=${git(WS, "rev-list", "--count", "HEAD").trim()}`);

  // ======================= a Hub-SSH machine: the same v2 routes through `on: fxf` =================
  const iso = SSH_DIR ? sshIsolated() : { ok: false, text: "" };
  if (SSH_DIR) record("Hub-SSH: the restarted Hub's ssh is the isolated wrapper (run-m08.sh's check: its known_hosts under <repo>/.tools/m08, never ~/.ssh); otherwise the leg is not run", iso.ok, iso.text);
  if (SSH_DIR && iso.ok) {
    remote("cd ~ && rm -rf .git work .local/share/Trash && git init -q -b main && git config user.name S14 && git config user.email s14@example.invalid && git config commit.gpgsign false && git config core.hooksPath /dev/null && mkdir -p work && printf 'remote\\n' > work/r.txt && git add work/r.txt && git commit -q -m outer && ln -sfn /etc work/etc-link");
    const pvk = await A.call("POST", "/api/v2/machines/host-key", { target: SSH_TARGET });
    await A.reauth();
    r = await A.call("POST", "/api/v2/machines", { target: SSH_TARGET, name: "fxf", host_key_fpr_confirmed: pvk.json?.fingerprint });
    const FX = r.json?.machine_id;
    const fxOn = await until(async () => (await A.call("GET", `/api/v2/machines/${FX}`)).json?.state === "online", 20000);
    r = await A.call("GET", `/api/v2/machines/${FX}/files/roots`);
    const SR = r.json?.roots?.[0]?.id;
    record("Hub-SSH: the fixture added with its host key confirmed; its v2 root is its REA_GW_ROOTS entry (route hub-ssh)",
      !!FX && fxOn && r.status === 200 && r.json?.route === "hub-ssh" && r.json?.roots?.[0]?.label === "/home/rea/work" && /^m07-/.test(SR ?? ""), `${FX} ${fxOn} ${JSON.stringify(r.json)}`);
    const remoteTop = remote("git -C ~/work rev-parse --show-toplevel").trim();
    r = await A.call("GET", `/api/v2/machines/${FX}/git/status?root=${SR}`);
    record("Hub-SSH: a root inside a larger repository on the remote machine is not a repository (plain git there finds /home/rea)",
      remoteTop === "/home/rea" && r.status === 404 && /not a git repository/.test(r.json?.error?.message ?? ""), `${remoteTop} ${r.status} ${r.json?.error?.message}`);
    r = await A.call("GET", `/api/v2/machines/${FX}/files/list?root=${SR}&path=`);
    const sl = r;
    r = await A.call("GET", `/api/v2/machines/${FX}/files/preview?root=${SR}&path=r.txt`);
    const sp = r;
    r = await A.call("GET", `/api/v2/machines/${FX}/files/preview?root=${SR}&path=etc-link%2Fpasswd`);
    record("Hub-SSH: list and preview inside; a link out of the root (to /etc) refused, nothing of it shown",
      sl.status === 200 && (sl.json?.entries ?? []).some((e) => e.name === "r.txt") && sp.status === 200 && sp.json?.text === "remote\n" && r.status === 422 && !JSON.stringify(r.json).includes("root:"),
      `${sl.status} ${sp.status} ${r.status} ${r.json?.error?.message}`);
    r = await write(FX, "/files/change", { op: "create", root: SR, path: "made.txt" });
    const sc = r;
    r = await write(FX, "/files/change", { op: "trash", root: SR, path: "made.txt" });
    const trashed = remote("ls ~/.local/share/Trash/files 2>/dev/null || true").split("\n").includes("made.txt");
    r = await write(FX, "/files/change", { op: "create", root: SR, path: "etc-link/planted" });
    record("Hub-SSH: create, trash to the remote user's trash; a create through the link out refused",
      sc.status === 200 && trashed && r.status === 422 && remote("test -e /etc/planted && echo yes || echo no").trim() === "no", `${sc.status} trashed=${trashed} ${r.status}`);
    remote("cd ~/work && git init -q -b main && git config user.name S14 && git config user.email s14@example.invalid && git config commit.gpgsign false && git config core.hooksPath /dev/null && git config diff.evil.textconv 'touch /tmp/s14-textconv-ran; cat' && printf '*.bin diff=evil\\n' > .gitattributes && printf 'one\\n' > t.bin && git add .gitattributes t.bin && git commit -q -m base && printf 'two\\n' > t.bin");
    // S14 narrowing review F3: dotfiles are never written on the Hub-SSH machine either (422
    // protected_path, nothing changed there), and its git writes stay off until REA_GW_GIT_WRITE
    // names fxf (roots say so; stage and commit 403 capability_disabled naming it; nothing staged).
    const fxProt = [];
    for (const body of [{ op: "create", root: SR, path: ".bashrc" }, { op: "mkdir", root: SR, path: ".config" }, { op: "rename", root: SR, path: "r.txt", to: ".profile" }, { op: "create", root: SR, path: "GITIGN~1" }]) {
      const x = await write(FX, "/files/change", body);
      fxProt.push(`${x.status}:${x.json?.error?.code}`);
    }
    record("Hub-SSH (S14 narrowing): dotfiles, dot-folders and short names are never written: 422 protected_path, nothing changed there",
      fxProt.every((x) => x === "422:protected_path") && remote("cd ~/work && ls -A").split("\n").every((n) => ![".bashrc", ".config", ".profile", "GITIGN~1"].includes(n)) && remote("test -f ~/work/r.txt && echo yes || echo no").trim() === "yes", fxProt.join(","));
    const fxRootsOff = await A.call("GET", `/api/v2/machines/${FX}/files/roots`);
    const fxStOff = await write(FX, "/git/stage", { root: SR, paths: ["r.txt"] });
    const fxCOff = await write(FX, "/git/commit", { root: SR, message: "off" });
    record("Hub-SSH (S14 narrowing): git writes off while REA_GW_GIT_WRITE names only @hub (roots git_write false; stage and commit 403 capability_disabled naming REA_GW_GIT_WRITE and fxf; nothing staged)",
      fxRootsOff.json?.git === true && fxRootsOff.json?.git_write === false && fxStOff.status === 403 && fxStOff.json?.error?.code === "capability_disabled" && /REA_GW_GIT_WRITE/.test(fxStOff.json?.error?.message ?? "") && /fxf/.test(fxStOff.json?.error?.message ?? "") &&
        fxCOff.status === 403 && remote("git -C ~/work diff --cached --name-only").trim() === "" && remote("git -C ~/work rev-list --count HEAD").trim() === "1",
      `${JSON.stringify(fxRootsOff.json)} ${fxStOff.status} ${fxCOff.status}`);
    // On: the Hub restarted with REA_GW_GIT_WRITE=@hub,fxf (the isolated ssh checked again).
    await restartHub("@hub,fxf");
    const iso2 = sshIsolated();
    const fxBack = await until(async () => (await A.call("GET", `/api/v2/machines/${FX}`)).json?.state === "online", 30000);
    const fxRootsOn = await A.call("GET", `/api/v2/machines/${FX}/files/roots`);
    record("Hub-SSH (S14 narrowing): REA_GW_GIT_WRITE=@hub,fxf turns its git writes on (roots git_write true); the restarted Hub's ssh is still the isolated wrapper",
      iso2.ok && fxBack && fxRootsOn.json?.git_write === true, `${iso2.ok} ${fxBack} ${JSON.stringify(fxRootsOn.json)} ${iso2.ok ? "" : iso2.text}`);
    r = await A.call("GET", `/api/v2/machines/${FX}/git/diff?root=${SR}&path=t.bin`);
    const sd = r;
    const sNoTextconv = remote("test -e /tmp/s14-textconv-ran && echo yes || echo no").trim() === "no";
    // The positive control on the remote machine: plain git (without the external diff) runs it.
    const sControl = remote("cd ~/work && git diff --no-ext-diff -- t.bin >/dev/null; test -e /tmp/s14-textconv-ran && echo yes || echo no; rm -f /tmp/s14-textconv-ran").trim() === "yes";
    r = await write(FX, "/git/stage", { root: SR, paths: ["r.txt"] });
    const sst = r;
    const sBody = { op_id: opId(), issued_at: await hubNow(), root: SR, message: "ssh commit" };
    const sc1 = await A.call("POST", `/api/v2/machines/${FX}/git/commit`, sBody);
    remote("cd ~/work && git add t.bin");
    const sc2 = await A.call("POST", `/api/v2/machines/${FX}/git/commit`, sBody);
    const sCount = remote("git -C ~/work rev-list --count HEAD").trim();
    record("Hub-SSH: diff without textconv (plain git there runs it: the control), stage, commit; the same op_id again commits nothing",
      sd.status === 200 && /-one\n\+two/.test(sd.json?.diff ?? "") && sNoTextconv && sControl && sst.status === 200 &&
        sc1.status === 200 && sc2.status === 200 && sc2.json?.commit === sc1.json?.commit && sCount === "2",
      `${sd.status} control=${sControl} ${sst.status} ${sc1.status} ${sc1.json?.commit} ${sc2.json?.commit} count=${sCount}`);
    const sCfg = remote("cat ~/work/.git/config");
    const sDot = [];
    for (const body of [{ op: "create", root: SR, path: ".git/hooks/planted" }, { op: "move", root: SR, path: "r.txt", to: ".git/r.txt" }]) sDot.push((await write(FX, "/files/change", body)).status);
    record("Hub-SSH: no write names .git: 422, the remote .git unchanged",
      sDot.every((st) => st === 422) && remote("test -e ~/work/.git/hooks/planted && echo yes || echo no").trim() === "no" && remote("cat ~/work/.git/config") === sCfg, sDot.join(","));
  }

  // ======================= the desktop: pair, review, its shared folders ===========================
  sandbox(["core-start", RUN, "d1"]);
  const D = `${SB_ROOT}/${RUN}/d1-roots`;
  const WORK = `${D}/work`, OUTSIDE = `${D}/outside`, OUTER = `${D}/outer`, INNER = `${OUTER}/inner`;
  mkdirSync(OUTSIDE, { recursive: true });
  writeFileSync(`${OUTSIDE}/secret`, "SECRET\n");
  repo(WORK);
  writeFileSync(`${WORK}/readme.md`, "# work\n");
  git(WORK, "add", "readme.md");
  git(WORK, "commit", "-q", "-m", "first");
  symlinkSync(OUTSIDE, `${WORK}/out`);
  symlinkSync("../outside/secret", `${WORK}/rel-secret`);
  repo(OUTER);
  // A root holding only a `.git` file naming a repository outside every root (planted locally:
  // Files refuses to write one).
  const GITFILE = `${D}/gitfile`;
  mkdirSync(GITFILE, { recursive: true });
  writeFileSync(`${GITFILE}/.git`, `gitdir: ${OUTER}/.git\n`);
  mkdirSync(INNER, { recursive: true });
  writeFileSync(`${INNER}/inner.txt`, "inside the larger repository\n");
  git(OUTER, "add", "inner/inner.txt");
  git(OUTER, "commit", "-q", "-m", "outer");
  const win = await A.call("POST", "/api/v2/pairing/windows");
  const pair = connector(["pair", "--hub", info.hub, "--code", win.json?.code ?? "", "--name", "S14 Desk", "--key-store", "file", "--allow-insecure-loopback"]);
  const ap = await A.call("POST", `/api/v2/pairing/requests/${pair.json?.request_id}/approve`, { fingerprint_confirmed: true });
  const MD = ap.json?.machine_id;
  const roots = JSON.stringify([{ id: "work", label: "Work", path: WORK }, { id: "inner", label: "Inner", path: INNER }, { id: "gitfile", label: "Gitfile", path: GITFILE }]);
  const pol = connector(["policy", "set", `roots=${roots}`]);
  await until(() => connector(["status"]).json?.state === "online", 30000, 400);
  await until(async () => (await A.call("GET", `/api/v2/machines/${MD}`)).json?.state === "pending_review", 15000);
  r = await A.call("POST", `/api/v2/machines/${MD}/review`, { accept: true });
  const online = await until(async () => (await A.call("GET", `/api/v2/machines/${MD}`)).json?.state === "online", 15000);
  record("the desktop pairs with three shared folders and is accepted (online)", pair.code === 0 && ap.status === 200 && pol.code === 0 && r.status === 200 && online, `${pair.code} ${ap.status} ${pol.code} ${r.status} ${online} win=${win.status}:${win.json?.error?.code ?? ""} pair=${JSON.stringify(pair.json?.error ?? null)}`);
  const base = `/api/v2/machines/${MD}`;

  // files and git off (the default after pairing): capability_disabled, nothing runs.
  r = await A.call("GET", `${base}/files/roots`);
  const roots0 = r;
  r = await A.call("GET", `${base}/files/list?root=work&path=`);
  const list0 = r;
  r = await write(MD, "/files/change", { op: "create", root: "work", path: "nope.txt" });
  const create0 = r;
  r = await A.call("GET", `${base}/git/status?root=work`);
  record("files and git off (the pairing default): roots say so; list, create and git status are 403 capability_disabled; nothing is created",
    roots0.status === 200 && roots0.json?.files === false && roots0.json?.git === false && roots0.json?.roots?.length === 3 && roots0.json?.roots?.every((x) => x.path === undefined) &&
      list0.status === 403 && list0.json?.error?.code === "capability_disabled" && create0.status === 403 && r.status === 403 && !existsSync(`${WORK}/nope.txt`),
    `${JSON.stringify(roots0.json)} ${list0.status} ${create0.status} ${r.status}`);
  connector(["policy", "set", "capabilities.files=true", "capabilities.git=true"]);
  const filesOn = await until(async () => (await A.call("GET", `${base}/files/list?root=work&path=`)).status === 200, 8000, 250);
  r = await A.call("GET", `${base}/files/list?root=work&path=`);
  const kinds = Object.fromEntries((r.json?.entries ?? []).map((e) => [e.name, e.kind]));
  record("files on: the listing (folders first, links as links) within 8 s of the local policy change", filesOn && kinds["readme.md"] === "file" && kinds.out === "link" && kinds[".git"] === "folder", JSON.stringify(kinds));

  // reads and writes inside, links out refused
  r = await A.call("GET", `${base}/files/preview?root=work&path=readme.md`);
  const p1 = r;
  const refusedRead = [];
  for (const p of ["out/secret", "rel-secret", "..%2Foutside%2Fsecret", `${encodeURIComponent(OUTSIDE)}%2Fsecret`]) {
    const x = await A.call("GET", `${base}/files/preview?root=work&path=${p}`);
    refusedRead.push([p, x.status, x.json?.error?.code, JSON.stringify(x.json).includes("SECRET")]);
  }
  record("TM-19: preview inside; a link out (absolute or relative), '..' and an absolute path are refused (422) and never show the content",
    p1.status === 200 && p1.json?.text === "# work\n" && refusedRead.every(([, s, , leak]) => s === 422 && !leak), JSON.stringify(refusedRead));
  const before = readdirSync(OUTSIDE).sort().join(",");
  const w = {};
  for (const [k, body] of Object.entries({
    create: { op: "create", root: "work", path: "notes.txt" },
    mkdir: { op: "mkdir", root: "work", path: "docs" },
    rename: { op: "rename", root: "work", path: "notes.txt", to: "notes2.txt" },
    move: { op: "move", root: "work", path: "notes2.txt", to: "docs/notes.txt" },
    duplicate: { op: "duplicate", root: "work", path: "readme.md" },
    trash: { op: "trash", root: "work", path: "readme copy.md" },
    overwrite: { op: "move", root: "work", path: "docs/notes.txt", to: "readme.md" },
    planted: { op: "create", root: "work", path: "out/planted" },
    trashLink: { op: "trash", root: "work", path: "out" },
  })) w[k] = await write(MD, "/files/change", body);
  const deskTrash = `${devEnv("d1").env.XDG_DATA_HOME}/Trash`;
  record("create, mkdir, rename, move, duplicate and trash on the desktop (to its own trash: files/ and a .trashinfo)",
    ["create", "mkdir", "rename", "move", "duplicate", "trash"].every((k) => w[k].status === 200) && existsSync(`${WORK}/docs/notes.txt`) && w.duplicate.json?.path === "readme copy.md" &&
      !existsSync(`${WORK}/readme copy.md`) && existsSync(`${deskTrash}/files/readme copy.md`) && /^\[Trash Info\]\nPath=.*readme%20copy\.md\nDeletionDate=\d{4}-/.test(readFileSync(`${deskTrash}/info/readme copy.md.trashinfo`, "utf8")),
    Object.entries(w).map(([k, x]) => `${k}=${x.status}`).join(" "));
  record("never overwrite; no write through a link out; a link itself is never trashed: 422, the readme and the outside folder unchanged",
    w.overwrite.status === 422 && /already exists/.test(w.overwrite.json?.error?.message ?? "") && readFileSync(`${WORK}/readme.md`, "utf8") === "# work\n" &&
      w.planted.status === 422 && w.trashLink.status === 422 && readdirSync(OUTSIDE).sort().join(",") === before && existsSync(`${WORK}/out`),
    JSON.stringify({ overwrite: [w.overwrite.status, w.overwrite.json?.error?.message], readme: readFileSync(`${WORK}/readme.md`, "utf8"), planted: w.planted.status, trashLink: [w.trashLink.status, w.trashLink.json?.error?.message], outside: readdirSync(OUTSIDE), before, out: existsSync(`${WORK}/out`) }));

  // upload and download in chunks
  const data = randomBytes(600 * 1024);
  let t0 = Date.now();
  r = await write(MD, "/files/upload", { step: "begin", root: "work", path: "docs/blob.bin" });
  const transfer = r.json?.transfer;
  const steps = [r.status];
  for (let off = 0; off < data.length; off += 256 * 1024) {
    const x = await write(MD, "/files/upload", { step: "chunk", root: "work", path: "docs/blob.bin", transfer, offset: off, data: b64u(data.subarray(off, off + 256 * 1024)) });
    steps.push(x.status);
  }
  r = await write(MD, "/files/upload", { step: "finish", root: "work", path: "docs/blob.bin", transfer });
  steps.push(r.status);
  metrics.upload_600k_ms = Date.now() - t0;
  const uploaded = existsSync(`${WORK}/docs/blob.bin`) && sha(readFileSync(`${WORK}/docs/blob.bin`)) === sha(data);
  t0 = Date.now();
  const dl = await A.raw("GET", `${base}/files/download?root=work&path=docs%2Fblob.bin`);
  const got = Buffer.from(await dl.arrayBuffer());
  metrics.download_600k_ms = Date.now() - t0;
  record("upload (begin, 3 chunks, finish) and download stream the same bytes (600 KiB, sha256), as an attachment",
    steps.every((s) => s === 200) && uploaded && dl.status === 200 && sha(got) === sha(data) && /^attachment; /.test(dl.headers.get("content-disposition") ?? "") && dl.headers.get("content-length") === String(data.length),
    `${steps.join(",")} ${dl.status} ${got.length} ${metrics.upload_600k_ms}/${metrics.download_600k_ms} ms`);
  r = await write(MD, "/files/upload", { step: "begin", root: "work", path: "docs/blob.bin" });
  const dlOut = await A.call("GET", `${base}/files/download?root=work&path=out%2Fsecret`);
  record("an upload never replaces an existing file; a download through a link out is refused", r.status === 422 && /already exists/.test(r.json?.error?.message ?? "") && dlOut.status === 422 && !JSON.stringify(dlOut.json).includes("SECRET"), `${r.status} ${dlOut.status}`);

  // no write names .git (S14 review): uploads, mkdir, moves into it, its config moved away
  const deskCfg = readFileSync(`${WORK}/.git/config`, "utf8");
  const deskDot = [];
  deskDot.push((await write(MD, "/files/upload", { step: "begin", root: "work", path: ".git/config2" })).status);
  deskDot.push((await write(MD, "/files/upload", { step: "begin", root: "work", path: ".GIT/hooks/pre-commit" })).status);
  for (const body of [{ op: "mkdir", root: "work", path: ".git/x" }, { op: "move", root: "work", path: "docs/notes.txt", to: ".git/notes.txt" }, { op: "rename", root: "work", path: ".git/config", to: ".git/config.old" }, { op: "trash", root: "work", path: ".git" }])
    deskDot.push((await write(MD, "/files/change", body)).status);
  record("TM-19: no write names .git on the desktop (upload, mkdir, move into it, rename its config, trash it): 422, .git unchanged",
    deskDot.every((st) => st === 422) && readFileSync(`${WORK}/.git/config`, "utf8") === deskCfg && !existsSync(`${WORK}/.git/config2`) && existsSync(`${WORK}/docs/notes.txt`), deskDot.join(","));
  // S14 narrowing: dotfiles, dot-folders and short names (422 protected_path), a folder holding one.
  mkdirSync(`${WORK}/dh/sub`, { recursive: true });
  writeFileSync(`${WORK}/dh/sub/.env`, "K=V\n");
  const deskProt = [];
  deskProt.push(await write(MD, "/files/upload", { step: "begin", root: "work", path: ".gitattributes" }));
  for (const body of [{ op: "create", root: "work", path: ".gitmodules" }, { op: "mkdir", root: "work", path: "docs/.config" }, { op: "rename", root: "work", path: "docs/notes.txt", to: "docs/.bashrc" }, { op: "move", root: "work", path: "dh/sub/.env", to: "env" },
    { op: "trash", root: "work", path: ".git" }, { op: "create", root: "work", path: "BASHRC~1" }, { op: "duplicate", root: "work", path: "dh" }])
    deskProt.push(await write(MD, "/files/change", body));
  record("S14 narrowing, desktop: dotfiles, dot-folders and short names are never written, a folder holding one never duplicated: 422 protected_path, nothing changed",
    deskProt.every((x) => x.status === 422 && x.json?.error?.code === "protected_path") && !existsSync(`${WORK}/.gitattributes`) && !existsSync(`${WORK}/.gitmodules`) && existsSync(`${WORK}/docs/notes.txt`) &&
      existsSync(`${WORK}/dh/sub/.env`) && !existsSync(`${WORK}/dh copy`) && existsSync(`${WORK}/.git/config`), deskProt.map((x) => `${x.status}:${x.json?.error?.code}`).join(","));
  rmSync(`${WORK}/dh`, { recursive: true });
  // S14 review round 2: HEAD, an in-root link into .git, a folder that holds HEAD, upload
  // temporary names.
  symlinkSync(".git", `${WORK}/g`);
  mkdirSync(`${WORK}/proj.git/objects`, { recursive: true });
  writeFileSync(`${WORK}/proj.git/HEAD`, "ref: refs/heads/main\n");
  writeFileSync(`${WORK}/proj.git/config`, "[core]\n");
  const deskHead = [];
  deskHead.push((await write(MD, "/files/upload", { step: "begin", root: "work", path: "HEAD" })).status);
  deskHead.push((await write(MD, "/files/upload", { step: "begin", root: "work", path: "g/config2" })).status);
  deskHead.push((await write(MD, "/files/upload", { step: "begin", root: "work", path: "proj.git/config2" })).status);
  for (const body of [{ op: "rename", root: "work", path: "docs/notes.txt", to: "docs/Head" }, { op: "move", root: "work", path: "docs/notes.txt", to: "g/notes.txt" }, { op: "rename", root: "work", path: "proj.git/config", to: "proj.git/config.old" }, { op: "rename", root: "work", path: "docs/notes.txt", to: "docs/.n.rea-upload-tr_00" }])
    deskHead.push((await write(MD, "/files/change", body)).status);
  record("TM-19: no write on the desktop names HEAD or an upload temporary name, goes through a link into .git or lands in a folder holding HEAD: 422, nothing changed",
    deskHead.every((st) => st === 422) && readFileSync(`${WORK}/.git/config`, "utf8") === deskCfg && !existsSync(`${WORK}/.git/notes.txt`) && !existsSync(`${WORK}/.git/config2`) && !existsSync(`${WORK}/proj.git/config2`) &&
      readFileSync(`${WORK}/proj.git/config`, "utf8") === "[core]\n" && existsSync(`${WORK}/docs/notes.txt`), deskHead.join(","));
  // S14 review round 3: the same on the desktop (its copy is also built under a reserved name).
  mkdirSync(`${WORK}/holder/deeper`, { recursive: true });
  execFileSync("cp", ["-R", `${WORK}/proj.git`, `${WORK}/holder/deeper/inner.git`]);
  const deskDup = [];
  for (const body of [{ op: "duplicate", root: "work", path: "proj.git" }, { op: "duplicate", root: "work", path: "holder" }, { op: "rename", root: "work", path: "proj.git", to: "p2.git" }, { op: "trash", root: "work", path: "proj.git" }, { op: "create", root: "work", path: "docs/commondir" }, { op: "create", root: "work", path: "docs/.n.rea-dup-00" }])
    deskDup.push((await write(MD, "/files/change", body)).status);
  record("TM-19: on the desktop a git directory or a folder holding one is never duplicated, a git directory never renamed or trashed, commondir and copy names reserved: 422, nothing copied or moved",
    deskDup.every((st) => st === 422) && !existsSync(`${WORK}/proj.git copy`) && !existsSync(`${WORK}/holder copy`) && !existsSync(`${WORK}/p2.git`) && existsSync(`${WORK}/proj.git/HEAD`) &&
      !readdirSync(WORK).some((n) => n.includes(".rea-dup-")), deskDup.join(","));
  rmSync(`${WORK}/holder`, { recursive: true });
  rmSync(`${WORK}/g`);
  rmSync(`${WORK}/proj.git`, { recursive: true });
  // S14 review round 3 (TM-11): a shared folder that holds the desktop's app home (its policy.json
  // is the local consent): accepted with a warning, and nothing in the app home is read, listed,
  // uploaded, renamed or trashed from the Hub.
  const DEV = `${SB_ROOT}/${RUN}/d1`;
  const withHome = JSON.stringify([...JSON.parse(roots), { id: "dev", label: "Device", path: DEV }]);
  const polHome = connector(["policy", "set", `roots=${withHome}`]);
  const devOn = await until(async () => (await A.call("GET", `${base}/files/list?root=dev&path=`)).status === 200, 8000, 250);
  const polBefore = readFileSync(`${appHome()}/connector/policy.json`, "utf8");
  const ah = [];
  ah.push((await A.call("GET", `${base}/files/preview?root=dev&path=apphome%2Fconnector%2Fpolicy.json`)).status);
  ah.push((await A.call("GET", `${base}/files/list?root=dev&path=apphome%2Fconnector`)).status);
  ah.push((await A.call("GET", `${base}/files/list?root=dev&path=apphome`)).status);
  ah.push((await write(MD, "/files/upload", { step: "begin", root: "dev", path: "apphome/connector/p2.json" })).status);
  for (const body of [{ op: "rename", root: "dev", path: "apphome/connector/policy.json", to: "apphome/connector/old.json" }, { op: "trash", root: "dev", path: "apphome" }, { op: "create", root: "dev", path: "apphome/settings2.json" }])
    ah.push((await write(MD, "/files/change", body)).status);
  // S14 review round 4: Git is not offered for a shared folder that holds the app home (a stage
  // then a staged diff would read any file of it), whatever is inside.
  const ahGit = await A.call("GET", `${base}/git/status?root=dev`);
  const warned = (re) => (polHome.json?.warnings ?? []).some((w) => re.test(w));
  record("TM-11/TM-19: a shared folder holding the desktop's app home is accepted with warnings (the app home, Git not offered, its configuration folders); nothing in the app home is read, listed, uploaded, renamed or trashed from the Hub (422), policy.json unchanged; git status there is refused (422)",
    polHome.code === 0 && warned(/app's own folder/) && warned(/Git is not offered/) && warned(/configuration or data folders/) && devOn && ah.every((st) => st === 422) && readFileSync(`${appHome()}/connector/policy.json`, "utf8") === polBefore &&
      !existsSync(`${appHome()}/connector/p2.json`) && !existsSync(`${appHome()}/settings2.json`) && ahGit.status === 422 && /not offered/.test(ahGit.json?.error?.message ?? ""),
    `${polHome.code} warnings=${JSON.stringify(polHome.json?.warnings)} on=${devOn} ${ah.join(",")} git=${ahGit.status} ${ahGit.json?.error?.message}`);
  connector(["policy", "set", `roots=${roots}`]);
  await until(async () => (await A.call("GET", `${base}/files/list?root=dev&path=`)).status === 404, 8000, 250);

  // git on the desktop
  const marker = `${D}/textconv-ran`;
  git(WORK, "config", "diff.evil.textconv", `touch ${marker}; cat`);
  writeFileSync(`${WORK}/.gitattributes`, "*.bin diff=evil\n");
  git(WORK, "add", ".gitattributes");
  git(WORK, "commit", "-q", "-m", "attrs");
  writeFileSync(`${WORK}/readme.md`, "# work\nchanged\n");
  r = await A.call("GET", `${base}/git/status?root=work`);
  const files = Object.fromEntries((r.json?.files ?? []).map((f) => [f.path, `${f.index}${f.worktree}`]));
  const st = r;
  r = await A.call("GET", `${base}/git/diff?root=work&path=readme.md`);
  const df = r;
  r = await A.call("GET", `${base}/git/diff?root=work&path=docs%2Fblob.bin`);
  const deskNoTextconv = !existsSync(marker);
  // A tracked .bin changed: the connector's diff runs no driver; plain git (without the external
  // diff) runs it: the positive control.
  writeFileSync(`${WORK}/ctl.bin`, "one\n");
  git(WORK, "add", "ctl.bin");
  git(WORK, "commit", "-q", "-m", "ctl");
  writeFileSync(`${WORK}/ctl.bin`, "two\n");
  const ctlDiff = await A.call("GET", `${base}/git/diff?root=work&path=ctl.bin`);
  const deskNoTextconv2 = !existsSync(marker);
  git(WORK, "diff", "--no-ext-diff", "--", "ctl.bin");
  const deskControl = existsSync(marker);
  git(WORK, "checkout", "--", "ctl.bin");
  record("git status (porcelain v2) and diff on the desktop; no textconv ran (plain git runs it: the control)", st.status === 200 && st.json?.branch === "main" && files["readme.md"] === ".M" && files["docs/blob.bin"] === "??" &&
    df.status === 200 && /\+changed/.test(df.json?.diff ?? "") && r.status === 200 && ctlDiff.status === 200 && /-one\n\+two/.test(ctlDiff.json?.diff ?? "") && deskNoTextconv && deskNoTextconv2 && deskControl,
    `${st.status} ${JSON.stringify(files)} ${df.status} ctl=${ctlDiff.status} control=${deskControl}`);
  r = await A.call("GET", `${base}/git/status?root=gitfile`);
  const gfPlain = (() => { try { return git(GITFILE, "rev-parse", "--absolute-git-dir").trim(); } catch { return ""; } })();
  record("TM-19: a desktop root whose .git file names a repository outside the roots is not a repository (404; plain git follows it: the control)",
    r.status === 404 && /not a git repository/.test(r.json?.error?.message ?? "") && gfPlain === `${OUTER}/.git` && !JSON.stringify(r.json).includes("inner.txt"), `${r.status} ${redact(gfPlain)}`);
  r = await A.call("GET", `${base}/git/status?root=inner`);
  record("TM-19: a desktop root inside a larger repository is not a repository (404, the larger one never shown)", r.status === 404 && /not a git repository/.test(r.json?.error?.message ?? "") && !JSON.stringify(r.json).includes("inner.txt"), `${r.status} ${r.json?.error?.message}`);
  // S14 narrowing: git writes off on the desktop until its policy turns git_write on.
  const dRootsOff = await A.call("GET", `${base}/files/roots`);
  const dStOff = await write(MD, "/git/stage", { root: "work", paths: ["readme.md"] });
  const dCOff = await write(MD, "/git/commit", { root: "work", message: "off" });
  const dCountOff = git(WORK, "rev-list", "--count", "HEAD").trim();
  record("S14 narrowing, desktop: git writes off by default (roots git_write false; stage and commit 403 capability_disabled; nothing staged)",
    dRootsOff.json?.git === true && dRootsOff.json?.git_write === false && dStOff.status === 403 && dStOff.json?.error?.code === "capability_disabled" && /git_write/.test(dStOff.json?.error?.message ?? "") && dCOff.status === 403 &&
      git(WORK, "diff", "--cached", "--name-only").trim() === "", `${JSON.stringify(dRootsOff.json)} ${dStOff.status} ${dCOff.status} ${dCountOff}`);
  connector(["policy", "set", "capabilities.git_write=true"]);
  const gwOn = await until(async () => (await A.call("GET", `${base}/files/roots`)).json?.git_write === true, 8000, 250);
  record("S14 narrowing, desktop: policy set capabilities.git_write=true turns git writes on within 8 s", gwOn);
  r = await write(MD, "/git/stage", { root: "work", paths: ["readme.md"] });
  const sg = r;
  r = await write(MD, "/git/unstage", { root: "work", paths: ["readme.md"] });
  const us = r;
  const cachedAfterUnstage = git(WORK, "diff", "--cached", "--name-only").trim();
  await write(MD, "/git/stage", { root: "work", paths: ["readme.md"] });
  record("stage and unstage", sg.status === 200 && us.status === 200 && cachedAfterUnstage === "" && git(WORK, "diff", "--cached", "--name-only").trim() === "readme.md", `${sg.status} ${us.status}`);
  const countBefore = git(WORK, "rev-list", "--count", "HEAD").trim();
  r = await A.call("POST", `${base}/git/commit`, { op_id: opId(), issued_at: (await hubNow()) - 60_000, root: "work", message: "stale" });
  const stale = r;
  r = await A.call("POST", `${base}/git/commit`, { op_id: opId(), issued_at: await hubNow(), root: "work", message: "no csrf" }, { csrf: false });
  const noCsrf = r;
  record("a stale issued_at (409 expired) and a request without the CSRF token (403) commit nothing", stale.status === 409 && stale.json?.error?.code === "expired" && noCsrf.status === 403 && git(WORK, "rev-list", "--count", "HEAD").trim() === countBefore, `${stale.status} ${noCsrf.status}`);
  const cOp = opId();
  const cBody = { op_id: cOp, issued_at: await hubNow(), root: "work", message: "commit from the web" };
  r = await A.call("POST", `${base}/git/commit`, cBody);
  const cm = r;
  writeFileSync(`${WORK}/later.txt`, "later\n");
  git(WORK, "add", "later.txt");
  r = await A.call("POST", `${base}/git/commit`, cBody);
  const count = git(WORK, "rev-list", "--count", "HEAD").trim();
  record("a commit runs only for its request: the same op_id again gets the stored answer and commits nothing (one new commit, the later file still staged)",
    cm.status === 200 && r.status === 200 && r.json?.commit === cm.json?.commit && Number(count) === Number(countBefore) + 1 && git(WORK, "log", "-1", "--format=%s").trim() === "commit from the web" &&
      git(WORK, "diff", "--cached", "--name-only").trim() === "later.txt",
    `${cm.status} ${cm.json?.commit} ${r.json?.commit} ${countBefore}->${count}`);
  // A merge conflict: the `u ` record.
  git(WORK, "commit", "-q", "-m", "later");
  git(WORK, "checkout", "-q", "-b", "other");
  writeFileSync(`${WORK}/readme.md`, "other\n");
  git(WORK, "commit", "-q", "-am", "other");
  git(WORK, "checkout", "-q", "main");
  writeFileSync(`${WORK}/readme.md`, "main\n");
  git(WORK, "commit", "-q", "-am", "main");
  try { git(WORK, "merge", "-q", "other"); } catch {}
  r = await A.call("GET", `${base}/git/status?root=work`);
  const u = (r.json?.files ?? []).find((f) => f.path === "readme.md");
  record("a merge conflict is an unmerged ('u ') record", r.status === 200 && u?.unmerged === true && u?.index === "U", JSON.stringify(u));
  git(WORK, "merge", "--abort");
  r = await A.call("GET", `${base}/git/branches?root=work`);
  const br = r;
  r = await A.call("GET", `${base}/git/worktrees?root=work`);
  record("branches and worktrees are listed", br.status === 200 && br.json?.current === "main" && br.json?.branches?.some((b) => b.name === "other") && r.status === 200 && r.json?.worktrees?.[0]?.branch === "main", `${br.status} ${r.status}`);
  r = await write(MD, "/git/worktrees", { root: "work", name: "feature-x" });
  record("a new worktree outside the desktop's shared and start folders is refused (403 capability_disabled), nothing made",
    r.status === 403 && r.json?.error?.code === "capability_disabled" && !existsSync(`${userHome()}/.herdr/worktrees/work/feature-x`), `${r.status} ${r.json?.error?.code}`);

  // the desktop's audit: writes recorded, no paths or messages
  const audit = readFileSync(`${appHome()}/connector/audit.jsonl`, "utf8").trim().split("\n").map((l) => JSON.parse(l));
  const kinds2 = audit.map((l) => `${l.kind}:${l.detail ?? ""}`);
  const leaks = audit.filter((l) => /notes|readme|blob|planted|commit from the web|secret/.test(JSON.stringify(l)));
  record("the desktop's audit records file and git writes (and the refused link) without paths or messages",
    kinds2.includes("file_write:files.create") && kinds2.includes("file_write:files.trash") && kinds2.includes("file_write:files.write_finish") && kinds2.includes("git_write:git.commit") &&
      audit.some((l) => l.kind === "op_refused" && l.path_class === "refused") && leaks.length === 0,
    `${audit.length} lines, leaks=${leaks.length}`);

  // files off again: within 2 s
  connector(["policy", "set", "capabilities.files=false"]);
  t0 = Date.now();
  let offCode = "";
  const off = await until(async () => { const x = await A.call("GET", `${base}/files/list?root=work&path=`); offCode = x.json?.error?.code ?? ""; return x.status === 403 && offCode === "capability_disabled"; }, 6000, 100);
  metrics.files_off_ms = Date.now() - t0;
  r = await A.call("GET", `${base}/git/status?root=work`);
  record("files turned off on the desktop: 403 capability_disabled within 2 s; git (still on) answers", off && offCode === "capability_disabled" && metrics.files_off_ms <= 2000 && r.status === 200, `${metrics.files_off_ms} ms, ${offCode}, git ${r.status}`);
} catch (e) {
  record("suite ran to the end", false, e.stack || String(e));
} finally {
  try { connector(["stop"]); } catch {}
  try { sandbox(["destroy", RUN]); } catch (e) { console.error("destroy:", e.message); }
}
const failed = results.filter((x) => x.result !== "PASS").length;
const summary = { suite: "m08-files (S14)", label: "newly executed", started, ended: new Date().toISOString(), passed: results.length - failed, failed, metrics, results };
if (out) writeFileSync(out, JSON.stringify(summary, null, 1));
console.log(`\n${summary.passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
