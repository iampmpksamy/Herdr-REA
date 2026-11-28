# Milestone 07 release status

**Not released.** v0.7.0 requires the M06 release (PR #1 merged, v0.6.0 tagged) and green remote
CI on this branch (gates in [MILESTONE-07-PLAN.md](MILESTONE-07-PLAN.md)).

Candidate contents when released:

| Deliverable | Source | Status |
|---|---|---|
| Gateway binary `herdr-rea-gateway` 0.7.0 | `gateway/` | built and tested locally |
| Web app (static files) | `web/` | built and tested locally |
| Container image `herdr-rea-gateway:0.7.0-uid<REA_UID>` (default uid 10001) | `deployment/self-host/Dockerfile` | built locally (315 MB); not pushed to any registry |
| Compose deployment | `deployment/self-host/` | tested locally |
| Desktop 0.7.0 | unchanged from 0.6.0 except the Linux font weights | version still 0.6.0 |

Release notes draft: *Herdr REA in the browser.* A self-hosted gateway (private by default) gives
an installable web app with your terminals and coding agents: sign-in with a one-time setup,
real terminals that keep running when the page closes, SSH machines, Files and Git changes,
agent status, phone and tablet layouts. Deployed with Docker Compose; HTTPS through your own proxy,
Tailscale or Cloudflare Tunnel. Unsigned; no hosted service.
