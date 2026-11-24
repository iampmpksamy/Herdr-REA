# Herdr REA on Linux — troubleshooting

Each entry was seen while testing M06 on Ubuntu 24.04.

| Symptom | Cause | What to do |
|---|---|---|
| The window does not open; log says `Wayland compositor does not provide wl_seat` | The compositor has no input seat (e.g. Weston's headless backend). GPUI needs one. | Use a normal desktop session, or start Weston with a seat (its X11 backend). |
| High CPU (~20%) while idle, log says `No DRI3 support detected` | Running under Xvfb or a remote X server without DRI3: Vulkan falls back to llvmpipe (software) and draws on the CPU. | Use a local desktop session with GPU drivers (`mesa-vulkan-drivers`). |
| `hc` in a Herdr REA terminal is a different version | Your shell rc puts `~/.local/bin` (an official Herdr core) first on PATH. It talks to Herdr REA's session but is another binary. | Use `/opt/herdr-rea/core/hc` (portable: `<folder>/core/hc`), or keep the official core current. |
| Rename/Move fail with "Invalid argument" (0.5 builds) | NTFS/FUSE drives cannot refuse an overwrite atomically. | Fixed in 0.6.0 (falls back to check-then-rename). |
| A program run with `sudo`, or `ping`, is not named after a reboot | Programs with setuid/file capabilities are hidden from herdr-core by the kernel. | Known limitation; the terminal still gets a fresh shell and nothing is re-run. |
| Delete says `gio is not installed` | `libglib2.0-bin` missing (portable install). | `sudo apt install libglib2.0-bin`. Herdr REA never deletes permanently instead. |
| Trash restore from a terminal says `Operation not supported` | `gio trash --restore` needs gvfs on a desktop (D-Bus session). | Restore from the file manager's Trash, or run it inside the desktop session. |
| Tamil (or another Indic script) looks squeezed in the terminal | The terminal grid gives each code point one cell; wide clusters are scaled to fit. | Known terminal limitation; text in the editor and UI is not affected. |
| Emoji are monochrome in the terminal | The terminal font fallback does not use the colour emoji font. | Known limitation. |
| The window opened partly off a small screen (0.5 builds) | The first size was not limited to the screen on Wayland. | Fixed in 0.6.0. |
| A machine shows **unreachable** after its server was reinstalled | Its SSH host key changed; OpenSSH refuses it and Herdr REA never overrides that. | Check the new key, then fix it yourself: `ssh-keygen -R <host>` and connect once with `ssh`. |
| An agent shows **Blocked** right after starting | It is asking you to trust the folder. | Answer it in the terminal; Herdr REA never answers for you. |

Logs: start from a terminal with `RUST_LOG=info herdr-rea` to see the app's log on stderr.
