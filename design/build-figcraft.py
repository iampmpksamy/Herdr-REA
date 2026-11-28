#!/usr/bin/env python3
"""Generate a FigCraft command script recreating the Herdr REA UI/UX canvas."""
import json, sys

BG0, BG1, BG2, PANE = "#0f1012", "#141518", "#1e2024", "#121316"
LINE, LINE2 = "#24262b", "#34363c"
TXT, MUT, FAINT, DIM = "#e7e7ea", "#9a9ca3", "#858890", "#c4c6cc"
TEAL, TEALBG = "#2dd4bf", "#157a74"
OR, ORT, ORBG, ORLN = "#f5a55b", "#f8c08a", "#2a1f14", "#5a3d1c"
BLUE, BLUET, GREEN, GREENT, RED = "#7cb2ff", "#a9c9ff", "#9fd17a", "#b9dc9f", "#ff9a9a"
MONO = "Liberation Mono"

ICONS = {
    "search": "M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14M20 20l-4-4",
    "side": "M3 4h18v16H3zM9 4v16",
    "monitor": "M3 4h18v12H3zM8 20h8",
    "server": "M3 4h18v7H3zM3 13h18v7H3z",
    "clock": "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18M12 7v5l3 2",
    "gear": "M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1",
    "plus": "M12 5v14M5 12h14",
    "prompt": "M5 7l5 5-5 5M13 18h6",
    "grid": "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
    "bot": "M5 8h14v11H5zM12 4v4M9 13h1M14 13h1",
}


def F(name, *children, **p):
    p.setdefault("fill", "none")
    if "layout" in p:
        p.setdefault("sizingH", "fixed" if "width" in p else "hug")
        p.setdefault("sizingV", "fixed" if "height" in p else "hug")
    return {"kind": "frame", "name": name, "props": p, "children": list(children)}


def T(text, size=13, color=TXT, style="Regular", mono=False, **p):
    p.update(fontSize=size, fill=color, fontStyle=style,
             fontFamily=MONO if mono else "Inter")
    return {"kind": "text", "text": text, "props": p}


def Dot(color, s=8):
    return {"kind": "ellipse", "w": s, "h": s, "props": {"fill": color}}


def Icon(n, size=15, color=MUT, sw=2):
    return {"kind": "vector", "path": ICONS[n], "w": size, "h": size,
            "props": {"fill": "none", "stroke": color, "strokeWeight": sw, "strokeCap": "round", "strokeJoin": "round"}}


def row(name, *c, gap=8, **p):
    p.setdefault("crossAlign", "center")
    return F(name, *c, layout="horizontal", gap=gap, **p)


def col(name, *c, gap=0, **p):
    return F(name, *c, layout="vertical", gap=gap, **p)


def fillw(n):
    n["props"]["sizingH"] = "fill"
    return n


def spacer():
    return F("spacer", sizingH="fill", sizingV="fill", width=1, height=1)


def Btn(label, bg=BG2, fg=TXT, border=None, h=32, pad=14, size=13, style="Medium", radius=7, grow=False):
    p = dict(fill=bg, height=h, sizingV="fixed", padding=[0, pad, 0, pad], cornerRadius=radius, mainAlign="center")
    if border:
        p.update(stroke=border, strokeWeight=1, strokeAlign="inside")
    if grow:
        p["sizingH"] = "fill"
    return row("Button / " + label, T(label, size, fg, style), **p)


def Tile(letter, color, s=20, r=5):
    return row("Space icon", T(letter, 11 if s < 28 else 13, "#ffffff", "Bold"),
               fill=color, width=s, height=s, sizingH="fixed", sizingV="fixed", cornerRadius=r, mainAlign="center")


def Logo(s=22):
    return row("Logo", Icon("prompt", int(s * .64), "#e7fffb", 2.4), fill=TEALBG, width=s, height=s,
               sizingH="fixed", sizingV="fixed", cornerRadius=int(s * .27), mainAlign="center")


def Term(lines, size=12.5, gap=4, **p):
    kids = [T(t, size, c, mono=True) for t, c in lines]
    return col("Terminal", *kids, gap=gap, **p)


# ---------------------------------------------------------------- Desktop main
def space_row(letter, color, name, right=None, active=False):
    kids = [Tile(letter, color), fillw(T(name, 13, TXT, "Medium" if active else "Regular"))]
    if right:
        kids.append(right)
    return row("Space / " + name, *kids, gap=10, padding=[7, 8, 7, 8], cornerRadius=8,
               fill=BG2 if active else "none", sizingH="fill")


def agent_row(color, name, sub, state, scolor):
    return row("Agent / " + name, Dot(color), fillw(T(name + (" · " + sub if sub else ""), 13)),
               T(state, 11, scolor), gap=10, padding=[7, 8, 7, 8], sizingH="fill")


def group_label(icon, label, extra=None):
    kids = [Icon(icon, 13, FAINT), fillw(T(label, 12, FAINT))]
    if extra:
        kids.append(T(extra, 11, FAINT))
    kids.append(Dot(GREEN, 6))
    return row("Machine / " + label, *kids, padding=[8, 16, 4, 16], sizingH="fill")


def needs_you_card():
    return col("Needs you", row("Header", Dot(OR), fillw(T("Needs you · 1", 13, ORT, "Semi Bold")), T("Alt+N", 11, "#c9a27c"), sizingH="fill"),
               fillw(T("Claude Code in herdr-core wants to run cargo test", 12, TXT, textAutoResize="height")),
               row("Actions", Btn("Approve", OR, "#1d1206", h=28, style="Semi Bold", grow=True),
                   Btn("Open", "none", ORT, ORLN, h=28, grow=True), gap=6, sizingH="fill"),
               gap=8, padding=10, cornerRadius=10, fill=ORBG, stroke=ORLN, strokeWeight=1, strokeAlign="inside", sizingH="fill")


def sidebar():
    return col("Sidebar",
               row("Brand", Logo(), fillw(T("Herdr REA", 14, TXT, "Bold")), Icon("search"), Icon("side"), gap=10, padding=[14, 14, 10, 14], sizingH="fill"),
               col("Needs you wrap", needs_you_card(), padding=[6, 10, 4, 10], sizingH="fill"),
               row("Spaces header", fillw(T("Spaces", 13, FAINT)), Icon("plus", 14, MUT), padding=[14, 16, 6, 16], sizingH="fill"),
               group_label("monitor", "This computer"),
               col("Local spaces", space_row("H", "#4f7ee8", "herdr-core", Dot(OR), True),
                   space_row("W", "#8b5cf6", "website", T("feat/hero", 11, FAINT)), gap=2, padding=[2, 8, 2, 8], sizingH="fill"),
               group_label("server", "nas-test · 10.0.0.2", "18 ms"),
               col("Remote spaces", space_row("N", "#e07a3f", "nod", Dot(BLUE)),
                   space_row("C", "#13a89e", "casaos-apps", T("detached", 11, FAINT)), gap=2, padding=[2, 8, 2, 8], sizingH="fill"),
               row("Agents header", fillw(T("Agents · 3", 13, FAINT)), Icon("clock", 14, FAINT), padding=[18, 16, 6, 16], sizingH="fill"),
               col("Agents", agent_row(OR, "Claude Code", "", "waiting", ORT),
                   agent_row(BLUE, "Codex", "nod", "working 4m", BLUET),
                   agent_row(GREEN, "OpenCode", "website", "done", GREENT), gap=2, padding=[0, 8, 0, 8], sizingH="fill"),
               spacer(),
               col("Footer", row("Settings", Icon("gear", 15, DIM), T("Settings", 13, DIM), gap=10, padding=8, sizingH="fill"),
                   row("Add machine", Icon("plus", 15, DIM), T("Add machine", 13, DIM), gap=10, padding=8, sizingH="fill"),
                   gap=2, padding=8, sizingH="fill", stroke=LINE, strokeTopWeight=1),
               width=264, sizingH="fixed", sizingV="fill", fill=BG0, stroke=LINE, strokeRightWeight=1)


def tab(label, active=False, dot=None):
    kids = []
    if dot:
        kids.append(Dot(dot, 7))
    else:
        kids.append(T(">_", 12, FAINT, mono=True))
    kids.append(T(label, 13, TXT if active else "#b4b6bc"))
    p = dict(height=30, sizingV="fixed", padding=[0, 10, 0, 10], cornerRadius=7)
    if active:
        p.update(fill="#24262b", stroke=LINE2, strokeWeight=1, strokeAlign="inside")
    return row("Tab / " + label, *kids, **p)


def pane_header(*kids):
    return row("Pane header", *kids, height=34, sizingV="fixed", padding=[0, 12, 0, 12], sizingH="fill", stroke=LINE, strokeBottomWeight=1)


def pill(text, bg, fg):
    return row("Pill", T(text, 11, fg), padding=[2, 8, 2, 8], cornerRadius=99, fill=bg)


def main_screen():
    agent_pane = col("Pane / Claude Code",
                     pane_header(Dot(OR, 7), T("Claude Code", 13, DIM, "Medium"), T("~/herdr-core", 13, FAINT), spacer(), pill("Waiting for you", ORBG, ORT)),
                     Term([("> Fix the flaky reconnect test in session/mod.rs", "#d4d6db"), ("", TXT),
                           ("● Read src/session/mod.rs (412 lines)", TEAL),
                           ("● Edit src/session/mod.rs  +18 −6", TEAL),
                           ("  Wait for the PTY to report ready before the", "#d4d6db"),
                           ("  reconnect, instead of sleeping 200 ms.", "#d4d6db"), ("", TXT),
                           ("? Run this command?", ORT),
                           ("  cargo test -p herdr-core session::reconnect", "#d4d6db")],
                          padding=[14, 16, 14, 16], sizingH="fill", sizingV="fill"),
                     row("Answer", Btn("Yes, run it", OR, "#1d1206", style="Semi Bold"), Btn("Always for cargo test", BG2, TXT, LINE2),
                         Btn("No, tell Claude", "none", DIM, LINE2), padding=[12, 16, 12, 16], sizingH="fill", stroke=LINE, strokeTopWeight=1),
                     fill=PANE, cornerRadius=10, stroke=ORLN, strokeWeight=1, strokeAlign="inside", sizingH="fill", sizingV="fill", clip=True)
    bash = col("Pane / bash", pane_header(T(">_", 12, FAINT, mono=True), T("bash", 13, DIM), T("~/herdr-core", 13, FAINT)),
               Term([("pmpksamy@6DAiNAS:~/herdr-core$ cargo build --release", DIM),
                     ("   Compiling herdr-core v0.1.22", DIM),
                     ("    Finished release [optimized] in 41.2s", DIM),
                     ("pmpksamy@6DAiNAS:~/herdr-core$ █", TEAL)], size=12, padding=[12, 14, 12, 14], sizingH="fill", sizingV="fill"),
               fill=PANE, cornerRadius=10, stroke="#2a2c31", strokeWeight=1, strokeAlign="inside", sizingH="fill", sizingV="fill", clip=True)
    codex = col("Pane / Codex", pane_header(Dot(BLUE, 7), T("Codex", 13, DIM), T("nas-test · ~/nod", 13, FAINT), spacer(), T("working 4m", 11, BLUET)),
                Term([("• Updating docker-compose.yml", DIM), ("• Running npm run build", DIM),
                      ("  ▸ 128 modules transformed", DIM), ("  ▸ building client bundle…", DIM)], size=12, padding=[12, 14, 12, 14], sizingH="fill", sizingV="fill"),
                fill=PANE, cornerRadius=10, stroke="#2a2c31", strokeWeight=1, strokeAlign="inside", sizingH="fill", sizingV="fill", clip=True)
    main = col("Main",
               row("Tab bar", tab("claude", True, OR), tab("bash"), tab("logs"), spacer(), Icon("plus", 15, "#b4b6bc"),
                   T("Files", 13, "#b4b6bc"),
                   row("Changes", T("Changes", 13), T("4", 13, TEAL), gap=6, height=30, sizingV="fixed", padding=[0, 10, 0, 10], cornerRadius=7, fill=BG2, stroke=LINE2, strokeWeight=1, strokeAlign="inside"),
                   gap=6, height=44, sizingV="fixed", padding=[0, 10, 0, 10], sizingH="fill", stroke=LINE, strokeBottomWeight=1),
               row("Panes", agent_pane, col("Right column", bash, codex, gap=8, sizingH="fill", sizingV="fill"),
                   gap=8, padding=8, sizingH="fill", sizingV="fill", crossAlign="min"),
               row("Status bar", T("This computer", 12, MUT), row("s1", Dot(OR, 7), T("1 needs you", 12, MUT), gap=6),
                   row("s2", Dot(BLUE, 7), T("1 working", 12, MUT), gap=6), spacer(), T("Ctrl+Shift+P  commands", 12, MUT),
                   gap=16, height=30, sizingV="fixed", padding=[0, 14, 0, 14], sizingH="fill", stroke=LINE, strokeTopWeight=1),
               sizingH="fill", sizingV="fill")
    return row("Desktop · Workspace", sidebar(), main, gap=0, crossAlign="min", fill=BG1, clip=True)


# ---------------------------------------------------------------- Desktop palette
def diff_line(n, text, bg="none", fg=MUT, nfg="#6b6e76"):
    return row("Line " + n, T(n, 12.5, nfg, mono=True, width=40, sizingH="fixed"), T(text, 12.5, fg, mono=True),
               gap=0, padding=[3, 14, 3, 14], fill=bg, sizingH="fill")


def change_row(letter, lc, name, btn, active=False):
    return row("Change / " + name, T(letter, 12, lc, mono=True), fillw(T(name, 13)),
               row("Stage", T(btn, 13, DIM), width=24, height=24, sizingH="fixed", sizingV="fixed", cornerRadius=5, fill="#2a2c31", mainAlign="center"),
               padding=[6, 14, 6, 14], sizingH="fill", fill=BG2 if active else "none")


def palette_screen():
    rail = col("Space rail", Logo(28),
               Tile("H", "#4f7ee8", 34, 8), Tile("W", "#8b5cf6", 34, 8),
               F("Divider", width=24, height=1, sizingH="fixed", sizingV="fixed", fill="#2a2c31"),
               Tile("N", "#e07a3f", 34, 8), Tile("C", "#13a89e", 34, 8),
               gap=10, padding=[12, 0, 12, 0], crossAlign="center", width=56, sizingH="fixed", sizingV="fill", fill=BG0, stroke=LINE, strokeRightWeight=1)
    editor = col("Diff editor",
                 row("Editor header", T("src/session/mod.rs", 12, TXT, "Medium"), T("diff vs HEAD", 12, MUT), spacer(), T("LF · UTF-8 · This computer", 12, MUT),
                     gap=10, height=34, sizingV="fixed", padding=[0, 14, 0, 14], sizingH="fill", stroke=LINE, strokeBottomWeight=1),
                 col("Diff", diff_line("118", "pub async fn reconnect(&mut self) -> Result<()> {"),
                     diff_line("119", "-     sleep(Duration::from_millis(200)).await;", "#3a1d1f", "#ffb4b4", "#c98a8a"),
                     diff_line("119", "+     self.pty.ready().await?;", "#16301f", "#b8f0c4", "#86c495"),
                     diff_line("120", "+     self.state = State::Ready;", "#16301f", "#b8f0c4", "#86c495"),
                     diff_line("121", "      self.attach().await"), diff_line("122", "}"), padding=[10, 0, 10, 0], sizingH="fill"),
                 sizingH="fill", sizingV="fill", fill=PANE)
    changes = col("Changes panel",
                  row("Header", fillw(T("Changes", 13, TXT, "Semi Bold")), T("main ↑1", 12, MUT), padding=[12, 14, 8, 14], sizingH="fill"),
                  row("Label", T("STAGED · 1", 11, FAINT, letterSpacing="4%"), padding=[6, 14, 2, 14]),
                  change_row("M", "#e2c26b", "session/mod.rs", "−", True),
                  row("Label", T("CHANGES · 3", 11, FAINT, letterSpacing="4%"), padding=[10, 14, 2, 14]),
                  change_row("M", "#e2c26b", "Cargo.toml", "+"), change_row("A", GREEN, "tests/reconnect.rs", "+"),
                  change_row("D", RED, "tests/old_sleep.rs", "+"), spacer(),
                  col("Commit", T("Commit message", 12, MUT),
                      fillw(row("Input", T("fix: wait for pty ready before reconnect", 13), height=34, sizingV="fixed", padding=[0, 10, 0, 10], cornerRadius=7, fill=BG0, stroke=LINE2, strokeWeight=1, strokeAlign="inside")),
                      Btn("Commit 1 file", TEAL, "#04201c", h=34, style="Semi Bold", grow=True),
                      gap=8, padding=14, sizingH="fill", stroke=LINE, strokeTopWeight=1),
                  gap=4, width=320, sizingH="fixed", sizingV="fill", fill=BG1, stroke=LINE, strokeLeftWeight=1)
    main = col("Main",
               row("Tab bar", tab("session/mod.rs", True, TEAL), tab("claude"), spacer(), T("Files", 13, "#b4b6bc"),
                   row("Changes", T("Changes", 13), T("4", 13, TEAL), gap=6, height=30, sizingV="fixed", padding=[0, 10, 0, 10], cornerRadius=7, fill=BG2, stroke=TEAL, strokeWeight=1, strokeAlign="inside"),
                   gap=6, height=44, sizingV="fixed", padding=[0, 10, 0, 10], sizingH="fill", stroke=LINE, strokeBottomWeight=1),
               row("Body", editor, changes, gap=0, sizingH="fill", sizingV="fill", crossAlign="min"),
               sizingH="fill", sizingV="fill")

    def cmd(label, hint, active=False):
        return row("Command / " + label, fillw(T(label, 13, TXT)), T(hint, 12, "#9fe3d8" if active else MUT),
                   padding=[10, 12, 10, 12], cornerRadius=8, fill="#26393a" if active else "none", sizingH="fill")
    palette = col("Command palette",
                  row("Search", Icon("search", 16, MUT), fillw(T("split", 15)), T("Esc", 11, FAINT), height=52, sizingV="fixed", gap=10, padding=[0, 16, 0, 16], sizingH="fill", stroke="#2a2c31", strokeBottomWeight=1),
                  col("Results", cmd("Split right", "Ctrl+Shift+O", True), cmd("Split down", "Ctrl+Shift+E"),
                      cmd("Split right with Claude Code", "agent"), cmd("Split right on nas-test", "machine"), padding=6, sizingH="fill"),
                  row("Hints", T("↑↓ move", 12, FAINT), T("Enter run", 12, FAINT), T("Tab show shortcut", 12, FAINT), gap=16, padding=[10, 16, 10, 16], sizingH="fill", stroke="#2a2c31", strokeTopWeight=1),
                  absolute=True, x=400, y=120, width=640, sizingH="fixed", fill="#1b1c20", cornerRadius=12, stroke=LINE2, strokeWeight=1, strokeAlign="inside", clip=True,
                  effects=[{"type": "dropShadow", "color": "#00000080", "offset": [0, 24], "radius": 64}])
    scrim = F("Scrim", absolute=True, x=0, y=0, width=1440, height=900, fill="#050608", opacity=0.55)
    return row("Desktop · Command palette + Changes", rail, main, scrim, palette, gap=0, crossAlign="min", fill=BG1, clip=True)


# ---------------------------------------------------------------- Web
def web_screen():
    def nav(label, active=False):
        return row("Nav / " + label, T(label, 14, TXT if active else "#b4b6bc"), padding=[8, 12, 8, 12], cornerRadius=7, fill=BG2 if active else "none")

    def machine(name, dot, ping, meta, sp, ag):
        return col("Machine / " + name,
                   row("Top", Dot(dot), fillw(T(name, 14, TXT, "Semi Bold")), T(ping, 12, MUT), sizingH="fill"),
                   T(meta, 12, MUT),
                   row("Counts", T(f"{sp} spaces", 13, DIM), T(f"{ag} agents", 13, DIM), gap=16),
                   gap=10, padding=16, cornerRadius=12, fill="#17181b", stroke="#2a2c31", strokeWeight=1, strokeAlign="inside", sizingH="fill")

    cols = [("Space", 260), ("Machine", 180), ("Branch", 160), ("Agent", 260), ("Last active", 150), ("", 80)]

    def trow(cells, head=False):
        kids = []
        for (label, w), cell in zip(cols, cells):
            kids.append(row("Cell", cell, width=w, sizingH="fixed", padding=[12, 16, 12, 16]))
        return row("Row", *kids, gap=0, sizingH="fill", fill="#17181b" if head else "none", stroke=LINE, strokeTopWeight=0 if head else 1)

    def space(letter, color, name, mach, br, dot, agent, when):
        return trow([row("n", Tile(letter, color, 22, 6), T(name, 13, TXT, "Medium"), gap=10), T(mach, 13, DIM),
                     T(br, 12, DIM, mono=True), row("a", Dot(dot, 7), T(agent, 13), gap=6), T(when, 13, MUT), T("Open", 13, TEAL)])

    content = col("Content",
                  row("Hero", col("Greeting", T("Good evening, pmpksamy", 26, TXT, "Bold"),
                                  T("3 agents running on 2 machines. Terminals keep running when you close this tab.", 14, MUT), gap=6, sizingH="fill"),
                      Btn("New terminal", BG2, TXT, LINE2, h=40, pad=16, size=14), Btn("Start an agent", TEAL, "#04201c", h=40, pad=16, size=14, style="Semi Bold"),
                      gap=16, crossAlign="max", sizingH="fill"),
                  row("Needs you", Dot(OR, 10), col("Msg", T("Claude Code is waiting for you", 14, ORT, "Semi Bold"),
                                                    T("herdr-core · This computer — wants to run cargo test -p herdr-core session::reconnect", 14), gap=2, sizingH="fill"),
                      Btn("Approve", OR, "#1d1206", h=36, style="Semi Bold"), Btn("Open terminal", "none", ORT, ORLN, h=36),
                      gap=16, padding=[16, 20, 16, 20], cornerRadius=12, fill=ORBG, stroke=ORLN, strokeWeight=1, strokeAlign="inside", sizingH="fill"),
                  col("Machines section", T("Machines", 15, TXT, "Semi Bold"),
                      row("Grid", machine("This computer", GREEN, "local", "Linux · herdr-core 0.1.22", 2, 2),
                          machine("nas-test", GREEN, "18 ms", "10.0.0.2 · herdr-core 0.1.18", 2, 1),
                          machine("build-box", "#6b6e76", "offline", "Last seen 2 days ago", 1, 0), gap=12, sizingH="fill", crossAlign="min"),
                      gap=12, sizingH="fill"),
                  col("Spaces section", T("Spaces", 15, TXT, "Semi Bold"),
                      col("Table", trow([T(l, 13, MUT, "Medium") for l, _ in cols], head=True),
                          space("H", "#4f7ee8", "herdr-core", "This computer", "main", OR, "Claude Code · waiting", "now"),
                          space("N", "#e07a3f", "nod", "nas-test", "dev", BLUE, "Codex · working", "4 min ago"),
                          space("W", "#8b5cf6", "website", "This computer", "feat/hero", GREEN, "OpenCode · done", "12 min ago"),
                          space("C", "#13a89e", "casaos-apps", "nas-test", "main", "#6b6e76", "No agent", "yesterday"),
                          cornerRadius=12, stroke="#2a2c31", strokeWeight=1, strokeAlign="inside", clip=True, sizingH="fill"),
                      gap=12, sizingH="fill"),
                  gap=28, padding=[32, 0, 48, 0], width=1192, sizingH="fixed")
    header = row("Header",
                 row("Brand", Logo(26), T("Herdr REA", 15, TXT, "Bold"),
                     row("Badge", T("Web", 12, MUT), padding=[2, 8, 2, 8], cornerRadius=99, stroke="#2a2c31", strokeWeight=1, strokeAlign="inside"), gap=10),
                 row("Nav", nav("Home", True), nav("Spaces"), nav("Agents"), nav("Machines"), gap=4), spacer(),
                 row("Search", Icon("search", 15, MUT), T("Search spaces, files…  Ctrl+K", 14, FAINT), width=260, sizingH="fixed", height=36, sizingV="fixed",
                     padding=[0, 12, 0, 12], cornerRadius=8, fill=BG1, stroke="#2a2c31", strokeWeight=1, strokeAlign="inside"),
                 row("Avatar", T("P", 13, TXT, "Semi Bold"), width=32, height=32, sizingH="fixed", sizingV="fixed", cornerRadius=16, fill="#2a2c31", mainAlign="center"),
                 gap=16, height=60, sizingV="fixed", padding=[0, 124, 0, 124], sizingH="fill", fill=BG0, stroke=LINE, strokeBottomWeight=1)
    return col("Web · Browser access", header, content, crossAlign="center", fill=BG1, clip=True)


# ---------------------------------------------------------------- Tablet
def keybtn(label, w=60, active=False, h=44):
    return row("Key / " + label, T(label, 14, "#9fe3d8" if active else TXT), width=w, height=h, sizingH="fixed", sizingV="fixed", mainAlign="center",
               cornerRadius=9, fill="#1d3533" if active else "#24262b", stroke=TEAL if active else LINE2, strokeWeight=1, strokeAlign="inside")


def tablet_screen():
    def srow(letter, color, name, dot=None, active=False):
        kids = [Tile(letter, color, 26, 7), fillw(T(name, 15, TXT, "Medium" if active else "Regular"))]
        if dot:
            kids.append(Dot(dot, 9))
        return row("Space / " + name, *kids, gap=12, height=48, sizingV="fixed", padding=[0, 10, 0, 10], cornerRadius=10, fill=BG2 if active else "none", sizingH="fill")
    side = col("Sidebar",
               row("Brand", Logo(30), fillw(T("Herdr REA", 17, TXT, "Bold")),
                   row("New", Icon("plus", 20, TXT), width=44, height=44, sizingH="fixed", sizingV="fixed", cornerRadius=10, fill=BG2, mainAlign="center"),
                   gap=10, padding=[0, 6, 12, 6], sizingH="fill"),
               T("This computer", 13, FAINT, paddingLeft=8),
               srow("H", "#4f7ee8", "herdr-core", OR, True), srow("W", "#8b5cf6", "website"),
               T("nas-test · 18 ms", 13, FAINT),
               srow("N", "#e07a3f", "nod", BLUE), srow("C", "#13a89e", "casaos-apps"), spacer(),
               col("Needs you", T("Claude Code needs you", 14, ORT, "Semi Bold"), T("Run cargo test in herdr-core?", 13),
                   row("Actions", Btn("Approve", OR, "#1d1206", h=44, style="Semi Bold", grow=True, radius=9), Btn("Deny", "none", ORT, ORLN, h=44, grow=True, radius=9), gap=8, sizingH="fill"),
                   gap=10, padding=12, cornerRadius=12, fill=ORBG, stroke=ORLN, strokeWeight=1, strokeAlign="inside", sizingH="fill"),
               gap=6, padding=[20, 14, 20, 14], width=300, sizingH="fixed", sizingV="fill", fill=BG0, stroke=LINE, strokeRightWeight=1)
    main = col("Main",
               row("Tab bar", row("Tab", Dot(OR), T("claude", 15), gap=8, height=40, sizingV="fixed", padding=[0, 14, 0, 14], cornerRadius=9, fill="#24262b", stroke=LINE2, strokeWeight=1, strokeAlign="inside"),
                   T("bash", 15, "#b4b6bc", paddingLeft=14), spacer(), Btn("Files", "none", DIM, h=44, size=15, style="Regular"),
                   row("Changes", T("Changes", 15), T("4", 15, TEAL), gap=6, height=44, sizingV="fixed", padding=[0, 14, 0, 14], cornerRadius=9, fill=BG2, stroke=LINE2, strokeWeight=1, strokeAlign="inside"),
                   gap=8, height=60, sizingV="fixed", padding=[0, 16, 0, 16], sizingH="fill", stroke=LINE, strokeBottomWeight=1),
               Term([("> Fix the flaky reconnect test in session/mod.rs", "#d4d6db"), ("", TXT),
                     ("● Read src/session/mod.rs (412 lines)", TEAL), ("● Edit src/session/mod.rs  +18 −6", TEAL), ("", TXT),
                     ("? Run this command?", ORT), ("  cargo test -p herdr-core session::reconnect", "#d4d6db"),
                     ("  1. Yes   2. Always for cargo test   3. No", "#d4d6db")], size=14, gap=6,
                    padding=[18, 22, 18, 22], sizingH="fill", sizingV="fill", fill=PANE),
               row("Key bar", keybtn("Esc"), keybtn("Tab"), keybtn("Ctrl", active=True), keybtn("Alt"), keybtn("↑", 52), keybtn("↓", 52), keybtn("←", 52), keybtn("→", 52),
                   spacer(), keybtn("Paste", 72), keybtn("Split", 72),
                   gap=8, padding=[10, 16, 10, 16], sizingH="fill", fill="#1b1c20", stroke="#2a2c31", strokeTopWeight=1),
               sizingH="fill", sizingV="fill")
    return row("Tablet · Terminal + key bar", side, main, gap=0, crossAlign="min", fill=BG1, cornerRadius=28, clip=True)


# ---------------------------------------------------------------- Mobile
def tabbar(active):
    def item(icon, label):
        on = label == active
        kids = [Icon(icon, 22, TEAL if on else MUT), T(label, 12, TEAL if on else MUT)]
        return col("Tab / " + label, *kids, gap=4, crossAlign="center", padding=[8, 0, 8, 0], sizingH="fill")
    return row("Tab bar", item("grid", "Spaces"), item("bot", "Agents"), item("server", "Machines"), item("gear", "Settings"),
               gap=0, padding=[6, 8, 26, 8], sizingH="fill", fill=BG1, stroke=LINE, strokeTopWeight=1)


def mrow(letter, color, name, sub, dot=None, last=False):
    kids = [Tile(letter, color, 32, 9), col("Text", T(name, 15, TXT, "Medium"), T(sub, 13, MUT), gap=2, sizingH="fill")]
    if dot:
        kids.append(Dot(dot, 9))
    return row("Space / " + name, *kids, gap=12, height=60, sizingV="fixed", padding=[0, 14, 0, 14], sizingH="fill",
               stroke=LINE, strokeBottomWeight=0 if last else 1)


def mgroup(*rows):
    return col("Group", *rows, cornerRadius=14, fill="#17181b", clip=True, sizingH="fill")


def mobile_spaces():
    return col("Mobile · Spaces",
               row("Header", fillw(T("Spaces", 28, TXT, "Bold")),
                   row("Search", Icon("search", 18, TXT), width=44, height=44, sizingH="fixed", sizingV="fixed", cornerRadius=12, fill=BG2, mainAlign="center"),
                   row("New", Icon("plus", 20, "#04201c", 2.4), width=44, height=44, sizingH="fixed", sizingV="fixed", cornerRadius=12, fill=TEAL, mainAlign="center"),
                   gap=12, padding=[56, 20, 12, 20], sizingH="fill"),
               col("List",
                   row("Needs you", Dot(OR, 10), col("Text", T("Claude Code needs you", 15, ORT, "Semi Bold"), T("herdr-core · run cargo test?", 13, "#d8c4b0"), gap=2, sizingH="fill"),
                       T("›", 18, ORT), gap=12, padding=14, cornerRadius=14, fill=ORBG, stroke=ORLN, strokeWeight=1, strokeAlign="inside", sizingH="fill"),
                   row("Label", fillw(T("THIS COMPUTER", 13, FAINT)), Dot(GREEN, 7), padding=[10, 4, 2, 4], sizingH="fill"),
                   mgroup(mrow("H", "#4f7ee8", "herdr-core", "3 tabs · main", OR), mrow("W", "#8b5cf6", "website", "1 tab · feat/hero", GREEN, True)),
                   row("Label", fillw(T("NAS-TEST · 18 MS", 13, FAINT)), Dot(GREEN, 7), padding=[10, 4, 2, 4], sizingH="fill"),
                   mgroup(mrow("N", "#e07a3f", "nod", "Codex working · 4 min", BLUE), mrow("C", "#13a89e", "casaos-apps", "detached · yesterday", None, True)),
                   gap=10, padding=[0, 16, 0, 16], sizingH="fill", sizingV="fill"),
               tabbar("Spaces"), fill=BG0, clip=True)


def mobile_terminal():
    mk = lambda l, active=False: row("Key / " + l, T(l, 13, "#04201c" if active else TXT, "Semi Bold" if active else "Regular"), height=44, sizingV="fixed", sizingH="fill",
                                     mainAlign="center", cornerRadius=9, fill=TEAL if active else "#24262b", stroke="none" if active else LINE2, strokeWeight=1, strokeAlign="inside")
    return col("Mobile · Terminal",
               row("Header", T("‹", 26, TXT, width=44, sizingH="fixed", textAlign="center"),
                   col("Title", T("herdr-core", 15, TXT, "Semi Bold"), T("This computer · main", 12, MUT), gap=2, sizingH="fill"),
                   row("More", T("⋯", 15), width=44, height=44, sizingH="fixed", sizingV="fixed", cornerRadius=12, fill=BG2, mainAlign="center"),
                   gap=8, padding=[52, 12, 8, 12], sizingH="fill", fill=BG0, stroke=LINE, strokeBottomWeight=1),
               row("Tabs", row("Tab", Dot(OR, 7), T("claude", 15), gap=6, height=36, sizingV="fixed", padding=[0, 12, 0, 12], cornerRadius=9, fill="#24262b", stroke=LINE2, strokeWeight=1, strokeAlign="inside"),
                   T("bash", 15, "#b4b6bc", paddingLeft=12), T("logs", 15, "#b4b6bc"), gap=18, padding=[8, 12, 8, 12], sizingH="fill", fill=BG0),
               Term([("> Fix the flaky reconnect", "#d4d6db"), ("  test in session/mod.rs", "#d4d6db"), ("", TXT),
                     ("● Read src/session/mod.rs", TEAL), ("● Edit src/session/mod.rs", TEAL), ("  +18 −6", GREEN), ("", TXT),
                     ("? Run this command?", ORT), ("  cargo test -p herdr-core", "#d4d6db"), ("    session::reconnect", "#d4d6db")],
                    padding=14, sizingH="fill", sizingV="fill"),
               col("Ask wrap", col("Asking", T("Claude Code is asking", 13, ORT, "Semi Bold"),
                                   row("Actions", Btn("Yes", OR, "#1d1206", h=44, style="Semi Bold", grow=True, radius=10), Btn("Always", "#1d1610", ORT, ORLN, h=44, grow=True, radius=10),
                                       Btn("No", "none", ORT, ORLN, h=44, grow=True, radius=10), gap=8, sizingH="fill"),
                                   gap=10, padding=12, cornerRadius=14, fill=ORBG, stroke=ORLN, strokeWeight=1, strokeAlign="inside", sizingH="fill"),
                   padding=[0, 12, 10, 12], sizingH="fill"),
               row("Key bar", mk("Esc"), mk("Tab"), mk("Ctrl"), mk("↑"), mk("↓"), mk("Aa", True),
                   gap=6, padding=[8, 10, 30, 10], sizingH="fill", fill="#1b1c20", stroke="#2a2c31", strokeTopWeight=1),
               fill=PANE, clip=True)


def mobile_agents():
    def arow(dot, name, sub, right, rc, last=False):
        return row("Agent / " + name, Dot(dot, 10), col("Text", T(name, 15, TXT, "Medium"), T(sub, 13, MUT), gap=2, sizingH="fill"), T(right, 12, rc),
                   gap=12, height=64, sizingV="fixed", padding=[0, 14, 0, 14], sizingH="fill", stroke=LINE, strokeBottomWeight=0 if last else 1)
    return col("Mobile · Agents inbox",
               col("Header", T("Agents", 28, TXT, "Bold"), T("3 running on 2 machines", 13, MUT), gap=4, padding=[56, 20, 12, 20], sizingH="fill"),
               col("List",
                   T("NEEDS YOU", 13, ORT, "Semi Bold"),
                   col("Card", row("Top", Dot(OR, 10), fillw(T("Claude Code", 15, TXT, "Semi Bold")), T("1 min ago", 12, "#d8c4b0"), gap=10, sizingH="fill"),
                       T("herdr-core · This computer", 13, "#d8c4b0"),
                       fillw(row("Cmd", T("cargo test -p herdr-core session::reconnect", 12, ORT, mono=True), padding=10, cornerRadius=10, fill="#1d1610")),
                       row("Actions", Btn("Approve", OR, "#1d1206", h=44, style="Semi Bold", grow=True, radius=10), Btn("Deny", "none", ORT, ORLN, h=44, grow=True, radius=10),
                           row("Open", T("›", 18, ORT), width=44, height=44, sizingH="fixed", sizingV="fixed", mainAlign="center", cornerRadius=10, stroke=ORLN, strokeWeight=1, strokeAlign="inside"),
                           gap=8, sizingH="fill"),
                       gap=10, padding=14, cornerRadius=16, fill=ORBG, stroke=ORLN, strokeWeight=1, strokeAlign="inside", sizingH="fill"),
                   T("RUNNING", 13, FAINT),
                   mgroup(arow(BLUE, "Codex", "nod · building client bundle", "4m", BLUET), arow(GREEN, "OpenCode", "website · finished, 3 files changed", "done", GREENT, True)),
                   T("START AN AGENT", 13, FAINT),
                   row("Start", Btn("Claude Code", "#17181b", TXT, "#2a2c31", h=48, size=13, style="Regular", grow=True, radius=12),
                       Btn("Codex", "#17181b", TXT, "#2a2c31", h=48, size=13, style="Regular", grow=True, radius=12),
                       Btn("OpenCode", "#17181b", TXT, "#2a2c31", h=48, size=13, style="Regular", grow=True, radius=12), gap=8, sizingH="fill"),
                   gap=10, padding=[0, 16, 0, 16], sizingH="fill", sizingV="fill"),
               tabbar("Agents"), fill=BG0, clip=True)


# ---------------------------------------------------------------- emit
steps = []
counter = [0]


def emit(node, parent=None, x=None, y=None, w=None, h=None):
    counter[0] += 1
    ref = f"n{counter[0]}"
    kind = node["kind"]
    props = dict(node.get("props", {}))
    params = {}
    if parent:
        params["parent"] = {"$ref": parent}
    params["select"] = False
    if kind == "frame":
        params["name"] = node["name"]
        for k in ("x", "y", "width", "height"):
            if k in props and parent:
                params[k] = props.pop(k)
        if x is not None:
            params.update(x=x, y=y, width=w, height=h)
        params["props"] = props
        steps.append({"command": "frame.create", "as": ref, "params": params})
        for c in node["children"]:
            emit(c, ref)
    elif kind == "text":
        props.pop("paddingLeft", None)
        params.update(type="text", text=node["text"], props=props)
        if node["text"] == "":
            params["text"] = " "
        steps.append({"command": "node.create", "as": ref, "params": params})
    elif kind == "ellipse":
        params.update(type="ellipse", width=node["w"], height=node["h"], name="Dot", props=props)
        steps.append({"command": "node.create", "as": ref, "params": params})
    elif kind == "vector":
        params.update(type="vector", path=node["path"], width=node["w"], height=node["h"], name="Icon", props=props)
        steps.append({"command": "node.create", "as": ref, "params": params})


def title(text, x, y):
    steps.append({"command": "node.create", "params": {"type": "text", "text": text, "x": x, "y": y, "select": False,
                                                        "props": {"fontSize": 72, "fontStyle": "Bold", "fontFamily": "Inter", "fill": "#1f2125"}}})


screens = [
    (main_screen, 0, 0, 1440, 900), (palette_screen, 1520, 0, 1440, 900),
    (web_screen, 0, 1300, 1440, 960), (tablet_screen, 1520, 1300, 1180, 820),
    (mobile_spaces, 0, 2660, 390, 844), (mobile_terminal, 470, 2660, 390, 844), (mobile_agents, 940, 2660, 390, 844),
]
only = sys.argv[1:] and set(sys.argv[1:])
title("Desktop — Windows & Linux", 0, -200)
title("Web & Tablet", 0, 1100)
title("Mobile — iOS & Android", 0, 2460)
for fn, x, y, w, h in screens:
    if only and fn.__name__ not in only:
        continue
    root = fn()
    root["props"]["sizingH"] = "fixed"
    root["props"]["sizingV"] = "fixed"
    emit(root, None, x, y, w, h)
json.dump(steps, sys.stdout)
