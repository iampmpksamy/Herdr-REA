# Herdr changelog

## [0.12.0] - 2026-12-10

### New
- **Android 10 and 32-bit phones.** OpTermix for Android installs on Android 10 or later (it needed Android 13) and on 32-bit ARM phones as well as 64-bit ones. Tested on a Samsung Galaxy J8 (Android 10, a 32-bit system) beside the Galaxy Tab A8.

### Changed
- Android 10 to 12: the app's window is marked secure, which is the only way there to keep a terminal out of the list of recent apps; screenshots of the app are blocked on those versions. Android 13 and later are as before (no picture in the recent-apps list, screenshots allowed).
- Android 10 to 12 have no notification permission to ask for: the app does not ask, and the system's own switch for the app's notifications decides.
- A phone held sideways keeps one pane; the list beside the terminal is for screens at least 840 dp wide and 480 dp high (tablets).

### Fixed
- Web: **a page taller than the window did not scroll** (since 0.8.0). On Pair a device, "Approve device" lay below the window and could only be reached by zooming the browser out; Home, Settings and Get the apps were cut off the same way in a small window. Pages now scroll inside the window, at every size.
- Web, Pair a device: a request that arrives is brought into view by itself, so you see at once that the device has entered (or scanned) the code.
- Android: **Take control** pressed in the first moment after a terminal opened, before its stream was connected, did nothing and said nothing. The button is now off until the stream is open.

## [0.11.0] - 2026-12-09

### New
- **Pair a phone or tablet by scanning a QR code.** Pair a device in the web app shows the code as a QR code too; the Android app scans it, fills in your Hub's address and the code, and pairs only with the Hub whose key the QR code names. You still compare the fingerprint and approve in the web app. Nothing but the address, the one-time code and the Hub key's fingerprint is in the QR code.
- **Get the apps.** One list of OpTermix for Windows, Linux and Android (files of the release on GitHub) and the web app: in the web app (account menu, Home, Pair a device), in the Android app (Settings) and in the desktop app (Settings › Ecosystem).
- **Android: Synchronization** under Settings: whether the lists are current, Sync now, and plainly what syncs with your Hub and what never does.
- **Desktop: the welcome asks how this computer works**: use this computer only, or connect to your Hub (pairing opens in Settings › Ecosystem when the welcome ends), with what syncs and what never does.

### Changed
- Android: a debug build is its own package (`com.optermix.app.debug`), so it never replaces the released app on a device.

### Fixed
- The script tests of Settings › Ecosystem (31) had not run since 0.9.1: the test harness lacked what the settings page imports since then. They run again, with one more for Get the apps.

## [0.10.0] - 2026-12-09

### New
- **OpTermix for Android.** A native app for phones and tablets (Android 13 or later). Pair it with your Hub using a code and a fingerprint, see your spaces, agents and machines live on four tabs, watch a terminal, take control and type (a line at a time, or key by key with a keys row and a hardware keyboard), and see which agents need you with their own words. On a tablet held sideways the lists stay beside the terminal. It looks as the UI/UX v1 design does (design/uiux-v1): graphite and teal, an icon for each place, a coloured tile for each space. Install it from the APK on the release page: docs/ANDROID-APP.md.
- **Notifications on the phone** when an agent wants permission, has a question or finishes. They are off until you turn them on in the app, show only "An agent needs you" on a locked screen, and need no outside service: the app keeps one connection to your Hub.
- **The Hub pairs phones and tablets.** Every request of a phone is signed by a key that stays inside the device; there is no password or token on it. It is off until you turn it on: start the Hub with `REA_HUB_MOBILE=1`, then Settings › Server connection › Allow phones and tablets. My devices lists phones and tablets and revokes them at once.

### Changed
- The Hub's database moves to a new format on the first start of 0.10.0. It writes a verified copy (`gateway-v2-….db`) beside it first; going back to 0.9.x means restoring that copy. Steps: docs/MIGRATION-GUIDE.md.
- The desktop apps are unchanged in this release apart from the version.

## [0.9.1] - 2026-12-08

### New
- **Brings in herdr-app 0.1.18, 0.1.19 and 0.1.20.** A new look for the main layout: tab, header and program are one surface whose color follows the program you run, pane headers show the folder and branch, and full-screen apps go edge to edge. Spaces show color dots or letters (Settings › Look › Space marks), and Settings › Look also sets pane gaps, the sidebar button and whether an agent's helpers start folded.
- **Run your terminals in WSL** on Windows: pick a distro under Settings › Machines and restart. Your terminals, agents and files live on Linux, and OpTermix stays a Windows app.
<!-- only windows -->
- Shift+click extends a terminal selection, and Hebrew and Arabic read in the right order when terminal_rtl is true in settings.json.
- Agent tabs follow the program that's running, and go back to the shell's name when it exits.

### Fixed
- Tab bars and key bars at the edge of full-screen programs no longer look twice as tall (OpenCode, htop, Vim, man).
- On Windows with WSL, opening a worktree is faster, shows the real error and never runs commands in the wrong folder.
- Files and Changes use far less CPU on big repositories, and removing a worktree stops the space's programs first.
- Full-screen programs fill the pane's edges, terminal search results stay on one line, and dim text is easier to read in light themes.

## [0.9.0] - 2026-12-08

### New
- **The app is now called OpTermix.** The name, icon, menus, windows, the web app and the Hub's tile all say OpTermix. It is a rename, not a new product: upgrading keeps your settings, layouts, mods, paired Hub, device keys, autostart choice and running terminals, and nothing has to be paired or set up again.
- Your settings move once, on the first start, to `~/.config/optermix` (Windows: `%USERPROFILE%\.config\optermix`). The connector is now `optermix-connector`, and its autostart entry is rewritten to the new name.
- **Upgrading on Windows no longer stops your terminals.** The installer moves a running core of the previous version aside to `%LOCALAPPDATA%\OpTermix\legacy-core` instead of asking you to close it; it keeps running from there, and a later install removes that folder once the core has ended.
- The Hub image is now `optermix-hub` and shows the name "OpTermix Hub". Its data, sign-in and paired devices stay as they were.

Upgrade and rollback steps: docs/MIGRATION-GUIDE.md.

## [0.8.0] - 2026-11-28

### New
- **Connect this computer to your own Herdr REA Hub.** Settings → Ecosystem pairs this computer with a self-hosted Hub: enter its address and the pairing code it shows, compare the Hub's fingerprint, and the Hub's owner approves the request. The new herdr-rea-connector, installed beside Herdr REA, then dials out to the Hub (nothing listens on this computer), so the Hub's web app can show this computer's spaces and terminals.
- **You choose what the Hub may do here.** Remote access stays off until you turn it on. Typing into terminals, starting and ending them, files, Git and answering agents each have their own switch, all off at first, and files are limited to the folders you pick. Disconnect or forget the Hub at any time; without a Hub, Herdr REA works as before.
- **See who controls a terminal.** When the web app takes control of one of your terminals, its pane says "Watching · controlled by …" and your keys, pastes and drops don't reach it; press Take control (or run terminal.take_control) to get it back. `herdr-rea ls` shows each terminal's control state.
- Settings → Ecosystem also shows the connection status, the preferences you sync and their conflicts (Use server or Use this computer), your devices and machines on the Hub, the connector's audit history and connection diagnostics.

## [0.6.0] - 2026-11-24

### New
- **Herdr REA runs natively on Linux.** Ubuntu 24.04 x86-64 gets a .deb (installs to /opt/herdr-rea with a herdr-rea launcher and menu entry) and a portable .tar.gz, each with its own herdr-core 0.1.22. It works on X11 and Wayland, keeps its own settings in ~/.config/herdr-rea and its own core session, and runs beside an official Herdr without touching it.
- On Linux the Files panel uses the desktop's Trash (restore it from there) and copies paths with the system clipboard; names Windows forbids, like CON or a:b, work there.

### Fixed
- The Files panel on another machine no longer follows a linked folder out of the space's folder.

## [0.5.0] - 2026-11-24

### New
- **Herdr REA tells you when a restart ended your programs.** After a reboot, signing out or herdr-core stopping, a terminal comes back with a fresh shell in its folder. Herdr REA now says which agent or program ended there and why ("Claude Code in my-app: herdr-core was stopped. A shell is open in the same folder; nothing was run again."), instead of leaving a quiet prompt that looks like it carried on. Each one is reported once.
- Brings in the latest herdr-app changes for mods: editors can blur, set tab size and hard tabs, and switch soft wrap; markdown editors colour headings, lists, code, quotes and links; mods can use window-wide mouse moves and the mouse back/forward buttons; divider hover colours.

### Fixed
- Settings → Agents no longer says OpenCode failed its version check when it answered with its version.
- `herdr-rea status`, `ls` and `do` no longer crash when the program reading their output stops early.

## [0.4.0] - 2026-11-24

### New
- **Delegate a task to a helper agent.** Hover an agent and press the branch icon (or use the palette): pick an installed agent, the folder, the task and its limits, see the exact command, and start it only when you press Delegate. The helper shows under its parent in Agents. Read-only is enforced by the agent itself where it can be (Claude Code plan mode, Codex read-only sandbox, Antigravity plan mode); for other agents the dialog tells you the limit is only asked.
- **Agents that don't report a status now show "No status"** in the Agents list, in their own group, instead of disappearing. Herdr REA still never guesses a status from the screen.
- Settings → Agents tells you when an agent command is found but doesn't work (for example VS Code's Copilot shim without the Copilot CLI), with the program's own message.

### Fixed
- Starting OpenCode or Antigravity with a first message no longer fails: OpenCode read the message as a folder and Antigravity refused it. They now get it through `--prompt` and `-i`.

## [0.3.0] - 2026-11-24

### New
- **Edit and save files on your other machines.** Files opened from a remote space are no longer read-only: Save writes them on that machine through herdr-core, and if the file changed there since you opened it you get Reload or Overwrite instead of losing either version.
- **Manage remote files from the Files panel.** New file, new folder, rename, move, duplicate and delete work on other machines too; delete moves to that machine's trash so it can be restored.
- **Diagnose a machine** in Settings → Machines: core versions on both ends, round-trip time, system, uptime, shell, disk and Git, with a Copy report that leaves out host and user names.
- **Check GitHub for Herdr REA releases** in Settings → Updates. It asks only when you press the button and never downloads or installs anything by itself.
- Git staging, commits, discards and workspace search work in remote spaces, using that machine's Git.

### Fixed
- `herdr-rea --version` and `--help` no longer crash when their output is captured or piped and closed early.

## [0.2.0] - 2026-11-24

### New
- **Edit files in Herdr REA.** Open a file from the Files panel (Edit, double-click or its menu) or from search: syntax colours, Ctrl+S, Ctrl+F, Ctrl+G, unsaved-change dot, and a warning instead of overwriting a file that changed on disk. Line endings and BOMs are kept.
- **Manage files from the Files panel.** Right-click for open, copy path, new file or folder, rename, duplicate, delete (to the Recycle Bin, after asking) and reveal in File Explorer. Browse up with the path at the top.
- **Stage, unstage, commit and discard in Changes.** Commit takes only what you staged and shows the new commit id; discarding asks first and names the file.
- **Find in workspace** with Ctrl+Shift+H: file names and text across the space's folder, skipping ignored and dependency folders.
- Settings has Shortcuts (every binding, searchable) and About; Agents shows each agent's version.
- The palette can toggle the Files and Changes panels and run Git and Files actions.

## [0.1.17] - 2026-11-22
<!-- spotlight -->

### New
- **Choose what a Ctrl/Cmd-click does.** A mod can take over clicks on links and file paths in your terminals. Open localhost links through your SSH tunnel, jump to file.rs:42 in the Neovim you already have open, or show a screenshot in a pane. Ask your agent to write one for you. (#228, #1203)
- **Resize panes from the keyboard.** Add pane.resize to keys.json, for example on Ctrl+Alt+arrows. (#1087, thanks @darkwebber)
- **Name your panes.** Rename is at the top of the pane menu. (#1086, #1160, thanks @darkwebber and @abhijit-s)
- Cursor and VS Code remote links open when you Ctrl/Cmd-click them. (#998, thanks @martintrifunov)
- The file preview and the Changes diff use your terminal font size. (#648, thanks @carun)
- For mod authors: a layout turns link mods on with link_handlers, scripts can name panes with pane.rename, and copies of a mod with the same props now share localStorage.

### Fixed
- **A mod or layout with a dot, colon or emoji in its name no longer crashes Herdr.** Before, it crashed every time that mod or layout opened, startup included.
- **Remove worktree checks before it closes anything.** It refuses a main checkout and tells you when a worktree is locked. On macOS and Linux it also waits until git has removed the folder, so your terminals stay if git says no.
- **The Changes panel keeps up when you switch spaces,** even if the last repository was slow or a file preview got stuck. (#1253)
- **A mod waiting on a TCP connection no longer freezes the whole window.** Saving it reloads in a moment instead of several seconds. (#1234)
- **Toasts show the whole message,** long errors included, and scroll if it doesn't fit. (#782, thanks @Danipulok)
- Keeping a peeked agent from another machine puts it in a space on that machine. (#1165, thanks @DeevsDeevs)
- In the agents list, a sub-agent you kept as a pane shows its own "done", names keep an emoji at the start, and the rail marks the agent you're on. (#1004, #1141, #969, thanks @martintrifunov, @eatnows and @jaklimoff)
- The command palette only offers themes that fit your light or dark window. (#1120, thanks @Fiyxxx)
- A text field in a dialog keeps the keyboard when you come back to it. (#1089, thanks @darkwebber)
- A repository kept as project/.bare is named after the project. (#1001, thanks @mfassaie)
- Agents start and show up under shells like nushell, and NixOS wrappers stay first on PATH. (#240, #686, thanks @gek0v)
- Pasting an image or files into a terminal on another machine shows "Sending" while it's on the way.
- After a mod reload, the app log says which of its tasks were cut off. (#1034, thanks @tjbtiller)
- The status bar says "1 agent", and Split down has its own icon. (#982, #996, thanks @henrik and @nhat251)

## [0.1.16] - 2026-11-14

### New
- **On macOS, Herdr has a full menu bar.** File, Edit, View, Window and Help, each item running the same command as its key, and showing your own shortcut when you changed it in keys.json. Cmd+M minimizes the window (if you edited keys.json, add `"cmd-m": "window.minimize"` yourself). (#783, #902, thanks @franklintra and @Zihao-Qi)
- **On macOS, Cmd+A selects all text in a terminal,** as in Terminal.app and Ghostty (if you edited keys.json, add `"cmd-a": "terminal.select_all"`). Elsewhere `terminal.select_all` can be bound in keys.json. (#871)
- **Terminal text weight is a setting:** `font_weight`, also in Settings and in a layout. Text looks as before unless you change it; lighter weights look closer to Ghostty. Bold stays bold. (#332, #134, thanks @abhijit-s)
- **Line height, letter spacing and scroll speed are settings,** also in the Settings window: `terminal_line_height`, `terminal_cell_width` and `terminal_scroll_speed`. (#962, thanks @glappen)
- **Copy on select can be turned off:** `"copy_on_select": false` in settings.json. (#656, thanks @martintrifunov)
- **New worktree can put checkouts in a folder you choose:** `worktrees.directory` in settings.json. The default stays `~/.herdr/worktrees`. (#1011, #855, thanks @SabotageAndi)
- **A layout can blur the desktop behind a see-through window** with `window_blur`. (#702, thanks @jaklimoff)
- Mods can make files and folders draggable into a terminal (`drag_paths`), which types their paths there. (#320, thanks @youpele52)
- **Goose, oh-my-pi (omp) and Cursor's agent** show with their own icon and name and start from the new agent menu. (#544, #730, #728, thanks @jespada, @fang2hou and @yankewei)
- When a remote Linux machine would stop your agents once you disconnect, Add machine and Settings > Machines say so, with the one command that fixes it (needs herdr-core 0.1.21).
- Mods can select terminal text from the keyboard, for a copy mode: `terminal.select`, `terminal.adjust_selection` and the selection in `focused()` and `terminals()`. (#360, thanks @guillaume86)
- Mods can set the window title, hear a trackpad pinch (`on_pinch`), and read and replace a script editor's selection. (#681, #788, #923, thanks @emma-campbell, @c3nx and @BernardMora)
- Mods can stop a folder watch they no longer need. (#878)
- Mods can read how far each terminal pane is scrolled (`panes()` `scroll`), for example to draw their own "jump to bottom" button. (#1015, thanks @enesbala5)
- Mods can tell when `herdr-app check` is loading them (`checking()`), to skip starting helpers or writing files during a check. (#1033, #927, thanks @tjbtiller)
- On macOS, mods can put a badge on Herdr's Dock icon with `setBadge`, for example how many agents need you. Herdr sets none by default. (#1027, thanks @danicrg)
- `space.new` and `tab.new` can open without taking the focus. (#602, thanks @claytonfaria)
- `tab.move` can step a tab left or right (`by: -1` / `by: 1`), so keys.json can bind it directly. (#1040, #1003, thanks @sundarshahi)

### Fixed
- **Editing a mod many times no longer breaks every mod.** The mod engine used to run out of memory after a few hundred reloads, and mods that failed to load then stayed broken until Herdr restarted. (#760, #1020, thanks @chanyang721 and @tjbtiller)
- **Underlines draw in their style and color:** curly, dotted, dashed and double, as editors use for diagnostics. (#984, thanks @CptnKirk)
- **Images drawn by Neovim no longer show a thin line at every row.** (#985, thanks @Brusdeylins)
- **A tab Herdr named itself follows its agent's session title,** like the agents list, so a renamed Claude Code or omp session shows in the tab bar. A name you gave the tab stays. (#737, #618, #1031, thanks @chasereyn)
- **Pane navigation keys work while a pane is zoomed;** the zoom follows you to the next pane. (#968)
- **Zooming a pane gives it the keyboard.** Zooming a pane from its header or `pane.zoom` used to leave the keyboard on the pane it hid, so closing a pane could close the hidden one. (#1058, #1057, thanks @jaklimoff)
- **On Windows, agents and terminals start when PowerShell 7 isn't on PATH,** together with herdr-core 0.1.21 or newer (Herdr updates the core for you). (#967)
- **Middle-click no longer pastes the clipboard by accident on macOS:** it does nothing there, like Ghostty. On Linux it pastes your last selection, as other Linux terminals do, even with copy on select off. (#1025)
- **Scrolling over the tab bar moves one tab at a time.** A trackpad flick used to jump several tabs, so you could end up typing to the wrong agent. (#812, thanks @iyansr)
- Letters sit centered in their cells as in Ghostty. (#881, thanks @abhijit-s)
- Many folder watches no longer get stuck at the 64-folder limit after mods close or layouts switch. (#878)
- New worktree gives branches with non-Latin names (Korean, Chinese, Hindi, emoji) their own folder, instead of checking out into the repository's folder. (#1044)
- The Spaces sidebar stays responsive with many repositories, and one failed git check no longer makes a repository's worktrees lose their grouping. (#856, #857, thanks @Soph and @ibarsi)
- Selecting text in one mod no longer extends into the mods around it.
- A damaged saved value no longer makes the sidebar, tab bar or agents list disappear. (#1028)
- Agents started from + work when your shell is one Herdr doesn't know, like nushell.
- On macOS, agents started from + in fish show their name and icon. (#786, thanks @zztalker)
- When an update can't be put in place, Herdr says why (on Windows: close Herdr's terminals or restart) instead of "no update is ready yet".
- A core installed by a package manager is no longer updated by Herdr; Settings says a newer version is available so you can update it there. A core update error can be dismissed.
- Zooming no longer drops settings Herdr doesn't know (like mods' own keys) from settings.json.
- Add machine lists the machines you already added in their own section.
- The Settings window never overwrites a settings.json it can't read. (#411, thanks @abhijit-s)
- An unnamed tab is named after its program. (#892, thanks @akijakya)
- The spaces list keeps the active space in view, and long space names use the sidebar's width. (#977, #865, thanks @w4rc0n and @SiliconKaiser)
- A dropped file on another machine's terminal says why it wasn't sent, and mods asking for hc use the core Herdr found. (#811, #825, thanks @sundarshahi)
- `herdr-app shot` shows the current frame even when the window isn't being drawn, instead of an old one. (#1047, thanks @minatoaquaMK2)
- Text fields paint their selection in the theme's selection color. (#768, thanks @martintrifunov)
- An agent title starting with a bracket keeps it. (#935, thanks @fryorcraken)
- The Herdr 98 date and time dialog works. (#940, thanks @renny-ren)
- Mods: `tab.move` with a pane id fails instead of crashing Herdr, and a list's `scroll_to_bottom` lands on the last row. (#752, #973, thanks @abhijit-s and @jaklimoff)

## [0.1.15] - 2026-11-10

### New
- **Terminal rows are as tall as in Ghostty.** Herdr used to add about 15% extra space to every line, so the same font looked looser than in other terminals. Rows are now sized from the font itself, at every zoom and font size, and more lines fit on screen. (#66)
- **A layout can choose the mod that shows notifications:** `"toast": "<mod>"` in the layout. The shipped toast is unchanged. (#364, thanks @ngotchac)
- Mods can scroll a normal scroll area to one of its children: `ScrollHandle.new()`, `.track_scroll(handle)` and `handle.scroll_to_item(index)`.
- Mods: `knownAgents()` now rejects when the check itself fails, instead of reporting every agent as not installed.

### Fixed
- **On macOS, files and screenshots can be dragged into a terminal.** Dropping a file from Finder works right after typing, and the floating screenshot thumbnail (Cmd+Shift+4) attaches to Claude Code and other programs. (#654, #709, thanks @EliaTogni and @rqres)
- **On macOS, the + menu no longer shows every agent as "not installed" right after login or a restart,** and `herdr-app check` works then too. When Herdr can't check, it says so instead of calling agents missing.
- **On macOS, reopen older terminals once.** Terminals opened before herdr-core 0.1.20 can still end when Herdr quits, and this update quits Herdr once. Once herdr-core is 0.1.20 or newer (Settings > Updates shows it), close and reopen those terminals, or restart your Mac, and they are safe from then on.
- **On Linux, Herdr opens on a fresh Ubuntu 26.04 or Fedora 45.** It no longer needs the X11 keyboard library on Wayland. (#839)
- **A terminal printing a lot of output no longer freezes the whole window.** (#748)
- **An agent you come back to leaves "done"** in the agents list.
- With many tabs, the tab bar scrolls to the active tab. (#802)
- Coming back to a terminal that another device (your phone) resized takes its size back when you click it or switch to its tab or space, not only when you type.
- The Spaces sidebar groups worktrees right away in large repositories (seconds before).
- The Open worktree dialog takes the keyboard after a slow first load. (#798, thanks @ilstar)
- Creating a worktree on this machine while a terminal on another machine is focused no longer fails and leaves the space out of the sidebar.
- Playing a GIF or other animated image in a terminal uses far less memory, and gives it back when the image leaves the screen. (#560)
- Settings: the font list stays inside the window, and Add machine shows login instructions you can copy.
- Layout terminal blocks stay in place when the connection to their terminal drops. (#761)
- Dragging a block that is squeezed very small no longer crashes Herdr.
- On Windows, clicking into an ssh or tmux terminal no longer sends a stray drag that changes its selection. (#759)
- Ctrl and Alt held during a mouse click or scroll, and Shift during a scroll, reach programs that track the mouse. Shift+click still selects text.
- The picker's earlier rows can be reached with the keyboard.
- The wide CJK space (U+3000) is drawn when the font has a glyph for it. (#777)
- A sub-agent on another machine shows under its parent in the agents list.
- A bottom pane header draws its divider above the header. (#712, thanks @Zihao-Qi)
- An agent's spinner after a title prefix no longer shows in its name. (#626, thanks @namastex888)
- An agent title that is a folder no longer replaces the tab's name. (#740, thanks @chasereyn)
- Clicking the "Esc" hint in a dialog closes it. (#690, thanks @VinhLe1410)
- Mod icons load when the mod folder is a link. (#427, thanks @ngotchac)
- The Changes diff keeps tab indentation. (#366, thanks @sundarshahi)
- From this version on, Herdr keeps space and tab details that a newer Herdr saved on the same machine, and saved files keep their permissions. (#729, #722, thanks @abhijit-s)
- On Windows, updates apply when Herdr was started from its install folder, file links with encoded characters open, and Add machine lists every host from a wildcard `Include`. (#673, #663, #672, thanks @sundarshahi)
- On KDE Plasma, the Herdr icon shows right after install. (#703, thanks @okurmustafa)


## [0.1.14] - 2026-11-08

### New
- Settings > Add machine tells you what to run when a machine needs a password, a new host key or herdr-core installed there, instead of opening a setup terminal. Once you've added it yourself, the list shows it as added.
- Mods can swap two panes by id with `pane.swap`. (#665, thanks @sQVe)
- Kimi Code gets its own icon. (#647, thanks @SuTang-vain)
- Mods can give `exec` a timeout: `exec(cmd, args, { timeout })` in milliseconds, up to 10 minutes (30 seconds by default). Opening a worktree in a large repository uses it.

### Fixed
- **Mods no longer all break at once after a while.** Opening Settings, the palette or a picker, or switching layouts, slowly filled up the mods' memory until every mod showed "This view could not be re-rendered". Mods also open faster now. For mod authors: the top of a mod's file now runs once and is shared by all its copies; keep per-copy state in the class.
- **On macOS, `herdr-app check` no longer leaves a second Herdr icon in the Dock.** Quitting that icon, or switching Herdr off under Background App Activity in Settings, ended every terminal. (#398, thanks @revofusion)
- Cmd+W and Cmd+Shift+W with Settings, the palette or a picker open close that window, not the terminal behind it.
- A pane that opens while the window is still laying out shows all of its output: a long line could lose its end, on screen and when copied.
- Layouts you've edited by hand keep all their pieces when a terminal in them ends or can't be reached.
- Two agents in one tab show their own names in the agents list.
- Codex started from the + menu keeps its own session, so closing one Codex no longer ends the others. This needs Codex 0.156 or newer. (#657, thanks @martintrifunov)
- On Windows, the + menu no longer marks installed agents as not installed.
- When Herdr can't reach a running core, it says why and how to fix it, instead of showing the install screen.
- On Linux with fcitx4, Chinese and other input methods keep working. (#558, thanks @SailorMoonQ)
- On Linux, the input method keeps working after switching windows.
- On KDE, the window no longer opens tiny. (#601, thanks @zdziejowski)
- New terminals start in the right folder when you open several at once, and start in your home folder when the folder they'd inherit is gone. (#511, thanks @JJLiebig)
- Zooming into a pane while moving between agents shows the right pane. (#568, thanks @martintrifunov)
- A kept sub-agent shows once in the agents list, under its parent. (#539, thanks @mertkaradayi)
- Toasts name agents by their proper name. (#530, thanks @thuanlm215)
- Find highlights all of a wide character. (#587, thanks @chanyang721)
- Clicking in a program that takes the mouse clears your selection. (#369, thanks @sundarshahi)
- The Changes list fills its panel and scrolls to every changed file. (#474, thanks @shadownrx)
- The palette scrolls past group titles, and shows ⌘ only on macOS. (#531, thanks @patrick-xin; #478, thanks @JJLiebig)
- Dialogs, the confirm dialog and Settings look right: sized to their content, rounded corners, layout previews and long theme names stay in their cards. (#593, thanks @karlAlnebratt; #570, #437, #621, thanks @martintrifunov; #457, thanks @yankewei)
- The sidebar rail's items line up. (#453, thanks @log4b)
- Pressing rename again closes the rename prompt. (#569, thanks @martintrifunov)
- Idle windows no longer wake every mod 20 times a second. (#548, thanks @abhijit-s)
- `herdr-app check` no longer touches the running app's shared mod state. (#516, thanks @JJLiebig)
- The terminal menu leaves out pane items where there's no pane, and mods see which terminal has the keyboard. (#553, #554, thanks @thuanlm215)

## [0.1.13] - 2026-11-04
<!-- spotlight macos -->

### New
- **On macOS, programs in your terminals can reach your local network and use the microphone.** Herdr's core is now its own app, Herdr Core: macOS asks once for each (the network prompt may say herdr-core), click Allow. Terminals opened before this update need to be reopened once. Node, Copilot or a model server on another machine connect; voice input works. (herdr-core#100)
- **Find in a terminal.** Cmd+F on macOS, Ctrl+Shift+F on Linux and Windows searches the screen and its history. If you've edited your keys.json, add "cmd-f": "terminal.search" (or "ctrl-shift-f") to its terminal section yourself. (#436, thanks @SOUMITRO-SAHA)
- Terminal panes show a scroll thumb you can drag. (#428, thanks @msly)
- Programming ligatures, off by default: set font_ligatures to true in settings. (#244, thanks @ruilopesm)
- Mods and agents can scroll a terminal's history with terminal.scroll, and keys.json can bind a command with arguments. (#455, thanks @sQVe)
- dsh-tui agents have their own icon and start from the new agent menu. (#335, thanks @tsonglew)

### Fixed
- Programs start at the size of their pane, so the first screen of an agent isn't drawn at the wrong width.
- On Windows, Nerd Font icons show again.
- On Windows, links with an = in them open in the browser.
- On Windows, agents and the Files panel work on remote Windows machines.
- On Windows without a GPU, Herdr uses far less CPU. (#424, thanks @kiote)
- On Windows, OneDrive folders and paths with curly quotes open in Files. (#354, thanks @chanyang721)
- Ctrl+[, Ctrl+I, Ctrl+M, Ctrl+_ and Ctrl+- reach programs as they do in other terminals.
- Cmd+C reaches the program when nothing is selected. (#319, thanks @sllrs)
- The agents list no longer breaks with "This view could not be re-rendered" on busy setups. (#485, thanks @mike-north)
- Open worktree no longer breaks in repos with many worktrees. (#486, thanks @martin-ro)
- Switching back to the tab from a home page gives the terminal the keyboard again. (#484, thanks @ngotchac)
- Cmd+1 to 9 follow the order of spaces in the sidebar.
- The pane focus ring shows only where the keyboard really is.
- Shortcut keys work right after start, even with no space open.
- The shortcuts overlay closes with the same key, and Ctrl+? opens it on Linux.
- Wide fallback symbols like 🕹 fit their cell instead of covering the next one. (#468)
- Braille dots are spaced evenly. (#351, thanks @leoscricca)
- On Linux, no light flash when Herdr starts on a dark desktop. (#225, thanks @claytonfaria)
- On Wayland with several seats, the mouse and keyboard work. (#123)
- Tabs you're not looking at resize with the window. (#340, thanks @imakil195)
- Mods see when the window loses and gets focus. (#350, thanks @ngotchac)
- The font picker no longer crashes on some fonts. (#316, thanks @ruilopesm)
- The command palette scrolls smoothly. (#348, thanks @patrick-xin)
- Add machine lists hosts from Include files in ~/.ssh/config. (#328, thanks @ashrodan)
- Selected text in mod text views stays readable.

## [0.1.12] - 2026-11-02
<!-- spotlight macos -->

### New
- **On macOS, your agents now run fully apart from the app.** Close Herdr, quit it, update it: your agents keep running. Agents already running pick this up the next time they start.
- On macOS, the system may ask once if **herdr-core** can access a folder like Documents. That's Herdr; click Allow.
- On macOS, Settings > Keyboard chooses what Option does: Alt, typing characters like á and €, or left or right Option as Alt.
- A machine that was rebuilt or replaced shows "rebuilt · Connect" in the sidebar: one click connects to the new one.
- Seen and pinned agents are shared between Herdr windows and the phone app.
- Mods can take the keyboard, so moving focus can land on them. (#283, thanks @Osc100)
- PiG agents have their own icon. (#299, thanks @balcsida)
- Add machine takes a port, like `can@server:2222`.

### Fixed
- On Linux, color emoji show in color instead of blank (Fedora's emoji font).
- Emoji like ✍️ and ❤️ take two cells and draw in color. (#287, thanks @occultsound)
- On macOS, programs in Herdr terminals can ask for the microphone, camera and to control other apps. (#137, thanks @shivanandasai-altir; #252)
- Agents on another machine find the commands their shell setup puts on PATH. (#262, thanks @tajchert)
- New spaces open on the machine you're looking at.
- Horizontal scrolling reaches programs like vim and less.
- Clicks work in Textual apps.
- btop's braille graphs draw without gaps.
- Nerd Font icons use your terminal font.
- Rounded corners and dashed lines in boxes draw like Ghostty. (#255, thanks @occultsound)
- Herdr uses less CPU with many busy agents.
- A big project no longer makes the folder watcher burn a CPU core. (#263, #257)
- Mod pictures and icons update when their file is saved.
- Moving focus back into a split returns to the pane you came from. (#304, thanks @sundarshahi)
- Unnamed tabs show what their agent is doing in the agents list. (#281, thanks @sundarshahi)
- A new tab with no space open starts a space. (#303, thanks @sundarshahi)
- Files marks the files inside a new folder, and opens folder symlinks. (#309, thanks @Nagell; #301, thanks @azaeldrm)
- Lists in mods follow the zoom. (#296, thanks @Calonca)
- The + menu shows your agents right away. (#251, thanks @shellscape)
- Grok shows its own icon. (#293, thanks @Zynoo71)
- A malformed command can't close the tab you're on. (#297, thanks @chanyang721)
- On Linux, Ctrl+Insert and Shift+Insert copy and paste in new installs; add them to your keys.json to get them on an existing one. (#258, thanks @dr-moreira)
- In full screen on macOS, the sidebar header lines up. (#261, thanks @runkids)
- On Windows, file names in Korean, Chinese and other languages show and open in Files. (#236, thanks @loonslo)
- On Windows, Esc then Ctrl+C reach the program as two keys. (#162, thanks @JJLiebig)
- In Git Bash on Windows, the installer points to the PowerShell one. (#238, thanks @sundarshahi)

## [0.1.11] - 2026-10-31

### Fixed
- The window no longer freezes or spikes the CPU for seconds at a time while mods run.
- Programs get the new colors right away when you change the theme or switch light and dark. (#122, thanks @geoqiao)
- On macOS, Vietnamese input methods like OpenKey, DauKey and Gõ Nhanh type in terminals. (#230, thanks @emizuki)
- Links a program breaks across lines open with Cmd+click. (thanks @pdeveltere)
- Editing the theme you're using repaints the window. (thanks @shawnyeager)
- Mod tooltips show in embedded windows. (thanks @ruilopesm)
- Opening the palette or a popup again closes it instead of stacking another. (#151, thanks @ruttybob)
- The status bar shows your real palette key. (#150, thanks @ruttybob)
- The Go-to popup keeps the selected row in view. (#152, thanks @ruttybob)
- No empty strip under the agents list in a wide sidebar. (thanks @kaofelix)
- A failed update check no longer says "Up to date". (#186, thanks @weichieh0204)

## [0.1.10] - 2026-10-30

### Fixed
- Images that Claude Code, yazi and other programs draw with kitty placeholders show up instead of rows of boxes. (#110)
- Images are the right size and sharp on Retina and other HiDPI screens. (#70, thanks @wpdmitry)
- Hover effects work in Claude Code and other programs that track the mouse.
- A drag that starts in another pane no longer reaches nvim or tmux, and a drag inside one keeps working when you let go outside it.
- Dragging a selection past the top or bottom of a terminal scrolls it.
- Closing a tab or space no longer brings its terminals back as unnamed tabs for a moment. (#108)
- The + menu starts agents with 1 to 9 while it's open, and shows your own shortcuts. (#102, #133, thanks @notHuman9504)
- Add a machine lists every host in your SSH config and shows the install prompt on top. (#95)
- Your own alert sounds play, and sound changes apply without a restart.
- A layout block that shows the focused agent stays in your layout when that agent ends.
- The Files panel keeps your open folders and preview when you switch spaces. (#86, thanks @ruilopesm)
- Dragging a space in the sidebar shows where it will land. (#114, thanks @takahashi-seiryu)
- Long agent titles cut off before the pin and the time. (#127, thanks @rashim2104)
- The + above Spaces lines up with the sidebar button. (#121, thanks @weskor)
- On macOS, a slow mouse wheel scrolls terminals. (#80, thanks @juanibiapina)
- On macOS, Cmd+V pastes copied files and screenshots into agents. (#105, thanks @WesleyBLDC)
- On macOS, Cmd+Shift+[ and ] switch tabs, and other Shift+punctuation shortcuts work.
- On macOS, Option types [ ] { } on ABC-QWERTZ and ABC-AZERTY.
- On macOS, Vietnamese Telex and other input methods compose. (#93)
- On macOS, keys typed with Fn held, like Fn+Esc for a backtick, reach terminals.
- On macOS, agents started from the + menu load your login setup, like Homebrew's PATH.
- On Windows, Ctrl+V pastes text, like Windows Terminal.
- On Windows, the Files panel opens folders with spaces or parentheses in their path. (#130)
- On Windows, the window buttons line up and stay crisp at every display scale.
- On Linux, Chinese typed through fcitx or ibus on X11 comes out right. (#97)
- On Linux, accent keys no longer type a stray character first. (#87, thanks @ruilopesm)
- On Linux, right-clicking a tab no longer opens the window manager's menu too. (#79, thanks @dev-gvs)
- `terminal.open` with a command starts in the folder you give it.
- `herdr-app check` no longer crashes on mods with scrolling lists or layout animations.

## [0.1.9] - 2026-10-30

### Fixed
- On macOS, updates keep Herdr's Apple signature again, so macOS stops forgetting the permissions you gave Herdr.
- Herdr no longer uses CPU in the background when the Changes or Files panel is open in a git repo.
- Mods use less CPU while they wait for work.

## [0.1.8] - 2026-10-30

### New
- **Option works as Alt on macOS.** Claude Code's Option shortcuts work, automatically on US keyboards. Change it with `option_as_alt` in settings.json.
- **Programs can copy to your clipboard,** also from other machines. Pi's or Claude Code's own mouse selection lands on your clipboard.
- **Your own commands in the + menu.** Entries in programs.json show up, shell functions included.

### Fixed
- Accent keys work on macOS and with ibus on Linux, and Caps Lock types capitals on macOS.
- @, [ and friends type on Slovenian, German and other Mac layouts in every program.
- Terminal colors show exactly as programs set them, so powerline prompts look right.
- Double-click selects a word, triple-click a line.
- Agents start from the + menu under fish, and one that fails at launch says why.
- On macOS, the window buttons stay clear of a narrow sidebar and the tabs.
- You can type a commit message in the Changes panel.
- Spaces named with emoji or accents work everywhere.
- The font list in Settings scrolls on its own.
- A downloaded update installs at the next start, even after a crash.

## [0.1.7] - 2026-10-29

### Fixed
- Herdr no longer freezes when a terminal shows an older Nerd Font icon it has no picture for, like some powerlevel10k battery icons. It draws them as text instead.

## [0.1.6] - 2026-10-29

### New
- **Coming from herdr?** The welcome says what carries over and gives you one line for your agent to bring your keybinds and settings across. Open it again with Show the welcome again in the command palette.
- **Updates at a glance.** Settings → Updates shows the app and the core on one row each, with What's new a click away.
- **herdr-core updates with Herdr.** After Herdr updates, its core moves to the latest version too. Your terminals keep running.
- **Screenshots in feedback.** Drop images straight onto the feedback form.

### Fixed
- Paste and copy in a peek go to the terminal you're peeking at, not the agent behind it.
- Scroll back through thousands of lines instead of a few hundred.
- Mod data, like topics and colors, can't get lost if Herdr closes in the middle of saving.
- Commands with an argument they don't know say so instead of acting on the current terminal.
- On Windows, file links at the end of a sentence open the right file.

## [0.1.5] - 2026-10-27
<!-- spotlight -->

### New
- **Drag panes where you want them.** Hover the top of a pane and grab the dots. Drop it on another pane to swap them, or near an edge to put it beside. A highlight shows where it lands.
  ![Dragging a pane beside another](https://media.herdr.dev/0.1.5/pane-drag.webp)
- **Ctrl-click a terminal to peek at it.** When an agent mentions another terminal, like t2, Ctrl-click (Cmd on macOS) its address to see it over your tab. Go to jumps there.
  ![Peeking at a terminal an agent mentioned](https://media.herdr.dev/0.1.5/peek.webp)
- **Agents can see the window.** `herdr-app shot` saves a picture of Herdr as it looks right now, so an agent building a mod can check its work. `herdr-app --skill` and `hc --skill` teach an agent the rest.
- **What changed, after every update.** Release notes like these, in Settings → Updates, including versions you skipped.

### Fixed
- nvim and other full-screen programs redraw right after you resize their pane.
- On Windows, AltGr and accent keys type the right characters, and Shift+Enter adds a new line in Claude Code.
- On Windows, new terminals start in PowerShell 7 when you have it, and Herdr follows their folder.
- On macOS, Herdr keeps the permissions you gave it across updates.
- Short menus open next to the pointer instead of near the top of the window.
- Removing a worktree asks once, then removes it.
- Mods can fetch from the web, know their size, and clean up when they close.

## [0.1.4] - 2026-10-23
<!-- spotlight -->

### New
- **See the agents that need you first.** Pick Priority beside the Agents title: agents waiting on you, then the ones that just finished, then the ones still working. Grouped by space is still there.
- **Pin the ones you're watching.** Hover an agent and click the pin. Pinned agents stay on top in both views until they end.
- **Fold what you don't need.** Click a space or section header to fold it; the header still shows how many agents are inside.

### Fixed
- Temporary agent sandboxes stay out of your spaces and machine lists.
- The agents list keeps its place when you scroll.
- An agent you're in moves to its new section right away.
- A pane closes when its terminal finishes instead of showing “has finished”.
- On macOS, the red close button hides Herdr instead of leaving it without a window.
- Mods reload cleanly when you save them, and tell you when a save didn't load.
