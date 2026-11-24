# Reconnect architecture

Reconnection is owned by herdr-core, not by the window.

- The local core keeps the SSH transport per machine. On loss it reports `reconnecting` and
  retries; when the host can't be reached it reports `unreachable` (observed for refused and
  timed-out hosts). The retry timing lives inside herdr-core and was not measured here. States reach the app through `hc machine ls` / the core's events and are shown in the
  sidebar group and Settings → Machines.
- Remote terminals are never restarted by a reconnect; the window re-attaches to the same
  addresses and redraws from the core's screen state.
- Commands from mods (`exec`, file reads/writes) fail fast with the core's error while a machine is
  unavailable (`machine_unknown`, `unavailable`); nothing is queued for later replay, so no write
  lands unexpectedly after a reconnect.
- `needs_login` (expired key, new password) stops retries until the person runs
  `hc machine login <name>`.

| Test | Result |
|---|---|
| Wrong port / unreachable address → `unreachable` | PASS (M01) |
| Auth failure → `needs_login` | PASS (M01) |
| Live disconnect and automatic recovery | **NOT RUN**: it needs interrupting the person's server or network; the brief forbids server-wide disruption to test reconnection. Safe way to run it: a disposable VM or WSL ssh server, then `ip link set down`/`up` on it. |
