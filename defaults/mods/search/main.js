// HERDR REA: Find in workspace (Ctrl+Shift+H, the palette, or the Files panel's search button).
// Searches file names and text under the space's folder (or props().root), on the
// folder's own machine. Inside a Git repository it uses `git ls-files` / `git grep`,
// which respect .gitignore; elsewhere `git grep --no-index` with the usual dependency
// and build folders excluded. Every program gets an argument list, never a shell string.
import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { props, closeOverlay, theme, exec, run, spaces, panes, focused, checking } from "herdr";

const EXCLUDE = ["node_modules", "target", "dist", "build", "out", ".git", ".venv", "venv", "__pycache__", ".next", ".nuxt", "vendor", ".tools"];
const MAX_RESULTS = 400;

function located() {
  const p = props() ?? {};
  if (p.root) return { root: p.root, on: p.on ?? null };
  const space = spaces().find((s) => s.active), f = focused();
  const pane = f?.pane ? panes().find((x) => x.pane === f.pane) : null;
  return { root: pane?.cwd || f?.cwd || space?.folder || null, on: space?.machine ?? null };
}

export default class Search extends View {
  init(_p, cx) {
    const at = located();
    this.root = at.root; this.on = at.on;
    this.query = ""; this.results = []; this.state = "idle"; this.error = null; this.gen = 0; this.selected = 0;
    this.handle = cx.focus_handle();
    this.input = InputState.new({ placeholder: "Find files and text in this folder" });
    this.input.on("change", (_e, cx) => { this.query = this.input.value(); this.schedule(cx); });
    this.input.on("submit", (_e, cx) => this.openSelected());
    this.input.focus();
    cx.timer.after(300, () => this.input.focus());
  }

  schedule(cx) {
    const gen = ++this.gen;
    cx.timer.after(250, (cx) => { if (gen === this.gen) this.search(gen, cx); });
    cx.notify();
  }

  cancel(cx) { this.gen++; this.state = this.results.length ? "cancelled" : "idle"; cx.notify(); }

  search(gen, cx) {
    const q = this.query.trim();
    if (!q || !this.root || checking()) { this.results = []; this.state = "idle"; cx.notify(); return; }
    this.state = "searching"; this.error = null; cx.notify();
    const root = this.root, on = this.on;
    cx.spawn(async (cx) => {
      try {
        const inRepo = (await exec("git", ["rev-parse", "--is-inside-work-tree"], { cwd: root, on }).catch(() => null))?.stdout?.trim() === "true";
        const excludes = EXCLUDE.map((d) => `:(exclude,glob)**/${d}/**`);
        const results = [];
        // File names.
        if (inRepo) {
          const r = await exec("git", ["-c", "core.quotepath=off", "ls-files", "-z", "-co", "--exclude-standard", "--", ".", ...excludes], { cwd: root, on, timeout: 60000 });
          if (gen !== this.gen) return;
          const lq = q.toLowerCase();
          for (const path of r.stdout.split("\0")) if (path && path.toLowerCase().split("/").pop().includes(lq)) { results.push({ kind: "file", path }); if (results.length >= 100) break; }
        }
        // Text.
        const args = ["-c", "core.quotepath=off", "grep", "-n", "-I", "-i", "-F", "--null", "--no-color", "-m", "20",
          ...(inRepo ? ["--untracked", "--exclude-standard"] : ["--no-index", "--exclude-standard"]), "-e", q, "--", ".", ...excludes];
        const g = await exec("git", args, { cwd: root, on, timeout: 120000 });
        if (gen !== this.gen) return;
        if (g.code > 1) throw new Error((g.stderr || "search failed").trim().split("\n")[0]);
        for (const line of g.stdout.split("\n")) {
          if (!line) continue;
          const [path, num, ...rest] = line.split("\0");
          if (!num) continue;
          results.push({ kind: "text", path, line: Number(num), text: rest.join("\0").trim().slice(0, 300) });
          if (results.length >= MAX_RESULTS) break;
        }
        this.results = results; this.selected = 0;
        this.state = results.length >= MAX_RESULTS ? "limited" : "done";
      } catch (e) {
        if (gen !== this.gen) return;
        this.results = []; this.state = "error"; this.error = String(e?.message ?? e);
      } finally { if (gen === this.gen) cx.notify(); }
    });
  }

  open(r) {
    if (!r) return;
    const sep = !this.on && /^[a-z]:/i.test(this.root) ? "\\" : "/";
    const file = this.root.replace(/[\\/]+$/, "") + sep + r.path.split("/").join(sep);
    closeOverlay(props().overlay);
    run("pane.split", { direction: "right", mod: "editor", props: { file, on: this.on, ...(r.line ? { line: r.line } : {}) } });
  }

  openSelected() { this.open(this.results[this.selected]); }

  key(e, cx) {
    if (e.key === "escape") { closeOverlay(props().overlay); }
    else if (e.key === "down") { this.selected = Math.min(this.results.length - 1, this.selected + 1); }
    else if (e.key === "up") { this.selected = Math.max(0, this.selected - 1); }
    else return;
    cx.stop_propagation(); cx.notify();
  }

  highlight(text, t) {
    const q = this.query.trim().toLowerCase(), at = text.toLowerCase().indexOf(q);
    if (!q || at < 0) return [div().text_color(t.muted).truncate().child(text)];
    return [div().text_color(t.muted).child(text.slice(0, at)), div().bg(t.selection).text_color(t.foreground).child(text.slice(at, at + q.length)), div().text_color(t.muted).truncate().child(text.slice(at + q.length))];
  }

  render() {
    const t = theme();
    const status = { idle: this.root ? "Type to search file names and text" : "Open a terminal or space first", searching: "Searching…", done: `${this.results.length} result${this.results.length === 1 ? "" : "s"}`,
      limited: `First ${MAX_RESULTS} results`, cancelled: "Search cancelled", error: this.error ?? "Search failed" }[this.state];
    return v_flex().id("search").track_focus(this.handle).on_key_down((e, cx) => this.key(e, cx))
      .size_full().min_h(0).bg(t.popover).text_color(t.foreground).text_size(12.8)
      .child(h_flex().h(46).flex_none().px(14).gap(10).items_center().border_b(1).border_color(t.border)
        .child(svg("mods/files/search.svg").size(16).text_color(t.dim))
        .child(Input.new(this.input).flex_1().h(32).text_size(13.5))
        .when(this.state === "searching", (el) => el.child(div().id("search-cancel").px(8).h(24).flex().items_center().rounded(6).bg(t.raised).cursor_pointer()
          .on_click((_e, cx) => this.cancel(cx)).child("Cancel")))
        .child(div().text_size(11).text_color(t.dim).child("Esc")))
      .child(h_flex().h(26).flex_none().px(14).gap(8).items_center().text_size(11).text_color(this.state === "error" ? t.blocked : t.dim)
        .child(div().flex_1().truncate().child(status)).child(div().max_w(320).truncate().child(`${this.on ? this.on + ":" : ""}${this.root ?? ""}`)))
      .child(v_flex().id("search-results").flex_1().min_h(0).overflow_y_scrollbar().p(6).children(this.results.map((r, i) =>
        h_flex().id(`sr-${i}`).h(28).flex_none().px(8).gap(8).items_center().rounded(6).cursor_pointer()
          .when(i === this.selected, (el) => el.bg(t.selected)).hover((s) => s.bg(t.hover))
          .on_click(() => this.open(r))
          .child(svg(`mods/files/${r.kind === "file" ? "file" : "file-text"}.svg`).size(13).flex_none().text_color(t.dim))
          .child(div().max_w(260).flex_none().truncate().text_color(t.foreground).child(r.path + (r.line ? `:${r.line}` : "")))
          .when(r.kind === "text", (el) => el.child(h_flex().flex_1().min_w(0).overflow_hidden().text_size(12).children(this.highlight(r.text, t))))))
        .when(this.state === "done" && !this.results.length, (el) => el.child(div().p(10).text_color(t.dim).child("No matches. Dependency and build folders (node_modules, target, dist…) and ignored files are skipped."))));
  }
}
