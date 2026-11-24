// HERDR REA (M04): what a delegation runs, built in one place so the dialog shows exactly
// what will happen and tests can check it. No DOM or herdr imports: plain data in, data out.

// Limits an agent enforces itself, by its own command-line switches. Only these are claimed
// as enforced; every other limit goes into the task text, and the dialog says so.
// Never a switch that skips approvals or a sandbox.
export const PERMISSIONS = {
  claude: { name: "Claude Code", readOnly: ["--permission-mode", "plan"], edit: [] },
  codex: { name: "Codex", readOnly: ["--sandbox", "read-only"], edit: ["--sandbox", "workspace-write"] },
  antigravity: { name: "Antigravity", readOnly: ["--mode", "plan"], edit: [] },
};

const NAME = /^[a-z0-9_-]{1,32}$/;

/** A terminal name for the helper: `<agent>-<suffix>`, valid for `hc run --name`. */
export function helperName(key, suffix) {
  const base = String(key || "agent").toLowerCase().replace(/[^a-z0-9_-]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 24) || "agent";
  const name = `${base}-${String(suffix).toLowerCase().replace(/[^a-z0-9]/g, "").slice(0, 6) || "1"}`;
  return NAME.test(name) ? name : "helper-1";
}

/** The address a terminal has on its own machine: `vps/t7` is `t7` there. */
export function localAddress(address) {
  const s = String(address ?? "");
  return s.includes("/") ? s.slice(s.lastIndexOf("/") + 1) : s;
}

/**
 * The whole delegation.
 * input: { agent: {key, name, run}, folder, task, access: "read" | "edit", noSubagents, report,
 *          parent (address or null), machine (or null), name }
 * returns { argv, task, enforced: [switches], asked: [sentences], hc: [args] | null, tab: {argv, task, folder} | null, error }
 */
export function buildPlan(input) {
  const { agent, folder, access = "read", noSubagents = true, report = true, parent = null, machine = null, name } = input ?? {};
  const task = String(input?.task ?? "").trim();
  if (!agent?.run?.length) return { error: "Pick an agent." };
  if (!task) return { error: "Write the task." };
  if (!String(folder ?? "").trim()) return { error: "Pick a folder." };
  if (/[\r\n]/.test(task)) return { error: "Keep the task on one line." };
  const perms = PERMISSIONS[agent.key];
  const switches = perms ? (access === "edit" ? perms.edit : perms.readOnly) : [];
  const asked = [];
  if (access === "read") asked.push("Read-only: do not create, change or delete any files.");
  else asked.push(`You may edit files only inside ${folder}.`);
  if (noSubagents) asked.push("Do not start other agents.");
  const parentHere = parent ? localAddress(parent) : null;
  if (parentHere && report) asked.push(`When done or stuck, report with: hc send ${parentHere} "<result or blocker>"`);
  const text = `${task} — ${asked.join(" ")}`;
  const argv = [...agent.run, ...switches];
  const out = {
    argv,
    task: text,
    enforced: switches.length ? [switches.join(" ")] : [],
    enforcedBy: perms?.name ?? agent.name ?? agent.key,
    asked,
    error: null,
  };
  if (parentHere) {
    const helper = name && NAME.test(name) ? name : helperName(agent.key, "1");
    out.hc = ["run", "--bg", "--json", "--name", helper, "--cwd", folder, "--parent", parentHere,
      // The first message goes where the agent reads it (programs.json `task`: OpenCode's
      // --prompt, Antigravity's -i), else last; tab.new does the same in the app.
      ...(machine ? ["--on", machine] : []), "--", ...argv, ...(agent.task ?? []), text];
    out.tab = null;
  } else {
    out.hc = null;
    out.tab = { argv, task: text, folder };
  }
  return out;
}

/** The plan as one command line people can read (quoted only where needed). */
export function shownCommand(plan) {
  // For reading, not pasting into a particular shell: Windows paths keep single backslashes.
  const q = (s) => (/^[\w@%+=:,./\\-]+$/.test(s) ? s : `"${String(s).replace(/"/g, '\\"')}"`);
  if (plan?.hc) return ["hc", ...plan.hc.filter((a) => a !== "--json")].map(q).join(" ");
  if (plan?.tab) return `New tab in ${plan.tab.folder}: ${plan.tab.argv.map(q).join(" ")} · first message: ${q(plan.tab.task)}`;
  return "";
}
