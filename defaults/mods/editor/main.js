// HERDR REA: a text editor pane. Opened with
//   pane.split {direction: "right", mod: "editor", props: { file, on?, line? }}
// (Files panel: double-click, Edit, menu "Open in editor"; search results).
//
// - Loads with readTextFile (UTF-8, up to 1 MiB); binary files are refused.
// - Keeps the file's BOM and line endings (CRLF / LF) when saving.
// - Saves with writeTextFile(path, text, expected): the write is refused when the
//   file on disk is no longer what was loaded, so a change made elsewhere is never
//   overwritten silently; the person then picks Reload or Overwrite.
// - Ctrl+S save, Ctrl+F find, F3 / Shift+F3 next/previous, Ctrl+G go to line, Esc closes find.
// - Files on another machine (props.on) save through herdr-core's `file write` there
//   (Herdr REA M03): the same conflict check, then an atomic swap on that machine.
import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, Editor, EditorState, InputState, Input } from "gpui-base";
import { props, readTextFile, writeTextFile, theme, settings, run, panes, checking, nextCommand } from "herdr";

const LANG = { ts: "js", tsx: "js", mts: "js", cts: "js", jsx: "js", mjs: "js", cjs: "js", toml: "yaml", jsonc: "json", svelte: "html", vue: "html",
  yml: "yaml", md: "markdown", rs: "rust", py: "python", sh: "bash", bash: "bash", zsh: "bash", ps1: "powershell", psm1: "powershell", htm: "html", xml: "html", svg: "html", c: "c", h: "c", cpp: "cpp", hpp: "cpp", cs: "csharp", go: "go", java: "java", rb: "ruby", css: "css", scss: "css", sql: "sql", json: "json", html: "html" };
const MAX = 1024 * 1024;

const name = (file) => (file ?? "").split(/[\\/]/).pop();

export default class EditorPane extends View {
  init(_p, cx) {
    const p = props() ?? {};
    this.file = p.file ?? null; this.on = p.on ?? null;
    this.state = "loading"; this.error = null; this.note = null;
    this.loaded = null;   // the exact text on disk when loaded / last saved (for conflict detection)
    this.eol = "\n"; this.bom = ""; this.dirty = false; this.saving = false; this.conflict = false;
    this.findOpen = false; this.findText = ""; this.gotoOpen = false;
    this.handle = cx.focus_handle();
    this.findInput = InputState.new({ placeholder: "Find in file" });
    this.findInput.on("change", (_e, cx) => { this.findText = this.findInput.value(); this.find(1, cx, true); });
    this.findInput.on("submit", (_e, cx) => this.find(1, cx));
    this.gotoInput = InputState.new({ placeholder: "Line number" });
    this.gotoInput.on("submit", (_e, cx) => this.gotoLine(parseInt(this.gotoInput.value(), 10), cx));
    if (checking()) return;
    if (!this.file) { this.state = "error"; this.error = "No file to show. Open one from the Files panel or search."; return; }
    this.load(cx, p.line);
    cx.spawn(async (cx) => { for (;;) { const c = await nextCommand(); this.command(c, cx); } });
  }

  command(c, cx) {
    if (c === "save") this.save(cx, false);
    else if (c === "find") this.openFind(cx);
    else if (c === "goto") this.openGoto(cx);
    cx.notify();
  }

  load(cx, line) {
    this.state = "loading"; cx.notify();
    cx.spawn(async (cx) => {
      try {
        const raw = await readTextFile(this.file, { on: this.on });
        if (raw === null) { this.state = "error"; this.error = "This file no longer exists."; return; }
        if (raw.includes("\0")) { this.state = "error"; this.error = "Binary file: it can't be edited as text."; return; }
        if (raw.length >= MAX) { this.state = "error"; this.error = "This file is larger than 1 MiB; open it in another editor."; return; }
        this.loaded = raw;
        this.bom = raw.startsWith("﻿") ? "﻿" : "";
        const body = this.bom ? raw.slice(1) : raw;
        this.eol = /\r\n/.test(body) ? "\r\n" : "\n";
        const t = theme(), ext = (name(this.file).split(".").pop() || "txt").toLowerCase();
        this.code?.release();
        this.code = EditorState.new({
          language: LANG[ext] ?? ext, readonly: false, value: body.replace(/\r\n/g, "\n"),
          syntax: { keyword: t.ansi5, string: t.ansi2, comment: t.dim, function: t.ansi4, type: t.ansi3, number: t.ansi1, constant: t.ansi6 },
        });
        this.clean = this.code.value();
        this.code.on("change", (_e, cx) => { const d = this.code.value() !== this.clean; if (d !== this.dirty) { this.dirty = d; cx.notify(); } });
        this.dirty = false; this.conflict = false; this.state = "ready"; this.error = null;
        if (line) this.gotoLine(line, cx);
        else this.code.focus();
      } catch (e) {
        this.state = "error"; this.error = `Can't open this file: ${e?.message ?? e}`;
      } finally { cx.notify(); }
    });
  }

  /** Text as it should be written: the person's text with the file's BOM and line endings. */
  output() {
    const text = this.code.value();
    return this.bom + (this.eol === "\r\n" ? text.replace(/\r?\n/g, "\r\n") : text);
  }

  save(cx, overwrite) {
    if (this.state !== "ready" || this.saving) return;
    if (!this.dirty && !overwrite) { this.note = "No changes to save."; cx.notify(); return; }
    this.saving = true; this.note = null; cx.notify();
    cx.spawn(async (cx) => {
      try {
        let expected = this.loaded;
        if (overwrite) expected = await readTextFile(this.file, { on: this.on }); // the person chose to replace what's there now
        const text = this.output();
        await writeTextFile(this.file, text, expected, { on: this.on });
        this.loaded = text; this.clean = this.code.value(); this.dirty = false; this.conflict = false;
        this.note = `Saved ${new Date().toLocaleTimeString()}`;
      } catch (e) {
        const msg = String(e?.message ?? e);
        if (/changed|expected|conflict|modified|differ/i.test(msg)) { this.conflict = true; this.note = "The file changed on disk since you opened it."; }
        else this.note = `Couldn't save: ${msg}`;
      } finally { this.saving = false; cx.notify(); }
    });
  }

  openFind(cx) {
    this.findOpen = true; this.gotoOpen = false;
    const sel = this.code?.selected_range();
    if (sel && sel.end > sel.start) { const s = this.code.value().slice(sel.start, sel.end); if (!s.includes("\n")) { this.findInput.set_value(s); this.findText = s; } }
    this.findInput.focus(); cx.notify();
  }

  openGoto(cx) { this.gotoOpen = true; this.findOpen = false; this.gotoInput.set_value(""); this.gotoInput.focus(); cx.notify(); }

  find(dir, cx, fromStart) {
    if (!this.code || !this.findText) { this.findInfo = null; cx.notify(); return; }
    const text = this.code.value(), q = this.findText.toLowerCase(), low = text.toLowerCase();
    const sel = this.code.selected_range();
    let at;
    if (dir > 0) { at = low.indexOf(q, fromStart ? sel.start : sel.end); if (at < 0) at = low.indexOf(q, 0); }
    else { at = low.lastIndexOf(q, Math.max(0, sel.start - 1)); if (at < 0) at = low.lastIndexOf(q); }
    let count = 0; for (let i = low.indexOf(q); i >= 0 && count < 10000; i = low.indexOf(q, i + q.length)) count++;
    if (at < 0) { this.findInfo = "No matches"; cx.notify(); return; }
    this.code.set_selected_range({ start: at, end: at + q.length });
    const line = text.slice(0, at).split("\n").length;
    this.findInfo = `${count} match${count === 1 ? "" : "es"} · line ${line}`;
    cx.notify();
  }

  gotoLine(n, cx) {
    if (!this.code || !(n >= 1)) return;
    const text = this.code.value(); let at = 0;
    for (let i = 1; i < n; i++) { const next = text.indexOf("\n", at); if (next < 0) break; at = next + 1; }
    this.code.set_selected_range({ start: at, end: at });
    this.gotoOpen = false; this.code.focus(); cx.notify();
  }

  key(e, cx) {
    const k = e.keystroke;
    if (k === "ctrl-s" || k === "cmd-s") this.save(cx, false);
    else if (k === "ctrl-f" || k === "cmd-f") this.openFind(cx);
    else if (k === "ctrl-g" || k === "cmd-g") this.openGoto(cx);
    else if (k === "f3") this.find(1, cx);
    else if (k === "shift-f3") this.find(-1, cx);
    else if (k === "escape" && (this.findOpen || this.gotoOpen)) { this.findOpen = this.gotoOpen = false; this.code?.focus(); cx.notify(); }
    else return;
    cx.stop_propagation();
  }

  close() { this.code?.release(); }

  render() {
    const t = theme(), s = settings();
    const button = (id, label, primary, action) => div().id(id).h(24).px(9).flex().items_center().rounded(6).text_size(12).cursor_pointer()
      .bg(primary ? t.solid : t.raised).text_color(primary ? t.solid_foreground : t.foreground).hover(x => x.opacity(0.88))
      .on_click((_e, cx) => { cx.stop_propagation(); action(cx); }).child(label);
    const bar = h_flex().h(34).flex_none().px(10).gap(8).items_center().border_b(1).border_color(t.border).text_size(12.5)
      .child(div().text_color(this.dirty ? t.accent : t.dim).child(this.dirty ? "●" : "○"))
      .child(div().font_semibold().text_color(t.foreground).child(name(this.file)))
      .child(div().flex_1().min_w(0).truncate().text_size(11.5).text_color(t.dim).child(`${this.on ? this.on + ":" : ""}${this.file ?? ""}`))
      .child(div().text_size(11).text_color(t.dim).child(this.state === "ready" ? `${this.eol === "\r\n" ? "CRLF" : "LF"} · UTF-8${this.bom ? " BOM" : ""}${this.on ? " · " + this.on : ""}` : ""))
      .when(this.state === "ready", el => el.child(button("ed-save", this.saving ? "Saving…" : "Save", this.dirty, (cx) => this.save(cx, false))));
    const strip = (children) => h_flex().h(36).flex_none().px(10).gap(8).items_center().border_b(1).border_color(t.border).bg(t.chrome).children(children);
    return v_flex().id("editor").track_focus(this.handle).on_key_down((e, cx) => this.key(e, cx))
      .size_full().min_h(0).bg(t.background).text_color(t.foreground).text_size(13)
      .child(bar)
      .when(this.findOpen, el => el.child(strip([
        Input.new(this.findInput).w(260).h(26).px(8).rounded(6).border_1().border_color(t.accent).bg(t.background).text_size(12.5),
        div().text_size(11.5).text_color(t.dim).child(this.findInfo ?? "Enter / F3 next · Shift+F3 previous"),
        div().flex_1(),
        button("ed-prev", "↑", false, (cx) => this.find(-1, cx)), button("ed-next", "↓", false, (cx) => this.find(1, cx)),
        button("ed-find-close", "✕", false, (cx) => { this.findOpen = false; cx.notify(); })])))
      .when(this.gotoOpen, el => el.child(strip([
        div().text_size(12).text_color(t.muted).child("Go to line"),
        Input.new(this.gotoInput).w(120).h(26).px(8).rounded(6).border_1().border_color(t.accent).bg(t.background).text_size(12.5),
        div().flex_1(), button("ed-goto-close", "✕", false, (cx) => { this.gotoOpen = false; cx.notify(); })])))
      .when(this.conflict, el => el.child(strip([
        div().flex_1().min_w(0).truncate().text_size(12.5).text_color(t.blocked).tooltip("Saving now would replace the changes made outside Herdr REA.").child("Changed on disk since you opened it."),
        button("ed-reload", "Reload from disk", false, (cx) => this.load(cx)),
        button("ed-overwrite", "Overwrite", true, (cx) => this.save(cx, true))])))
      .when(Boolean(this.note) && !this.conflict, el => el.child(h_flex().h(24).flex_none().px(10).items_center().text_size(11.5).text_color(t.dim).child(this.note)))
      .child(this.state === "ready" && this.code
        ? Editor.new(this.code).font_family(s.font_family).text_size(s.font_size).flex_1().min_h(0)
        : div().p(14).text_color(this.state === "error" ? t.blocked : t.dim).child(this.state === "error" ? this.error : "Opening…"));
  }
}
