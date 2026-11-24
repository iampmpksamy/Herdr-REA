# Web threat model (gateway + browser app)

**Asset:** a gateway that can run shells and agents, read and change files, and reach other
machines over SSH — as the OS account it runs under. Compromise = code execution as that account.

## Trust boundaries

| Boundary | Trusted side | Untrusted side | Control |
|---|---|---|---|
| Internet/LAN → reverse proxy | proxy, gateway | any network client | default bind 127.0.0.1; HTTPS by the person's proxy/tunnel; no gateway port is opened by us |
| Browser → gateway | gateway | requests, cookies, origins | session + CSRF + exact Origin; validation; limits |
| Other web pages in the same browser | — | cross-site requests/WebSockets | `SameSite=Strict`, Origin check on changes and WebSocket upgrades, no CORS headers |
| Gateway → herdr-core | both (same account) | — | private `hc connect` pipe; explicit methods only |
| Terminal output → browser | — | programs' escape sequences | xterm.js: no link opening, no clipboard writes (no OSC 52 handler), no window ops; output never parsed as HTML |
| File contents → browser | — | files | shown as text (Angular escaping); binary not shown; 1 MiB cap |
| Gateway → remote machines | — | remote hosts | OpenSSH host-key checking (never bypassed); confinement checked on the remote side |
| Mods / agents | — | agents' actions | agents ask before trusting folders; the gateway never answers for them |

## Attackers considered

1. **Remote unauthenticated client** — every API except health/ready/setup/login needs a session;
   setup needs a one-time token from the gateway's private data folder; login is rate limited.
2. **Malicious website visited by the owner** — cannot read responses (no CORS), cannot send
   changes (no CSRF token, wrong Origin), cannot open terminal WebSockets (Origin check — the
   cross-site WebSocket hijacking case).
3. **Stolen session** — revocable; idle and absolute expiry; open terminals close within 30 s of
   revocation; cookies are HttpOnly (not readable by page script).
4. **Malicious program output** — escape sequences cannot open links, write the clipboard or run
   script in the page.
5. **Malicious file names/paths** — fixed scripts, names as arguments, workspace roots, physical
   parent checks (local and remote), never-overwrite, trash instead of delete.
6. **Hostile network for SSH** — unknown or changed host keys are refused; the browser cannot
   accept a key.

## Out of scope / residual risk

- A second user: the gateway has one owner; HC_SESSION is not an authorization boundary.
- A malicious local process racing directory swaps (TOCTOU) in Files operations.
- The owner's own commands, agents and repository hooks (`git commit` runs the repo's hooks, as the
  desktop does).
- Anyone who can read the gateway's data folder or run as its account.
