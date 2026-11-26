# Device pairing, rotation and revocation (M08)

**Status: design (M08, not yet implemented).** Decisions: ADR-13 and ADR-14 in
[ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md). Connector side:
[DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md). Handshake frames:
[SYNC-PROTOCOL.md](SYNC-PROTOCOL.md#rea-connectorv1). Threats: [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md).

Notation: payloads use single quotes for readability; the wire carries standard JSON. Times are
Unix milliseconds. `b64u` is base64url without padding. `fpr(k)` is the first 8 bytes of
SHA-256(k) as 4 uppercase hex groups, for example `7F3A-91C2-0BD4-55E1`. Signed strings are the
listed parts joined with `\n`; signatures are Ed25519, encoded b64u.

Only desktops and servers that run `herdr-rea-connector` pair. Browsers never pair: they keep the
M07 cookie sessions, listed under My devices > Browser sessions through `/api/v1/sessions`.

## Preconditions

| Condition | Set by |
|---|---|
| An owner exists | M07 setup |
| `REA_HUB_CONNECTORS=1` in the Hub's environment (default 0) | the person, in the compose file |
| Hub > Settings > Ecosystem > Security > "Allow desktop connections" on: `PUT /api/v2/settings/ecosystem {connectors_enabled:true}` | the owner, step-up required, audited `connectors_enabled` |

Otherwise `POST /api/v2/pairing/requests`, `POST /api/v2/pairing/requests/{id}/poll`,
`POST /api/v2/device/self/revoke` and `GET /api/v2/connector` all answer 404.

## Identities

| Id | Format |
|---|---|
| Crockford base32 alphabet (lowercase) | `0123456789abcdefghjkmnpqrstvwxyz`; each 26-character id is 128 random bits |
| Hub | `hb_` + 26 |
| Device | `dv_` + 26 |
| Machine | `mc_` + 26 |
| Pairing window | `pw_` + 26 |
| Pairing request | `pr_` + 26 |
| Connector session | `cs_` + 26 |
| Pairing code | 10 Crockford base32 characters (50 bits), shown as 5-5, for example `K7QP2-M9XRD` |

## Sequence

```
 Owner browser          Hub                                  Desktop mod             Connector CLI / daemon
 (Settings > Devices)                                        (Settings > Ecosystem)
   │ POST /api/v2/auth/reauth {password}                        │                        │
   │──────────────────────►│ reauth_until = now + 10 min        │                        │
   │ POST /api/v2/pairing/windows                               │                        │
   │──────────────────────►│ window pw_…, 10-minute expiry      │                        │
   │◄──────────────────────│ code K7QP2-M9XRD (SHA-256 stored)  │                        │
   │ owner types the code on the desktop ─────────────────────►│ exec probe --json      │
   │                       │◄────────────── GET /api/v2/hub ────────────────────────────│ TLS verified
   │                       │                                    │ exec pair --code …     │
   │                       │                                    │───────────────────────►│ new Ed25519 key,
   │                       │                                    │                        │ seed → store 'pending'
   │                       │◄── POST /api/v2/pairing/requests {code, pubkey, nonce, ts, …, sig}
   │                       │ checks; request 'pending'          │                        │
   │                       │── 201 {request_id, fingerprint, expires_at, hub_id, hub_pubkey} ─►│
   │◄─ rea-sync.v1 'pairing' event: name, OS, versions,         │◄─ {request_id,         │ pairing.json,
   │   core id, key store, IP, age, fingerprint                 │    fingerprint}        │ status.json,
   │                       │                                    │ shows fingerprint      │ ensure-running
   │ compare fingerprints on both screens, tick "matches"       │ and countdown          │
   │ POST /api/v2/pairing/requests/{id}/approve {fingerprint_confirmed:true}            │
   │──────────────────────►│ one transaction: devices + machines│                        │
   │                       │ + machine_cores; request 'approved'│                        │
   │                       │◄── POST /api/v2/pairing/requests/{id}/poll {ts, sig}  (every 3 s, daemon)
   │                       │── 200 {state:'approved', device_id, machine_id, scopes, expires_at} ─►│
   │                       │ request 'claimed' (final)          │                        │ 'pending' → 'current';
   │                       │                                    │                        │ device.json; policy.json
   │                       │◄══ WSS /api/v2/connector: challenge, proof, welcome, hello, snapshot ═│
   │◄─ device online; machine 'Pending review'                  │◄─ status.json 'online' │
```

## 0. Hub identity

Created once by migration v2.

- `data/hub.key`: a 32-byte Ed25519 seed, mode 0600.
- `hub` table row: `hub_id`; `name` from `REA_HUB_NAME`, default the hostname; `pubkey`.
- `GET /api/v2/hub` is public and always available, even when connectors are disabled:

| Field | Value |
|---|---|
| `hub_id` | `hb_` + 26 |
| `name` | Hub display name |
| `version` | Hub version |
| `hub_pubkey` | b64u Ed25519 public key |
| `hub_fpr` | `fpr(hub_pubkey)` |
| `protocols` | `['rea-connector.v1','rea-sync.v1','rea-terminal.v2']` |
| `connectors_enabled` | bool |
| `pairing_open` | bool |
| `server_time_ms` | Hub time |

## 1. Open a window (Hub, owner)

- Settings > My devices > "Pair a computer".
- Step-up: `POST /api/v2/auth/reauth {password}`. Sets `sessions.reauth_until = now + 10 min`;
  rate-limited like login.
- `POST /api/v2/pairing/windows` (cookie, exact Origin, `x-csrf-token`, step-up) returns
  `{window_id:'pw_'+26, code:'K7QP2-M9XRD', expires_at: now + 600000}`.
- Only SHA-256 of the normalized code is stored. Normalizing: upper-case, remove `-`, map `I`
  and `L` to `1`, map `O` to `0`.
- Opening a window closes any older one.
- The page subscribes to the `pairing` topic on `rea-sync.v1`.
- `DELETE /api/v2/pairing/windows/current` closes it early.

## 2. Probe (desktop)

- Settings > Ecosystem > Server connection: the user enters the Hub URL and presses "Test
  connection".
- The mod runs `exec('herdr-rea-connector', ['probe','--hub',url,'--json'], {timeout:15000})`,
  optionally with `--ca-file <pem>` for a LAN Caddy CA.
- The connector calls `GET <url>/api/v2/hub` with rustls and the platform verifier, or with the
  CA file. Verification is never skipped. Plain http is accepted only for `127.0.0.1`, `::1` or
  `localhost` together with `--allow-insecure-loopback` (test sandboxes only).
- Output: `{ok, hub:{hub_id, name, version, hub_fpr, protocols, connectors_enabled,
  pairing_open}, tls:{verified, issuer, subject, not_after, spki_sha256}, compatible:bool,
  error?}`.
- The mod shows the server identity, the certificate and compatibility. The Hub page shows the
  same `hub_fpr`, so the two can be compared.

## 3. Request (desktop)

The user types the code and a device name. The mod runs
`exec('herdr-rea-connector', ['pair','--hub',url,'--code',code,'--name',name,'--json'], {timeout:15000})`,
optionally with `--ca-file` and `--key-store file`. The CLI:

1. Reads the local core's `hello` through `hc connect` with `HC_SESSION`. It refuses a core with
   generation other than 1, a version below 0.1.22, or a missing required method.
2. Generates an Ed25519 key and stores the seed in the OS store under account
   `<hub_id>/<home_tag>/pending`. `home_tag` is the first 16 hex characters of SHA-256 of the
   canonical app home path.

   | OS | Store entry |
   |---|---|
   | Windows | Credential Manager generic credential, TargetName `herdr-rea-connector/<hub_id>/<home_tag>/pending` |
   | Linux | Secret Service item labelled `Herdr REA device key`, attributes `{application:'herdr-rea-connector', hub_id, home_tag, slot:'pending'}` |

   With no store available it aborts with `no_secure_store`, unless `--key-store file` was given.
3. Sends `POST /api/v2/pairing/requests`:

   | Field | Value |
   |---|---|
   | `code` | the typed code |
   | `pubkey` | b64u device public key |
   | `nonce` | b64u of 32 random bytes |
   | `ts` | now |
   | `name` | 64 characters or fewer |
   | `kind` | `'desktop'` or `'server'` |
   | `os`, `arch`, `app_version`, `connector_version` | |
   | `key_store` | `'credman'`, `'secret-service'` or `'file'` |
   | `core` | `{id, name, version}` |
   | `sig` | Ed25519(device key, `rea-pair.v1` \n hub_id \n hex(SHA-256(normalized code)) \n nonce \n ts \n pubkey) |

4. The Hub checks:
   - connectors are enabled and a window is open and unexpired;
   - the code hash matches the window (hash comparison);
   - `|ts - now|` is 120 s or less;
   - the nonce is unseen (UNIQUE column);
   - the signature is valid;
   - `pubkey` is not already a device key;
   - the body is 4 KiB or less;
   - per trusted client IP at most 5 requests per 10 min; globally at most 10 per hour.

   A wrong code counts as a failure; 5 failures close the window. The Hub stores
   `pairing_requests` (state `pending`, expires now + 600000) and answers
   `201 {request_id:'pr_'+26, fingerprint:fpr(pubkey), expires_at, hub_id, hub_pubkey}`.
5. The CLI writes `connector/pairing.json`
   `{v:1, hub_url, hub_id, hub_pubkey, hub_name, request_id, fingerprint, expires_at, ca_file?, key_store}`
   (no secrets) and `status.json {state:'pairing_pending', fingerprint, expires_at}`, runs
   `ensure-running`, prints `{request_id, fingerprint, expires_at}` and exits 0.

The mod shows "Approve this computer on the Hub. Fingerprint 7F3A-91C2-0BD4-55E1" with a
countdown, then watches `status.json`.

## 4. Approve (Hub, owner)

- The open window page shows each pending request live: name, kind, OS/arch, app, connector and
  core versions, core id (short), key store, source IP, age and fingerprint.
- Approve stays disabled until the owner ticks "The fingerprint matches the one shown on the
  computer". It needs step-up of 10 minutes or less, CSRF and the exact Origin.
- `POST /api/v2/pairing/requests/{id}/approve {fingerprint_confirmed:true, name?}` runs in one
  transaction:
  - creates `devices` (kind, pubkey, pubkey_fpr, key_store, scopes `'["connector"]'`,
    approved_by_session, expires = approved + 90 days);
  - creates or links `machines` (role `desktop` or `server`, route `connector`, owner_device,
    core_id, reviewed 0) plus `machine_cores`;
  - if the `core_id` is already bound to another live device's machine, the request becomes
    `denied` with reason `identity_conflict`; nothing is created and the page explains why;
  - moves the request to `approved` with `device_id` and `machine_id`; audit
    `pairing_approved`.
- Deny: `POST /api/v2/pairing/requests/{id}/deny` moves it to `denied` (audited).
- Approving consumes the window. Each window allows exactly one approved device.

## 5. Collect (connector daemon)

The daemon in state `pairing_pending` sends `POST /api/v2/pairing/requests/{id}/poll` every 3 s
with `{ts, sig}`, sig = Ed25519(device key, `rea-pair-poll.v1` \n hub_id \n request_id \n ts).

| Answer | Connector action |
|---|---|
| `200 {state:'pending'}` | keep polling |
| `200 {state:'approved', device_id, machine_id, scopes, expires_at}` | the request moves to `claimed` (final); move the keystore item from `pending` to `current`; write `device.json`; delete `pairing.json` |
| `410 {state:'denied'\|'expired'\|'claimed'}` | delete the pending key and `pairing.json`; `status.json` state `denied` or `expired` |
| `401` | bad signature |

`device.json`: `{v:1, hub_url, hub_id, hub_pubkey, hub_name, device_id, machine_id, ca_file?, key_store, paired_at}`.
It holds no secret.

## 6. Local consent

On approval the connector writes `policy.json` only if it does not exist yet. The Hub never sets
it.

```json
{"v":1, "remote_access":true,
 "capabilities":{"view":true, "layout_edit":true, "control":false, "start":false,
                 "end":false, "files":false, "git":false, "agent_answer":false},
 "roots":[], "start_roots":[],
 "sync":{"prefs":false, "theme":false, "fonts":false, "terminal":false},
 "autostart":false}
```

The Ecosystem > Security page shows this policy with an explanation before the first remote
session. The user changes it with `herdr-rea-connector policy set <key>=<value>`.

## 7. First connection

- The daemon runs the mutual authentication, then `hello` and the snapshot
  ([SYNC-PROTOCOL.md](SYNC-PROTOCOL.md#rea-connectorv1)). `status.json` moves to `online`.
- The Hub shows the device in My devices as online and the machine in Machines as "Pending
  review". Brief L: the owner confirms the migration preview before its spaces join Home and
  Spaces ([MACHINE-REGISTRY.md](MACHINE-REGISTRY.md#migration-review)).
- If the user ticks "Keep remote access after sign-in", `autostart enable` writes:
  - `~/.config/systemd/user/herdr-rea-connector.service`
    (`ExecStart=<path> run --home <app home> --session <session>`), or
    `~/.config/autostart/herdr-rea-connector.desktop` when systemd user services are absent;
  - on Windows, `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `HerdrREAConnector`.

### Mutual authentication (summary)

| Step | Message | Signed string (joined with `\n`) | Checks |
|---|---|---|---|
| 1 Hub → connector | `auth.challenge {v:1, hub_id, hub_nonce, ts, hub_sig}` | `rea-connector.v1/challenge`, hub_id, hub_nonce, ts | connector: hub_id and hub_sig against the pinned `device.json` hub_pubkey; `\|ts - now\|` ≤ 120 s. Mismatch: close 4401, status `auth_required` with error `server_identity_changed`, send nothing more |
| 2 connector → Hub | `auth.proof {device_id, device_nonce, ts, sig}` | `rea-connector.v1/proof`, hub_id, hub_nonce, device_id, device_nonce, ts | Hub: device exists, not revoked, not expired; sig verifies with `pubkey`, or `prev_pubkey` before `prev_valid_until`; hub_nonce issued on this socket ≤ 60 s ago, used once; `\|ts - now\|` ≤ 120 s. Failure: 4401 `bad_signature`, `unknown_device` or `credential_expired`; 4403 if revoked |
| 3 Hub → connector | `welcome {session_id, machine_id, hub_epoch, server_time_ms, heartbeat_ms, limits, hub_sig2}` | `rea-connector.v1/welcome`, hub_id, device_nonce, session_id, machine_id | connector: hub_sig2 binds the live Hub to its own nonce; `clock_offset = server_time_ms - now` |

## 8. Rotation

Two-phase. Automatic every 30 days, or "Rotate key".

1. The connector generates key N and stores it in slot `next`.
2. It sends `{t:'device.rotate', new_pubkey, ts, sig_old, sig_new}`. Both signatures are over
   `rea-rotate.v1` \n hub_id \n device_id \n new_pubkey \n ts, with the old and the new key.
3. The Hub sets `pubkey = N`, `prev_pubkey = old`, `prev_valid_until = now + 24 h`,
   `expires = now + 90 days`, then replies `{t:'rotate.ack'}`.
4. The connector promotes `next` to `current`, deletes the old key and sends `{t:'rotate.done'}`.
   The Hub then clears `prev_pubkey`.

After a crash between steps, the connector tries `next` first, then `current`. The Hub accepts
either until `prev_valid_until`.

## 9. Expiry

A credential that is not rotated expires after 90 days. The link closes with 4401
`{reason:'credential_expired'}`, `status.json` moves to `auth_required`, and the desktop shows
"Pair again".

## 10. Revocation

```
 Hub UI: POST /api/v2/devices/{id}/revoke (step-up)    or    desktop: herdr-rea-connector forget
        │                                                      │ POST /api/v2/device/self/revoke
        │                                                      │ {device_id, ts, sig}, best effort
        ▼                                                      ▼
 Hub: devices.revoked, revoked_reason; machine state 'revoked'; audit device_revoked
        │ {t:'revoked'} on the live link, then close 4403; cancel in-flight ops
        │ relayed browser streams ◄── {type:'lost', reason:'machine_revoked'}
        ▼
 Connector, in this order:
   1. CLOSE frame for every core stream (detach only, never terminal.kill)
   2. remove the remote rea.control entries it wrote, in one CAS write
   3. delete its keystore items and device.json
   4. status.json 'revoked'
   5. remove autostart; exit; never reconnect
 Core: terminals keep running (pid and created_ms unchanged). Standalone desktop work unaffected.
 A later connect with the old key gets 4403.
```

Self-revoke signature: Ed25519(device key, `rea-self-revoke.v1` \n hub_id \n device_id \n ts).

## 11. Future mobile (reserved, not built in M08)

- The same request and poll API with `kind: 'mobile'`.
- A QR code may carry only `{hub_url, window code}`. The code is not a credential, because
  fingerprint approval is still required.
- Long-lived credentials never appear in QR codes or URLs.

## Signed strings

| Purpose | Parts, joined with `\n` | Signer |
|---|---|---|
| Pairing request | `rea-pair.v1`, hub_id, hex(SHA-256(normalized code)), nonce, ts, pubkey | new device key |
| Pairing poll | `rea-pair-poll.v1`, hub_id, request_id, ts | device key |
| Challenge | `rea-connector.v1/challenge`, hub_id, hub_nonce, ts | Hub key |
| Proof | `rea-connector.v1/proof`, hub_id, hub_nonce, device_id, device_nonce, ts | device key |
| Welcome | `rea-connector.v1/welcome`, hub_id, device_nonce, session_id, machine_id | Hub key |
| Rotation | `rea-rotate.v1`, hub_id, device_id, new_pubkey, ts | old key and new key |
| Self-revoke | `rea-self-revoke.v1`, hub_id, device_id, ts | device key |

The exact strings and sign/verify helpers live in `rea_protocol::auth` (feature `crypto`), with
signature test vectors (S3).

## Connector states shown to the user

| `status.json` state | Meaning | Next step |
|---|---|---|
| `local` | not paired | pair |
| `pairing_pending` | waiting for the owner | approve on the Hub |
| `connecting` | dialing | — |
| `online` | authenticated, snapshot sent | — |
| `offline` | link down, backing off | — |
| `disabled` | `remote_access` false | enable |
| `revoked` | revoked | pair again |
| `auth_required` | 4401 three times, expired credential, or Hub key changed | pair again |
| `server_disabled` | 4404: connectors off on the Hub | owner enables; retried every 5 min |
| `identity_conflict` | 4409 | owner rebinds or resolves |
| `update_needed` | 4426 | update the app |
| `denied`, `expired` | pairing request ended | pair again |
| `error` | other | see diagnostics |
