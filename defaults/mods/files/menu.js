// HERDR REA: the Files panel's right-click menu (opened as a popup of this same
// mod with props { view: "menu", root, rel, dir, on }).
import { div, svg } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { run, props, closeOverlay, openOverlay, theme, setShared, notify, window } from "herdr";
import { canChange, fileOp, copyText, join, parent, baseName } from "./ops.js";

export function openEditor(file, on, line) {
  run("pane.split", { direction: "right", mod: "editor", props: { file, on: on ?? null, ...(line ? { line } : {}) } });
}

export function refreshFiles() {
  setShared("files.refresh", Date.now());
}

export function openDialog(action, p) {
  const tall = action === "delete" ? 230 : 210;
  openOverlay({ mod: "files", kind: "dialog", width: 460, height: tall, props: { view: "dialog", action, root: p.root, rel: p.rel, dir: p.dir, on: p.on ?? null } });
}

function items(p) {
  const abs = join(p.root, p.rel, p.on), change = canChange(p.on), here = !p.on, clip = canChange(null); // copying text uses this computer's clipboard
  const folderRel = p.dir ? p.rel : parent(p.rel);
  const done = (what) => (r) => notify({ title: what, body: r?.path ?? "", level: "info", timeout: 2500 });
  const fail = (what) => (e) => notify({ title: `${what} failed`, body: String(e?.message ?? e), level: "error" });
  return [
    !p.dir && ["file-text", "Open in editor", true, () => openEditor(abs, p.on)],
    ["terminal", "Open terminal here", true, () => run("terminal.open", { folder: join(p.root, folderRel, p.on), place: "right" })],
    null,
    ["copy", "Copy full path", clip, () => copyText(abs).catch(fail("Copy"))],
    ["copy", "Copy relative path", clip, () => copyText(p.rel || ".").catch(fail("Copy"))],
    ["copy", "Copy name", clip, () => copyText(baseName(p.rel) || p.root).catch(fail("Copy"))],
    null,
    ["file-plus", "New file…", change, () => openDialog("new-file", { ...p, rel: folderRel, dir: true })],
    ["folder-plus", "New folder…", change, () => openDialog("new-folder", { ...p, rel: folderRel, dir: true })],
    p.rel && ["square-pen", "Rename…", change, () => openDialog("rename", p)],
    p.rel && ["copy", "Duplicate", change, () => fileOp({ op: "duplicate", root: p.root, path: abs, on: p.on ?? null }).then((r) => { refreshFiles(); done("Duplicated")(r); }).catch(fail("Duplicate"))],
    p.rel && ["trash", "Delete…", change, () => openDialog("delete", p)],
    null,
    ["folder", window()?.platform === "linux" ? "Open containing folder" : "Reveal in File Explorer", change && here, () => fileOp({ op: "reveal", root: p.root, path: abs }).catch(fail("Reveal"))],
    ["refresh", "Refresh", true, () => refreshFiles()],
  ].filter((x) => x !== false && x !== "" && x !== undefined);
}

export function initMenu(view, cx) {
  view.handle = cx.focus_handle();
  view.handle.focus();
}

export function renderMenu(view) {
  const t = theme(), p = props() ?? {};
  const list = items(p);
  return v_flex().id("files-menu").track_focus(view.handle)
    .on_key_down((e, cx) => { if (e.key === "escape") { closeOverlay(p.overlay); cx.stop_propagation(); } })
    .w_full().p(5).gap(1).bg(t.popover).text_size(12.8).text_color(t.foreground)
    .children(list.map((it, i) => it === null
      ? div().h(1).my(4).mx(6).bg(t.border)
      : h_flex().id(`fm-${i}`).h(28).px(8).gap(9).items_center().rounded(6)
        .text_color(it[2] ? t.foreground : t.dim)
        .when(it[2], (el) => el.cursor_pointer().hover((s) => s.bg(t.hover)).on_click(() => { closeOverlay(p.overlay); it[3](); }))
        .child(svg(`mods/files/${it[0]}.svg`).size(14).flex_none().text_color(t.muted))
        .child(div().flex_1().truncate().child(it[1]))
        .when(!it[2], (el) => el.child(div().text_size(11).text_color(t.dim).child(p.on ? "remote" : "")))));
}
