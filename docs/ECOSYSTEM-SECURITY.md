# Ecosystem security and threat model (M08)

**Status: design (M08, not yet implemented).** No test named here exists yet; every test id is a
planned test. Results go to `docs/MILESTONE-08-SECURITY-REPORT.md` (S19). The M07 web threat model
([WEB-THREAT-MODEL.md](WEB-THREAT-MODEL.md)) and gateway controls
([GATEWAY-SECURITY.md](GATEWAY-SECURITY.md)) still apply to the browser and `/api/v1` parts.

## Assets

| Asset | Why it matters |
|---|---|
| Each machine's herdr-core | anyone who can call it can run commands, read and change files, and control terminals as that OS user; it has no authentication of its own |
| Device seeds (OS keystore) | prove a device to the Hub |
| `data/hub.key` | proves the Hub to every connector; sensitive in backups |
| Owner password and sessions | full control of the Hub |
| `herdr-app` documents | a malformed one can make a desktop slot Undecodable |
| Terminal input and agent answers | must never be replayed or sent by a non-holder |
| Audit records | evidence; must hold no secrets |

## Trust boundaries

| Boundary | Trusted side | Untrusted side | Control |
|---|---|---|---|
| Internet → TLS terminator | the terminator (Cloudflare edge or Caddy) **is trusted in M08** (AR-1) | any network client | TLS; new routes 404 by default |
| Browser → Hub | Hub | requests, cookies, origins | owner cookie, CSRF, exact Origin, step-up |
| Connector → Hub | Hub after mutual auth | any dialer | Ed25519 proof, pinned Hub key, pre-auth limits, Origin/Cookie refused |
| Hub → connector | connector's local policy | the Hub's requests | typed allow-list, default-deny capabilities, local roots, kill switch, local audit |
| Connector → local core | both (same OS user) | — | explicit `HC_SESSION`; fixed core calls; no `on`, no raw RPC |
| Same OS user on the owning machine | **trusted** (AR-2) | — | stated in the UI: "Local programs on <machine> can still type" |
| Core metadata → Hub and browsers | — | names, titles, labels, OSC 7501 text | sanitized at the connector and the Hub; Angular interpolation only |
| Terminal output → browser | — | escape sequences | xterm.js without clipboard addon; OSC 8 confirm; titles as text |
| Hub → Hub-SSH machines | — | remote hosts | OpenSSH host-key checking; fingerprint confirmation on add and import |

## Threat table

Test ids point to the catalogue below. "AR-n" is an accepted risk.

| # | Threat | Mitigation | Test id or accepted risk |
|---|---|---|---|
| 1 | Device impersonation: forged `device_id`, stolen `device.json`, replayed handshake | Ed25519 seed only in Credential Manager or the Secret Service (file store only by explicit opt-in, with a badge); `device.json` holds no secret; `hub_nonce` single-use, tied to the socket, valid 60 s; the proof covers hub_id, hub_nonce, device_id, device_nonce and ts; the Hub stores only public keys and checks revoked and expires on every connect | TM-01 |
| 2 | Rogue Hub impostor (DNS hijack, mis-issued certificate) that does not relay to the real Hub | rustls with the platform verifier or a pinned CA file, never skip-verify; Hub key pinned at pairing; signed challenge and welcome, welcome bound to `device_nonce`; before `hello` the connector sends no snapshot and accepts no ops | TM-02 |
| 3 | Active relay at the TLS terminator (Cloudflare edge, or a MITM relaying to the real Hub) injects frames after a genuine handshake | the terminator already sees the owner's password at browser login, so it is inside the trust boundary in M08; blast radius limited by default-deny capabilities, the local kill switch, the endpoint audit and the absence of raw RPC; options: a LAN or private-network Hub URL, Cloudflare Access with MFA plus a service token; future fix: X25519 plus AEAD framing bound to the handshake | **AR-1** (no automated claim) |
| 4 | Pairing code brute force, request replay or spam | requests only during an owner-opened 10-minute window (404 otherwise); 50-bit single-use code stored hashed; 5 failures close the window; 5 requests per 10 min per trusted IP, 10 per hour globally; UNIQUE nonce; signed requests; device-signed polls; requests expire after 600 s; `claimed` is final | TM-04 |
| 5 | Pairing phishing: the owner approves an attacker's request | only requests carrying the owner's own window code are shown; the page shows name, kind, OS/arch, versions, core id, key store, source IP, age and fingerprint, and the desktop shows the same fingerprint; approval needs the "fingerprint matches" tick plus step-up within 10 minutes; one device per window; new devices start default-deny | TM-05; residual **AR-4** |
| 6 | A compromised credential that never rotates or expires | two-phase rotation every 30 days, signed with the old and new key; 90-day expiry; manual Rotate key; Revoke | TM-06 |
| 7 | Revocation fails to cut access, or cuts it by killing work | the Hub sends `revoked` and closes 4403 immediately, cancels ops and sends `lost(machine_revoked)` to relayed streams; the connector detaches with CLOSE frames only, removes its remote lease entries, deletes its keys and stops reconnecting; later authentication is refused | TM-07 |
| 8 | Unauthorized machine registration or core-id hijack (claiming another machine's `core_id` to divert routing) | machines only from an approved device's own core, an owner-added Hub-SSH machine, or an owner-confirmed import; a `core_id` is bound to its first device; a second claimant gets 4409 and an audit row, registry unchanged; a changed `core_id` under the same device waits for an owner-confirmed rebind | TM-08 |
| 9 | The Hub becomes a remote-execution relay: raw RPC, one-hop `x/t3` forwarding, `on`, argv or env injection | typed op allow-list; the connector builds every core parameter; no method passthrough; never `on`, `line`, `env`, `parent` or `caller`; addresses must match `^t[1-9][0-9bcdfghjkmnpqrstvwxyz]{0,6}$`; events carrying `machine` dropped; `machine.*`, `file.*`, send, keys and interrupt never used; agents only from the embedded registry; `cwd` under local `start_roots` | TM-09 |
| 10 | Cross-device or cross-machine authorization (op routed to the wrong machine; desktop credential used as a client) | each link bound to one `machine_id`; the Hub routes by registry route; the connector refuses ops for any other machine; device credentials rejected on every client API; local capability policy checked per op | TM-10 |
| 11 | A compromised Hub (database or process) | the DB holds only public keys; no SSH keys for desktops; never `machine.add` on them; each desktop keeps a local kill switch (`remote_access=false` disconnects within 2 s), default-deny capabilities, local roots (Files never reads or writes the app home, where `policy.json` lives, even when a shared folder holds it: S14 review round 3) and an endpoint `audit.jsonl` the Hub cannot erase | TM-11; residual **AR-3** |
| 12 | Browser session theft | `__Host-` cookie, HttpOnly, Secure, SameSite=Strict, stored as SHA-256; idle and absolute timeouts; WebSockets re-validated every 30 s; revocable sessions; step-up for sensitive actions; real client IP behind the trusted proxy recorded | TM-12 |
| 13 | Cross-site WebSocket hijacking or Origin bypass | exact Origin on `/api/v2/events` and `/api/v2/attach`; `/api/v2/connector` rejects any request with an `Origin` or `Cookie` header | TM-13 |
| 14 | CSRF on new v2 mutations | `change_guard` (exact Origin plus `x-csrf-token`) on every cookie-authenticated POST, PUT, PATCH and DELETE | TM-14 |
| 15 | XSS and malicious metadata from a compromised core (space, tab, title, label, OSC 7501 msg, device names) | `rea-protocol` sanitizes display strings (C0, C1, bidi stripped; length caps) at the connector and again at the Hub; Angular interpolation only (no `innerHTML`, no `bypassSecurityTrust`) plus a `displayText` pipe; CSP unchanged | TM-15 |
| 16 | Terminal escape-sequence abuse (OSC 52 clipboard, OSC 8 link spoofing, title injection) | xterm.js without a clipboard addon; OSC 8 links open only after a confirm showing the full URL; titles set as text | TM-16 |
| 17 | Malicious or oversized `herdr-app` corrupting a desktop's layout (slot Undecodable) | validation at the connector and the Hub: 1 MiB or less, depth 64 or less, 20,000 nodes or fewer, known node types only, ids by pattern; edits apply only known templates; golden fixtures decoded by the desktop's `mirror::Document` in both desktop CIs; an unknown shape makes the workspace read-only | TM-17 |
| 18 | SSH host-key spoofing for Hub-SSH machines | the image's `ssh_config` has `StrictHostKeyChecking yes` plus a managed `known_hosts`; add and import show the `ssh-keyscan` fingerprint for explicit confirmation; keys stay on the Hub host | TM-18 |
| 19 | Escaping file confinement on desktops (traversal, symlink, junction, ADS, device names, enclosing repo, a planted `.git` or bare repository, a program git takes from the work tree) | native canonicalize-then-prefix checks; final links and reparse points refused for writes, and a write's folder is reached without going through any link (also one that stays inside, e.g. `g -> .git`); `\\?\`, UNC, device names and `:` streams refused; writes never overwrite; deletion to the trash; **Files never writes into, makes, copies or moves a git directory** (S14 review rounds 1 to 3): no write names `.git` (any case, `git~1`, HFS-ignorable spellings) or creates or renames an entry named `HEAD` or `commondir` (`paths::check_write_path`), and none acts inside a folder that holds `HEAD` or `commondir`, or below one (checked on each folder's descriptor at write time; the person's `.bare`, `proj.git` and worktree folders included); a duplicate never copies a folder that is or holds a git directory (the source, every folder measured and every folder copied, on their descriptors) and is built under a reserved hidden name (`.rea-dup-`) no client can write into, renamed to its copy name only once complete, and removed when it fails (round 3: a copy of `.bare` built in the open could be given a client's `config` or `commondir` before its `HEAD` arrived, and swapped in for `.bare` by two renames); a rename, move or trash never takes a git directory, a shared or start folder, or a folder that holds one; so no config, hook, attributes or gitdir file can be planted where git looks and no client can build, copy or swap in a repository, and a folder holding `HEAD` is one the person made; **the app's own folder is never read or written** (round 3, TM-11: `connector/policy.json` is the local consent and a planted one would turn on control, start and agent answers live; `device.key`; the desktop's mods, frame and settings) and **git's own settings are never written** (`~/.gitconfig`, `~/.config/git`, `$XDG_CONFIG_HOME/git`: the connector's own git reads them), whatever the shared folders hold (by path on the opened folder, and by device and inode on the write walk); a shared folder inside the app home is refused by `policy set`, and one holding the home folder is accepted with a warning: **with Files on, a shared home folder lets a client write the person's other dotfiles** (`.bashrc`, `.profile`, autostart entries, `.ssh/authorized_keys`), which run programs or grant access later: share project folders; on a file system without `RENAME_NOREPLACE` (NFS, sshfs) a file is moved by link-then-unlink one op at a time, unlinking only the file it linked (residual: another program on that machine renaming within that instant), and a folder is not moved or duplicated there; upload temporary names are reserved and only the upload's own file is ever removed; git with `GIT_CEILING_DIRECTORIES`, `--no-textconv`, `safe.bareRepository=explicit`, only when the repository is the root itself (`--show-toplevel` = the root; the git dir `<root>/.git`, or a `.git` file whose git and common dirs lie under the policy's folders and hold `HEAD`) and then pinned to it (`--git-dir`/`--work-tree`). **Not covered** (open item 27 (h)): programs the repository's own config takes from the work tree (hooks such as husky's `.husky/*`, a `filter.<x>.clean = sh tools/clean.sh`, a diff driver or an `include.path` into the work tree) can be replaced through Files when Files and Git are both on, and then run on the next stage, diff, status or commit; on Hub-owned machines the same checks run in the change script (round 3: a duplicate of a folder that is or holds a git directory, and a rename, move or delete of a git directory, refused there too), with no content-writing route there. Windows: the folder a write acts in is pinned (no `FILE_SHARE_DELETE`) and checked on its handle's final path; a rename of an ancestor during an op is a residual risk until S17's runner tests it | TM-19 |
| 20 | Oversized requests or messages | body limits per route (workspace ops 1.25 MiB, others 256 KiB); pre-auth 4 KiB within 10 s; text 1 MiB, binary 64 KiB; chunked transfer caps | TM-20 |
| 21 | Event flooding (label or title storms, a hostile core) exhausting Hub memory | coalescing at the connector (4 per second per terminal); 8 MiB queue per link, then `missed` and a snapshot; per-link rate limits close with 4429; client sockets capped at 1 MiB, then resync; bounded ring | TM-21 |
| 22 | Stale controller leases blocking control | epochs only increase; remote entries expire after 30 s; arbiter restart grace; graceful shutdown clears entries; desktop take always works | TM-22 |
| 23 | Reconnect races and input replay | no input buffering anywhere; input before `stream.opened` or on a stale epoch dropped; takes are CAS writes; `issued_at` freshness and `op_id` dedupe on interactive ops | TM-23 |
| 24 | Agent-approval misuse (stale prompt, non-holder, queued answer, automatic Always) | verified adapters only (none in release builds); the connector re-checks blocked state with the same `status_ms` and `turn`; only the holder's own control stream; answers sent once, never queued; no Always action | TM-24 |
| 25 | Unauthorized provider launch or flag injection through the task | `agent_id` in the embedded registry and detected as installed (on the connector; on Hub-owned machines a missing agent launches nothing in that machine's login shell: open item 23); capability `start` required; a task starting with `-`, longer than 4 KiB or holding control characters other than newline and tab refused, and a one-word task for an agent without a task flag (it could name one of the CLI's own commands); the same rules (`rea_protocol::wire_connector::check_task`, `task_is_one_word`) on the connector, the Hub-owned `/api/v2` start and the M07 `POST /api/v1/terminals` (since the S11-S14 integration review), each refusal audited without the task | TM-25 |
| 26 | Credential leakage (logs, URLs, QR codes, backups, mods, setup token) | no secrets in URLs, QR codes, logs or status files; codes hashed; seeds stay in the keystore and mods never handle them; `hub.key` 0600 and documented as sensitive in backups; setup-token logging limited to before an owner exists; turning `REA_GW_LOG_SETUP_TOKEN` off on the live tile is a person-authorized step | TM-26 |
| 27 | Audit-log content leakage or tampering | allow-listed audit fields only: never input bytes, document bodies, file contents, passwords, codes or task text; a separate endpoint-side `audit.jsonl` | TM-27 |
| 28 | Login lockout or wrong attribution behind the tunnel (every client shares the docker-proxy IP) | `REA_GW_TRUSTED_PROXIES`: `CF-Connecting-IP` or `X-Forwarded-For` honoured only when the TCP peer is in the list | TM-28 |
| 29 | Automatic exposure of a new public connector or pairing endpoint | 404 unless `REA_HUB_CONNECTORS=1`, the owner toggle is on (step-up, audited) and, for pairing, a window is open; pre-auth limits; documented Cloudflare Access path or service-token rule | TM-29 |
| 30 | Same-user local processes (mods with exec, the `hc` CLI, agents) reading the keystore, editing `policy.json` or typing past the lease | documented trust boundary: the OS user on the owning machine is trusted; the UI says "Local programs on <machine> can still type"; mods never handle the device secret | **AR-2** (documented negative test TM-30) |
| 31 | Desktops older than 0.8, or non-REA clients, ignore `rea.control` | connector `hello` reports `desktop_lease_support`; the Hub marks `lease_enforced=false` and shows "Shared input" instead of claiming enforcement | TM-31 |

Every row maps to a test id or an accepted risk. Rows 5 and 11 have both.

## Test catalogue (planned)

| Id | Where | Assertion | Slice |
|---|---|---|---|
| TM-01 | `gateway/tests/m08-connector.mjs`; `connector/tests/keystore.rs` | a wrong key, a proof replayed on a new socket, a proof for another `hub_id`, `ts` skewed by 121 s, and a revoked device each give 4401 or 4403; `device.json` copied into another sandbox without the keystore item cannot authenticate | S6, S7 |
| TM-02 | `connector/tests/impostor_hub.rs` | a TLS-valid Hub with another key makes the connector close before `hello` and write `auth_required` / `server_identity_changed`; a welcome not bound to the nonce is rejected; zero core calls recorded | S6 |
| TM-04 | `gateway/tests/m08-pairing.mjs` | a reused code gives 404 or 410; the sixth wrong code closes the window; an identical replayed request gives 409 `nonce_seen`; a poll signed by another key gives 401; an injected clock gives expired; bursts give 429; no window gives 404; connectors disabled gives 404 | S4 |
| TM-05 | `web/e2e/m08-pair.spec.ts` | Approve stays disabled until the tick; without step-up the server returns 403 `reauth_required`; a second approval in the same window is refused | S15, S16 |
| TM-06 | `connector/tests/rotation.rs`; `gateway/tests/m08-connector.mjs` | after rotation the old key gets 4401 once `prev_valid_until` passes; a crash injected between ack and promote recovers with either key; a rotation missing `sig_old` is refused; an expired device gets 4401 `credential_expired` and the connector moves to `auth_required` | S6, S7 |
| TM-07 | `gateway/tests/m08-revoke.mjs` (Linux sandbox) | with a marker loop started from the web on the sandbox desktop, revoking closes the link within 1 s; `pid` and `created_ms` from `HC_SESSION=rea-m08-<run>-d1 hc get tN` unchanged; the marker keeps counting; a reconnect gets 4403; an audit row exists | S7 |
| TM-08 | `gateway/tests/m08-connector.mjs` | a test-only connector build (feature `fake-core-id`) for device B reporting A's `core_id` gets 4409 and A keeps its route; a wiped sandbox core gives `identity_conflict` until `POST /rebind` | S7 |
| TM-09 | `connector/tests/malicious_hub.rs` | a scripted Hub sends unknown ops, core method names, `x/t3` and name addresses, argv and env fields, an unknown `agent_id`, a task starting with `--`, and a `cwd` outside the roots; each is refused and audited; the core call recorder shows zero calls | S6 |
| TM-10 | S19 security suite (`gateway/tests/m08-security.mjs`) | a device signature presented to `/api/v2/machines` gives 401; an op for another machine is refused at the connector; with `layout_edit` off, workspace ops give 403 `capability_disabled` | S7, S19 |
| TM-11 | `connector/tests/malicious_hub.rs` | with `remote_access=false` written locally the connector disconnects within 2 s and refuses ops; `audit.jsonl` lines survive wiping the Hub DB | S6 |
| TM-12 | `gateway/tests/m08-security.mjs` | after a session is revoked, its events and attach sockets close with 4401 within 30 s; step-up routes without reauth give 403 | S5, S19 |
| TM-13 | `gateway/tests/m08-security.mjs` | events and attach with Origin `https://evil.example` give 403; the connector route with any Origin gives 403 | S5, S7 |
| TM-14 | gateway test over the `api_v2` router list | each mutation without the token gives 403 `bad_csrf` | S4 |
| TM-15 | protocol fixtures; Playwright | fixtures with `<img src=x onerror=alert(1)>`, U+202E names and 10 KB titles render as inert text; no dialogs and no CSP violations | S3, S16 |
| TM-16 | Playwright | printing OSC 52, OSC 8 and OSC 0/2: clipboard unchanged, no navigation, title shown literally | S16 |
| TM-17 | `protocol/rea-protocol/fixtures/malicious`; `src/mirror.rs` `#[test]`; e2e | 2 MiB, 10,000-deep and unknown-type fixtures rejected; every `fixtures/herdr-app/*.json` decodes as `mirror::Document` (ci-linux and ci-windows); an unknown node type written through the sandbox core makes the web workspace read-only | S3, S8, S9 |
| TM-18 | `scripts/m06-ssh-fixture.sh` | after the fixture host key rotates, the machine goes unreachable with a host-key reason and nothing reconnects silently; adding without confirmation gives 422 | S13 |
| TM-19 | `connector/tests/files.rs`, `gateway/tests/m08-files.mjs`, `web/e2e/m08-files.spec.ts`; windows-latest runner | Linux: `..`, absolute paths, symlinked final component and parent, a directory and a final entry swapped mid-race (every op, openat2 and the fallback walk, with decoys of every name under the outside folder), a root inside a larger repo (also with ':' in the parent), writes into `.git` refused, a `.git` file naming another repository; round 2: an in-root link into `.git`, the `.bare`/`proj.git` worktree layouts and the single-root `.git: gitdir: ./.bare` layout (each with the planted-filter positive control), a bare repository built without `HEAD` (the desktop panels' argv as the control, and `safe.bareRepository=explicit`), a nested shared folder never moved and git pinned to the checked repository, upload temporary names reserved and swap-then-abort/finish; round 3: a duplicate of `.bare`, `proj.git` and a folder holding a repository raced by a client renaming its `config` or a `commondir` into the copy (the judge's PoC: refused, nothing copied, git runs nothing), a repository moved into a folder while it is copied, copies built out of reach and never left half made, the app home inside a shared home folder (the judge's PoC: nothing read or written, policy.json unchanged) and git's own settings, the rename fallback (forced per thread) losing no file and its identity check (`files::linux` unit test); the Hub guard's duplicate/rename/delete of git directories (`workspace::tests`), and both in `gateway/tests/m08-files.mjs`. Windows runner: `mklink /J` junction, `file.txt:ads`, `CON`, `\\?\C:\`, a junction swapped in during a write, an item too large for the Recycle Bin | S14, S17 |
| TM-20 | gateway tests | oversized bodies give 413; a WebSocket frame over the limit closes 4413; an idle unauthenticated socket closes after 10 s | S5, S7 |
| TM-21 | sandbox storm, under `scripts/heavy.sh` | 50 terminals relabelled at 1 kHz for 60 s: Hub RSS grows by less than 50 MB, clients get resync, the desktop stays responsive | S19 |
| TM-22 | sandbox e2e | after SIGKILL of the browser holding the lease, the entry is gone within 35 s; after SIGKILL of the connector, the entry is cleared 30 s after restart; a desktop take with an entry present works immediately | S10 |
| TM-23 | sandbox e2e with `scripts/m08/cutproxy.mjs` | with the TCP proxy paused while a counted marker is typed, after reconnect the marker count equals the keystrokes delivered before the cut, zero duplicates; two browsers racing to take 50 times: exactly one holder each time, strictly increasing epochs | S10 |
| TM-24 | sandbox e2e, feature `test-adapters`, fake agent | an answer after the prompt changes gives `stale_prompt`; a non-holder gets 403; `issued_at` 20 s old gives 409 `expired`; the agent receives exactly one key; the UI has no Always | S11 |
| TM-25 | connector and Hub-core e2e | an unknown agent, an agent that is not installed, and the task `--dangerously-skip-permissions` are each refused and audited on both routes | S11, S6 |
| TM-26 | post-e2e scan | grep gateway logs, `connector.log`, audit tables, `audit.jsonl`, `status.json`, the DB dump and the app homes for test seeds, codes, passwords and session tokens: zero hits | S19 |
| TM-27 | post-e2e scan | unique marker strings typed during e2e do not appear in either audit store; every destructive op has an audit entry | S19 |
| TM-28 | gateway unit test; e2e | a header from an untrusted peer is ignored and from a trusted peer sets the key; 5 failures from IP A do not lock out IP B | S4 |
| TM-29 | deployment e2e | a default deployment returns 404 on `/api/v2/connector` and `/api/v2/pairing/requests`; with the env set but the toggle off, still 404 | S4, S18 |
| TM-30 | documented negative test | `hc send` on the owning machine still types (records AR-2, not a pass/fail control) | S19 |
| TM-31 | Playwright | a sandbox with `desktop_lease_support=false` shows the shared-input header | S16 |

## Accepted risks

Each needs the owner's sign-off before M08 can be called complete. They are listed again in
`docs/MILESTONE-08-SECURITY-REPORT.md` (S19).

| Id | Risk | Why accepted in M08 | Reduction | Future fix | Owner sign-off |
|---|---|---|---|---|---|
| AR-1 | An active relay at the TLS terminator can inject frames after a genuine connector handshake | the terminator already sees the owner's password at browser login | default-deny capabilities, local kill switch, endpoint audit, no raw RPC; LAN or private Hub URL; Cloudflare Access with MFA and a service token | X25519 plus AEAD framing bound to the handshake | ☐ not signed |
| AR-2 | Same-user local processes (the `hc` CLI, mods with `exec` or `hc`, agents using `hc send`, official Herdr on the same session) can type past the lease and read `policy.json` | herdr-core has no exclusive-input attach; the OS user is the core's only access boundary | UI text "Local programs on <machine> can still type"; mods never handle the device secret | an upstream exclusive-input attach | ☐ not signed |
| AR-3 | A compromised Hub has owner-level control within each desktop's enabled capabilities | the Hub is the control plane by design | default-deny capabilities, local roots, kill switch, local audit | — | ☐ not signed |
| AR-4 | The owner approves an attacker's pairing request without comparing fingerprints | human step | window gating, typed code, fingerprint tick, step-up, one device per window | — | ☐ not signed |
| AR-5 | Takeover settle window: a not-yet-demoted desktop keystroke can land for up to one 500 ms drain tick plus a re-read | the desktop learns of a take through doc events | measured p95 (S10), target 1 s or less, recorded as the verified bound | immediate wake on control doc events | ☐ not signed |
| AR-6 | `hc connect` autostarts the session's core when the desktop is not running | 0.1.22 has no connect-existing option | same user, same session; documented | upstream request | ☐ not signed |

## Deployment security

- New public routes are off by default: `REA_HUB_CONNECTORS=0` in the compose files, plus the
  owner toggle, plus (for pairing) an open window.
- `REA_GW_TRUSTED_PROXIES` lists only the real proxy peers; empty means trust none.
- Accepted deployment risk (S18; proposed as AR-7, not yet in the table above): when the trusted
  peer is a proxy on the Hub's own host reaching the published `127.0.0.1` port (cloudflared on
  the CasaOS tile: `172.31.92.1/32`; the self-host Caddy subnet), every local account and
  host-network container on that host connects from the same address and can choose its reported
  address with the client-address header. That bypasses the per-address sign-in limit (the
  global 30 failures per 10 minutes still applies) and sets the address in Sessions and the
  audit log. TM-30 does not cover it (it is about same-user processes on a desktop). Mitigation:
  a single-person host; on a shared host leave `REA_GW_TRUSTED_PROXIES` empty
  ([MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#new-settings)).
- If Cloudflare Access fronts the hostname, the connector needs a service token (`access set`) or
  a path rule. That is a live change and needs the person's authorization.
- `data/hub.key` is 0600, lives in the existing data volume, and is part of backups. Treat
  backups as sensitive. `GET /api/v2/export` excludes it.
- `REA_GW_LOG_SETUP_TOKEN=0` after the owner exists; changing the live tile needs the person.
- Container hardening is unchanged: non-root, read-only rootfs, `cap_drop: ALL`,
  `no-new-privileges`, 2 CPU / 2 GB, 127.0.0.1 publish, no Docker socket, no host home or core
  socket. No new ports or sidecars.
- The v2 migration writes an automatic backup first; rollback is restore plus the `-prev` image.
  Live volumes are never migrated without explicit authorization and a verified backup.

## Dependencies and cryptography

| Item | Rule |
|---|---|
| Ed25519 | `ed25519-dalek`, latest stable non-rc release, pinned in each lockfile |
| TLS (connector only) | rustls ≥ 0.23.46 (ring provider), rustls-webpki ≥ 0.103.17, rustls-platform-verifier or a user CA file |
| Keystores | oo7 0.6 (Linux), windows-sys 0.61 Credential Manager (Windows) |
| Audits | blocking `cargo audit` on `gateway/Cargo.lock`, `connector/Cargo.lock` and `protocol/rea-protocol/Cargo.lock` |
| Desktop binary | gains no TLS, Hub client, credential code or Ed25519; its `Cargo.lock` is unchanged by M08 |

## Logging rules

Never logged or audited anywhere (Hub audit, `connector.log`, `audit.jsonl`, `status.json`):
passwords, pairing codes, keys and seeds, tokens, document bodies, input bytes, file contents, task
text. Audit rows carry ids, kinds, results and counts only.
