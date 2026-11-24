# Command registry (M02)

There is one command system: the app's registry (`src/commands.rs`, `herdr-rea commands` lists
every command and its arguments). Keys (`keys.json`), the palette, menus, mods (`run(name, args)`)
and the CLI (`herdr-rea do …`) all use it. Mods add `<mod>.<command>` commands, delivered to a
shown copy through `nextCommand()`, and palette entries through their `mod.json`.

## Commands Herdr REA M02 relies on / adds

| Need (brief §9.2) | Command | Source |
|---|---|---|
| New / rename / change space | `space.new`, `space.rename`, `space.select`, `mod.open:picker` | app |
| New / rename / close / next / previous tab | `tab.new`, `tab.rename`, `tab.close`, `tab.next`, `tab.prev` | app |
| Split right / down, focus next pane, close pane | `pane.split`, `pane.go`, `pane.close` | app |
| Toggle sidebar | `layout.toggle:sidebar` | app |
| Toggle Files / Changes panel | `mod.open {name:"toggle-files"}` / `"toggle-changes"` | **REA mods** |
| Refresh Files, new file, new folder | `files.refresh`, `files.new-file`, `files.new-folder` | **REA (files)** |
| Open file | Files panel / search (`pane.split {mod:"editor", props}`) | **REA** |
| Save file, find in file, go to line | `editor.save`, `editor.find`, `editor.goto` | **REA (editor)** |
| Find in workspace | `mod.open {name:"search"}` (Ctrl+Shift+H) | **REA (search)** |
| Terminal find | `terminal.search` (Ctrl+Shift+F) | app |
| Git stage all / unstage all / commit / refresh | `changes.stage-all`, `changes.unstage-all`, `changes.commit`, `changes.refresh` | **REA (changes)** |
| Open Settings | `app.settings {section}` (adds `agents`, `shortcuts`, `about`) | app + REA |
| Add machine | `mod.open:machine-add` | app |
| Start an installed agent | `+` menu, Settings → Agents, `tab.new {argv}` | app + REA |

Mod commands that need a shown panel say so by doing nothing when it isn't shown (documented in
the palette entry's group). Unknown command names return an error listing valid ones.
