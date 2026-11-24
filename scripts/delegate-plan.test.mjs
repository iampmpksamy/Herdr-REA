// HERDR REA (M04): checks what the Delegate dialog runs. `node --test scripts/delegate-plan.test.mjs`
import { test } from "node:test";
import assert from "node:assert/strict";
import { buildPlan, shownCommand, helperName, localAddress, PERMISSIONS } from "../defaults/mods/delegate/plan.js";

const claude = { key: "claude", name: "Claude Code", run: ["claude"] };
const codex = { key: "codex", name: "Codex", run: ["codex", "--no-daemon"] };
const opencode = { key: "opencode", name: "OpenCode", run: ["opencode"] };
const base = { folder: "C:\\work\\repo", task: "Review src/x.rs", name: "claude-ab12" };

test("a helper of an agent is its sub-agent, read-only enforced by Claude Code itself", () => {
  const p = buildPlan({ ...base, agent: claude, access: "read", parent: "t3" });
  assert.equal(p.error, null);
  assert.deepEqual(p.argv, ["claude", "--permission-mode", "plan"]);
  assert.deepEqual(p.hc.slice(0, 9), ["run", "--bg", "--json", "--name", "claude-ab12", "--cwd", "C:\\work\\repo", "--parent", "t3"]);
  assert.equal(p.hc[9], "--");
  assert.deepEqual(p.hc.slice(10, 13), ["claude", "--permission-mode", "plan"]);
  assert.match(p.hc.at(-1), /^Review src\/x\.rs — Read-only: .* Do not start other agents\. When done or stuck, report with: hc send t3 /);
  assert.deepEqual(p.enforced, ["--permission-mode plan"]);
  assert.equal(p.tab, null);
});

test("codex: sandbox switch for each access; never a bypass switch", () => {
  assert.deepEqual(buildPlan({ ...base, agent: codex, access: "read", parent: "t1" }).argv, ["codex", "--no-daemon", "--sandbox", "read-only"]);
  assert.deepEqual(buildPlan({ ...base, agent: codex, access: "edit", parent: "t1" }).argv, ["codex", "--no-daemon", "--sandbox", "workspace-write"]);
  for (const perms of Object.values(PERMISSIONS)) {
    for (const s of [...perms.readOnly, ...perms.edit]) assert.doesNotMatch(s, /dangerous|bypass|skip|yolo|auto/i);
  }
});

test("an agent without known switches: limits are only asked, and nothing claims enforcement", () => {
  const p = buildPlan({ ...base, agent: opencode, access: "read", parent: "t1" });
  assert.deepEqual(p.argv, ["opencode"]);
  assert.deepEqual(p.enforced, []);
  assert.ok(p.asked.some((s) => s.startsWith("Read-only")));
});

test("the task goes after the agent's own prompt switch when it has one", () => {
  const agy = { key: "antigravity", name: "Antigravity", run: ["agy"], task: ["-i"] };
  const p = buildPlan({ ...base, agent: agy, access: "read", parent: "t2" });
  assert.deepEqual(p.hc.slice(p.hc.indexOf("--") + 1, -1), ["agy", "--mode", "plan", "-i"]);
  const oc = buildPlan({ ...base, agent: { ...opencode, task: ["--prompt"] }, parent: "t2" });
  assert.deepEqual(oc.hc.slice(-2, -1), ["--prompt"]);
  assert.equal(buildPlan({ ...base, agent: claude, parent: "t2" }).hc.at(-2), "plan");
});

test("a remote parent: the helper runs on that machine with the parent's local address", () => {
  const p = buildPlan({ ...base, agent: claude, parent: "vps/t7", machine: "vps" });
  assert.deepEqual(p.hc.slice(7, 11), ["--parent", "t7", "--on", "vps"]);
  assert.match(p.task, /hc send t7 /);
  assert.equal(localAddress("vps/t7"), "t7");
  assert.equal(localAddress("t2"), "t2");
});

test("no parent: a new tab with the task as its first message, no hc run", () => {
  const p = buildPlan({ ...base, agent: claude, access: "edit", report: true });
  assert.equal(p.hc, null);
  assert.deepEqual(p.tab.argv, ["claude"]);
  assert.match(p.tab.task, /You may edit files only inside C:\\work\\repo\./);
  assert.doesNotMatch(p.tab.task, /hc send/);
  assert.match(shownCommand(p), /^New tab in /);
});

test("missing or unsafe input is refused before anything runs", () => {
  assert.equal(buildPlan({ ...base, agent: null }).error, "Pick an agent.");
  assert.equal(buildPlan({ ...base, agent: claude, task: "  " }).error, "Write the task.");
  assert.equal(buildPlan({ ...base, agent: claude, folder: "" }).error, "Pick a folder.");
  assert.equal(buildPlan({ ...base, agent: claude, task: "a\nb" }).error, "Keep the task on one line.");
});

test("helper names are valid hc names", () => {
  for (const [k, s] of [["claude", "ab12"], ["Kimi Code!", "X9"], ["", ""], ["a".repeat(60), "zz"]]) {
    assert.match(helperName(k, s), /^[a-z0-9_-]{1,32}$/);
  }
});

test("the shown command quotes what needs quoting and hides --json", () => {
  const p = buildPlan({ ...base, agent: claude, parent: "t3" });
  const line = shownCommand(p);
  assert.ok(line.startsWith("hc run --bg --name claude-ab12 --cwd C:\\work\\repo --parent t3 -- claude --permission-mode plan \"Review"));
  assert.ok(!line.includes("--json"));
  // A Windows path with spaces keeps single backslashes (seen doubled in the M04 real run).
  const spaced = shownCommand(buildPlan({ ...base, folder: "C:\\Web Scraping\\app", agent: claude, parent: "t3" }));
  assert.ok(spaced.includes('--cwd "C:\\Web Scraping\\app"'), spaced);
});
