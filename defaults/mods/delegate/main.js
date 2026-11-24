// HERDR REA (M04): Delegate a task. Picks an installed agent, a folder, the task and its limits,
// shows exactly what will run, and runs it only when the person presses Delegate.
// With a parent agent the helper is its sub-agent (`hc run --parent`); without one it opens
// in a new tab of the current space. Nothing is written to herdr-core's shared templates.
import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { run, props, closeOverlay, theme, knownAgents, agents, panes, spaces, focused, terminals, hc, notify, checking } from "herdr";
import { buildPlan, shownCommand, helperName, PERMISSIONS } from "./plan.js";

export default class Delegate extends View {
  init(_props, cx) {
    this.handle = cx.focus_handle();
    this.context = this.findContext();
    this.list = null;
    this.error = null;
    this.result = null;
    this.busy = false;
    this.access = "read";
    this.noSubagents = true;
    this.report = true;
    this.pick = null;
    this.suffix = Math.random().toString(36).slice(2, 6);
    this.folderInput = InputState.new({ value: this.context.folder ?? "", placeholder: "Folder the helper works in" });
    this.taskInput = InputState.new({ placeholder: "What should the helper do? One line." });
    for (const i of [this.folderInput, this.taskInput]) i.on("change", (_e, cx) => cx.notify());
    this.taskInput.focus();
    cx.timer.after(400, () => this.taskInput.focus());
    if (checking()) { this.list = []; return; }
    cx.spawn(async (cx) => {
      try {
        const all = await knownAgents({ on: this.context.machine });
        this.list = all.filter((a) => a.installed);
        this.pick = this.list[0]?.key ?? null;
      } catch (e) {
        this.list = [];
        this.error = `Couldn't check which agents are installed: ${e?.message ?? e}`;
      }
      cx.notify();
    });
  }

  // The parent agent (props.parent, else the focused one) and where the helper works.
  findContext() {
    const p = props() ?? {};
    const f = focused();
    const listed = agents();
    const parentAddr = p.parent ?? (listed.some((a) => a.address === f?.terminal) ? f.terminal : null);
    const parent = parentAddr ? listed.find((a) => a.address === parentAddr) ?? null : null;
    const spaceId = parent?.space ?? f?.space ?? null;
    const space = spaces().find((s) => s.id === spaceId) ?? null;
    const pane = parent ? panes().find((x) => x.terminal === parent.address) : null;
    const term = parentAddr ? terminals().find((x) => x.address === parentAddr) : null;
    const folder = pane?.cwd ?? term?.cwd ?? f?.cwd ?? space?.folder ?? null;
    return { parent: parentAddr, parentName: parent ? (parent.pane_name || parent.program?.name || parentAddr) : null, space: spaceId, machine: space?.machine ?? null, folder };
  }

  plan() {
    const agent = this.list?.find((a) => a.key === this.pick) ?? null;
    return buildPlan({
      agent, folder: this.folderInput.value(), task: this.taskInput.value(), access: this.access,
      noSubagents: this.noSubagents, report: this.report, parent: this.context.parent, machine: this.context.machine,
      name: helperName(agent?.key, this.suffix),
    });
  }

  async go(cx) {
    const plan = this.plan();
    if (plan.error || this.busy) return;
    this.busy = true;
    this.error = null;
    cx.notify();
    try {
      if (plan.hc) {
        const r = await hc(plan.hc);
        const out = (() => { try { return JSON.parse(r.stdout); } catch { return null; } })();
        if (r.code !== 0 || !out || out.error) throw new Error(out?.error?.message ?? (r.stderr || r.stdout || `hc exited with ${r.code}`).trim());
        const sent = out.first_message?.sent;
        notify({ title: `Delegated to ${out.name ?? out.address}`, body: sent === false ? `Started, but the task wasn't delivered (${out.first_message?.reason ?? "unknown reason"}). Peek at it to send it by hand.` : "It shows under its parent in Agents.", level: sent === false ? "warning" : "info" });
      } else {
        run("tab.new", { space: this.context.space ?? undefined, folder: plan.tab.folder, argv: plan.tab.argv, task: plan.tab.task });
        notify({ title: "Delegated in a new tab", body: plan.tab.argv[0], level: "info" });
      }
      closeOverlay(props().overlay);
    } catch (e) {
      this.error = `Couldn't start it: ${e?.message ?? e}`;
    }
    this.busy = false;
    cx.notify();
  }

  render(cx) {
    const t = theme();
    const p = props() ?? {};
    const plan = this.list ? this.plan() : null;
    const label = (text) => div().pt(14).pb(6).text_size(11.5).text_color(t.dim).child(text);
    const chip = (id, text, on, action) => h_flex().id(id).h(28).px(10).items_center().rounded(7).cursor_pointer()
      .border_1().border_color(on ? t.accent : t.input).bg(on ? t.selected : t.background)
      .text_size(12.5).text_color(on ? t.foreground : t.muted).hover((s) => s.bg(t.hover)).on_click(action).child(text);
    const check = (id, text, on, action) => h_flex().id(id).gap(8).py(3).items_center().cursor_pointer().on_click(action)
      .child(div().size(14).rounded(3).border_1().border_color(on ? t.accent : t.input).bg(on ? t.accent : t.background)
        .text_size(10).text_color(t.accent_foreground).flex().items_center().justify_center().child(on ? "✓" : ""))
      .child(div().text_size(12.5).child(text));
    const button = (id, text, primary, enabled, action) => h_flex().id(id).h(32).px(14).items_center().rounded(8)
      .border_1().border_color(primary ? t.solid : t.input).bg(primary ? t.solid : t.raised)
      .text_color(primary ? t.solid_foreground : t.foreground).text_size(12.5).font_medium()
      .when(enabled, (el) => el.cursor_pointer().hover((s) => s.opacity(0.88)).on_click(action))
      .when(!enabled, (el) => el.opacity(0.45)).child(text);
    const input = (state) => Input.new(state).h(34).px(10).rounded(8).border_1().border_color(t.input).bg(t.background).text_size(12.8).text_color(t.foreground);
    const perms = PERMISSIONS[this.pick];
    const where = this.context.parent
      ? `As a helper of ${this.context.parentName} (${this.context.parent}): it shows under it in Agents and reports back to it.`
      : "In a new tab of this space. Focus an agent first to make the helper its sub-agent.";

    return v_flex().id("delegate").track_focus(this.handle)
      .on_key_down((e, cx) => { if (e.key === "escape") { closeOverlay(p.overlay); cx.stop_propagation(); } })
      .w_full().min_h(0).p(18).bg(t.popover).text_color(t.foreground)
      .child(h_flex().items_center().child(div().flex_1().text_size(15).font_semibold().child("Delegate a task"))
        .child(div().text_size(11).text_color(t.dim).child("Esc")))
      .child(div().pt(4).text_size(12).text_color(t.dim).child(where + (this.context.machine ? ` Runs on ${this.context.machine}.` : "")))
      .child(label("Agent"))
      .when(this.list === null, (el) => el.child(div().text_size(12.5).text_color(t.dim).child("Looking for installed agents…")))
      .when(Array.isArray(this.list) && this.list.length === 0 && !this.error, (el) => el.child(div().text_size(12.5).text_color(t.dim).child("No agent is installed here. See Settings → Agents.")))
      .child(h_flex().flex_wrap().gap(6).children((this.list ?? []).map((a) => chip(`dg-agent-${a.key}`, a.name, a.key === this.pick, (_e, cx) => { this.pick = a.key; cx.notify(); }))))
      .child(label("Folder"))
      .child(input(this.folderInput))
      .child(label("Task"))
      .child(input(this.taskInput))
      .child(label("Limits"))
      .child(h_flex().gap(6)
        .child(chip("dg-read", "Read only", this.access === "read", (_e, cx) => { this.access = "read"; cx.notify(); }))
        .child(chip("dg-edit", "May edit this folder", this.access === "edit", (_e, cx) => { this.access = "edit"; cx.notify(); })))
      .child(v_flex().pt(8)
        .child(check("dg-nosub", "No sub-agents", this.noSubagents, (_e, cx) => { this.noSubagents = !this.noSubagents; cx.notify(); }))
        .when(Boolean(this.context.parent), (el) => el.child(check("dg-report", "Report back to the parent with hc send", this.report, (_e, cx) => { this.report = !this.report; cx.notify(); }))))
      .when(Boolean(this.pick), (el) => el.child(div().pt(10).text_size(12).line_height("17px")
        .text_color(perms ? t.foreground : t.blocked)
        .child(perms
          ? `${perms.name} enforces ${this.access === "read" ? "read-only" : "editing"} itself${(this.access === "read" ? perms.readOnly : perms.edit).length ? ` (${(this.access === "read" ? perms.readOnly : perms.edit).join(" ")})` : " with its usual approval prompts"}. The other limits are asked in the task.${this.access === "read" && perms.readOnly.includes("plan") ? " In plan mode it asks before running anything, even its report; approving its plan ends read-only." : ""}`
          : "This agent has no switch Herdr REA knows for these limits: they are only asked in the task, and the agent could ignore them.")))
      .when(Boolean(plan && !plan.error), (el) => el.child(label("Will run"))
        .child(div().p(8).rounded(6).bg(t.background).border_1().border_color(t.border).text_size(11.5).line_height("16px").font_family("JetBrains Mono").child(shownCommand(plan))))
      .when(Boolean(plan?.error) && this.list?.length > 0, (el) => el.child(div().pt(10).text_size(12).text_color(t.dim).child(plan.error)))
      .when(Boolean(this.error), (el) => el.child(div().pt(10).text_size(12.5).text_color(t.blocked).child(this.error)))
      .child(h_flex().pt(18).gap(8).justify_end()
        .child(button("dg-cancel", "Cancel", false, true, () => closeOverlay(p.overlay)))
        .child(button("dg-go", this.busy ? "Starting…" : "Delegate", true, Boolean(plan && !plan.error && !this.busy), (_e, cx) => cx.spawn(async (cx) => this.go(cx)))));
  }
}
