# Remote session lifecycle

| Event | Remote terminals | Window |
|---|---|---|
| Space created on a machine | remote core starts the shell (`keep: true`) | sidebar lists it under the machine group |
| Herdr REA window closed | keep running in the remote core | reopens to the same spaces/tabs/terminals |
| Local core restarted / stopped | keep running remotely; the local core reconnects on start | same addresses (`<machine>/tN`) |
| Network lost | keep running; machine shows `reconnecting` / `unreachable` | panes show the last screen; input waits |
| Machine removed from the list | keep running there (`hc machine rm` doesn't stop them) | spaces disappear from this window |
| Terminal closed in the window | ended in the remote core | |
| Remote reboot | lost programs come back as shells in their last folder (core `keep`) | |

Layouts of remote spaces live in **that machine's** core document, so every Herdr client
connected to the machine (including the official Herdr app) sees the same spaces. M03 tests used
an isolated local session (`HC_SESSION=rea-m03`) and made all edits in a local space; two editor
panes accidentally split into an existing remote space were closed again within seconds
(see [MILESTONE-03-TEST-REPORT.md](MILESTONE-03-TEST-REPORT.md)).
