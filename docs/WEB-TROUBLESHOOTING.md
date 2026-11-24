# Web gateway — troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| "Request from an origin this gateway does not serve" | The address in the browser is not in `REA_GW_ORIGINS` (exact match, scheme and port included) | Add it, e.g. `https://rea.lan`, and restart |
| Signed in, but every action says "Missing or wrong CSRF token" | Page from an old session after a gateway restart with a new database | Reload the page |
| Sign-in keeps failing with "Too many failed sign-ins" | 5 failures in 10 minutes from this address | Wait ten minutes, or restart the gateway |
| Cookie not kept on `http://` from another device | `REA_GW_COOKIE_SECURE=1` needs HTTPS | Use HTTPS (Caddy/Tailscale) — or `0` only on `http://127.0.0.1` |
| "herdr-core is not reachable" | `REA_GW_HC` wrong, or the core cannot start | `herdr-rea-gateway` log; run `$REA_GW_HC --version` as the gateway's user |
| An agent shows "not installed" although it works in your terminal | The agent's PATH is set in a profile the machine's login+interactive shell does not read | Put it in `~/.profile` / `~/.bashrc` on that machine |
| Agent shows **Needs you** | It asks to trust a folder or to sign in | Answer it in its terminal; the gateway never answers for you |
| Terminal says "Watching only" | Another browser controls it | "Take control", or close the other tab |
| Terminal says "The program ended (herdr-core was stopped…)" | The core restarted (reboot, container restart, `hc server stop`) | Open the terminal again: a fresh shell is there; nothing was re-run |
| "Reconnecting…" and typing is not sent | The network or gateway dropped | Wait; type again once it is back (nothing typed meanwhile is sent later) |
| Adding a machine: "Host key verification failed" | Unknown or changed SSH host key | Verify the fingerprint with the machine's owner, then `ssh` once on the gateway's computer |
| Files panel: "refused: … linked folder outside the workspace" | The path goes through a symlink out of the configured root | Expected; add that folder as its own root if you mean it |
| Container unhealthy | Check `docker compose logs gateway` | |
