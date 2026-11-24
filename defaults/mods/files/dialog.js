// HERDR REA: the Files panel's dialogs (new file, new folder, rename, delete),
// opened as a dialog of this same mod with props { view: "dialog", action, root, rel, dir, on }.
import { div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { props, closeOverlay, theme, window } from "herdr";
import { fileOp, join, parent, baseName, badName } from "./ops.js";
import { openEditor, refreshFiles } from "./menu.js";

const TITLES = { "new-file": "New file", "new-folder": "New folder", rename: "Rename", delete: "Delete" };

export function initDialog(view, cx) {
  const p = props() ?? {};
  view.busy = false; view.error = null;
  view.handle = cx.focus_handle();
  if (p.action === "delete") { view.handle.focus(); return; }
  const start = p.action === "rename" ? baseName(p.rel) : "";
  view.text = start;
  view.input = InputState.new({ value: start, placeholder: p.action === "new-folder" ? "folder name" : "file name" });
  if (start) {
    const dot = p.dir ? -1 : start.lastIndexOf(".");
    view.input.set_selected_range({ start: 0, end: dot > 0 ? dot : start.length });
  }
  view.input.on("change", (_e, cx) => { view.text = view.input.value(); view.error = null; cx.notify(); });
  view.input.on("submit", (_e, cx) => submit(view, cx));
  view.input.focus();
  cx.timer.after(400, () => view.input.focus());
}

function submit(view, cx) {
  const p = props() ?? {};
  if (view.busy) return; // no double operations from repeated Enter/clicks
  let request;
  if (p.action === "delete") request = { op: "delete", root: p.root, path: join(p.root, p.rel, p.on) };
  else {
    const name = (view.text ?? "").trim(), bad = badName(name, p.on);
    if (bad) { view.error = bad; cx.notify(); return; }
    if (p.action === "rename") {
      if (name === baseName(p.rel)) { closeOverlay(p.overlay); return; }
      request = { op: "rename", root: p.root, path: join(p.root, p.rel, p.on), to: join(p.root, parent(p.rel) ? `${parent(p.rel)}/${name}` : name, p.on) };
    } else {
      const rel = p.rel ? `${p.rel}/${name}` : name;
      request = { op: p.action, root: p.root, path: join(p.root, rel, p.on), name };
    }
  }
  request.on = p.on ?? null; // another machine: the remote script (ops.js)
  view.busy = true; view.error = null; cx.notify();
  cx.spawn(async (cx) => {
    try {
      const r = await fileOp(request);
      refreshFiles();
      closeOverlay(p.overlay);
      if (p.action === "new-file" && r?.path) openEditor(r.path, p.on);
    } catch (e) {
      view.error = String(e?.message ?? e);
    } finally {
      view.busy = false;
      cx.notify();
    }
  });
}

export function renderDialog(view) {
  const t = theme(), p = props() ?? {};
  const linux = window()?.platform === "linux"; // HERDR REA M06: name the actual desktop trash.
  const target = join(p.root, p.rel, p.on);
  const button = (id, text, primary, danger, action) => h_flex().id(id).h(32).px(14).items_center().rounded(8)
    .border_1().border_color(primary ? (danger ? t.blocked : t.solid) : t.input).bg(primary ? (danger ? t.blocked : t.solid) : t.raised)
    .text_color(primary ? t.solid_foreground : t.foreground).text_size(12.5).font_medium().cursor_pointer()
    .when(view.busy && primary, (el) => el.opacity(0.6))
    .hover((s) => s.opacity(0.88)).on_click((_e, cx) => action(cx)).child(text);
  const where = p.action === "rename" || p.action === "delete" ? target : join(p.root, p.rel, p.on);
  return v_flex().id("files-dialog").track_focus(view.handle)
    .on_key_down((e, cx) => {
      if (e.key === "escape") { closeOverlay(p.overlay); cx.stop_propagation(); }
      else if (e.key === "enter" && p.action === "delete") { submit(view, cx); cx.stop_propagation(); }
    })
    .size_full().min_h(0).p(18).gap(8).bg(t.popover).text_color(t.foreground)
    .child(h_flex().items_center().child(div().flex_1().text_size(15).font_semibold().child(p.action === "delete" ? `Delete ${p.dir ? "folder" : "file"}?` : TITLES[p.action] ?? "File"))
      .child(div().text_size(11).text_color(t.dim).child("Esc")))
    .child(div().text_size(11.5).text_color(t.dim).truncate().child(p.action === "delete" || p.action === "rename" ? where : `In ${where}`))
    .when(p.action === "delete", (el) => el.child(div().text_size(12.5).text_color(t.muted).child(
      p.on ? `${p.dir ? "This folder and everything in it go" : "This file goes"} to the trash on ${p.on} (~/.local/share/Trash). You can restore it from there.` : linux ? "Move to this desktop's Trash. No permanent-delete fallback is used." : p.dir ? "This folder and everything in it go to the Recycle Bin. You can restore them from there." : "This file goes to the Recycle Bin. You can restore it from there.")))
    .when(p.action !== "delete", (el) => el.child(Input.new(view.input).h(36).px(10).rounded(9).border_1().border_color(view.error ? t.blocked : t.accent).bg(t.background).text_size(12.8).text_color(t.foreground)))
    .when(Boolean(view.error), (el) => el.child(div().text_size(12).text_color(t.blocked).child(view.error)))
    .child(div().flex_1())
    .child(h_flex().gap(8).justify_end()
      .child(button("fd-cancel", "Cancel", false, false, () => closeOverlay(p.overlay)))
      .child(button("fd-ok", p.action === "delete" ? (p.on || linux ? "Move to trash" : "Move to Recycle Bin") : p.action === "rename" ? "Rename" : "Create", true, p.action === "delete", (cx) => submit(view, cx))));
}
