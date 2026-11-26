# M08 open items (lead tracking)

Updated 2026-11-26 after S4, S5, S6 and S9. Each item names the slice that takes it.

| # | Item | Owner |
|---|---|---|
| 1 | Protocol review PR-09, PR-10, PR-35, PR-36, PR-37, PR-38 (edits.rs / herdr_app.rs: tab.move side effects, removal steps, floating-block placement, terminals inside unknown tab fields, side-effect space removal mode, tab-root rules) | S8 |
| 2 | `pairing.rs`: move `expire_requests` (an UPDATE) out of `Pairing::pending()`, which the sync snapshot calls | S7 |
| 3 | Hub-signed pairing approval/denial (S6R-11): unsigned 410/deny only stops polling today | S7 |
| 4 | `/api/v2/connector` answers 501: link actor, routing, streams, revocation, `Devices.online` | S7 |
| 5 | backup.sh/restore.sh carry `hub.key` (gateway writes `<backup>.hub.key` 0600 next to the DB copy) | S18 |
| 6 | Production compose/Caddy: `REA_GW_TRUSTED_PROXIES`, `REA_GW_CLIENT_IP_HEADER=cf-connecting-ip` behind cloudflared, Caddy `header_up -Cf-Connecting-Ip -True-Client-Ip`, `.env.example`, `REA_HUB_CONNECTORS` stays 0, `REA_GW_LOG_SETUP_TOKEN=0` after setup | S18 (live change needs the person's OK) |
| 7 | Docs reconciliation: DESKTOP-CONNECTOR.md (close table, exit codes, stdin secret, statuses), SYNC-PROTOCOL.md, contract-amendments.md into the design docs | S19 |
| 8 | Pairing through Cloudflare Access (connector sends no Access headers on probe/pair) | S15/S18 decision |
| 9 | Hub-SSH: no end-to-end SSH fixture run yet for the new fallback and re-read paths | S13 |
| 10 | Windows: connector CredMan/autostart/detach and desktop spawn flags only read, not compiled | S17 |
| 11 | Gate-15 live checks: desktop in-place promotion RESIZE and settle time in a real GUI sandbox | S10 |
