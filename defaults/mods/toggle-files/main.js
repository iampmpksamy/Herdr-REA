// HERDR REA: "Toggle Files panel" for the command palette and keys: shows the right-hand
// panel on Files (or hides it when Files is already showing), then closes itself.
import { View, div } from "gpui-kit";
import { run, props, closeOverlay, layout, checking } from "herdr";

function find(node, id) {
  if (node?.id === id) return node;
  for (const child of node?.children ?? []) { const found = find(child, id); if (found) return found; }
  return null;
}

export default class ToggleFiles extends View {
  init(_p, cx) {
    if (checking()) return;
    const root = layout(), panel = find(root, "panel"), body = find(root, "panel-body");
    if (panel && !panel.hidden && body?.active === "files") run("layout.hide", { id: "panel" });
    else { run("layout.select", { stack: "panel-body", child: "files" }); run("layout.show", { id: "panel" }); }
    cx.timer.after(10, () => closeOverlay(props()?.overlay));
  }
  render() { return div(); }
}