# Self-hosting the Herdr REA web gateway

Private by default: the gateway listens on 127.0.0.1. Nothing here configures your firewall,
DNS, router, tunnel or another host for you.

## Three ways terminals can live — choose deliberately

| Model | What runs where | When |
|---|---|---|
| **1. Container-owned** (the Compose setup) | Gateway, web app and a private herdr-core in one container. Terminals run **inside the container** as user `rea`, in the `/workspace` volume. | A separate, contained workspace reachable from browsers. It does **not** see the host's terminals, home or official Herdr. |
| **2. Host core** | Run `herdr-rea-gateway` directly on your computer as your user, with `REA_GW_HC` pointing at Herdr REA's bundled `hc` (e.g. `/opt/herdr-rea/core/hc`) and `REA_GW_CORE_SESSION=herdr-rea` to share the desktop app's terminals. | Browser access to the same terminals the desktop shows. The gateway then acts as you. |
| **3. Remote machines** | Either model above, adding machines in Settings → Machines; their terminals run there under herdr-core over OpenSSH. | Servers you already reach with `ssh`. |

A container never gets the host's terminals unless you deliberately run model 2. The Compose
file mounts no Docker socket, no host home and no host core socket.

## Model 1: Docker Compose (localhost)

```sh
cd deployment/self-host
cp .env.example .env          # review it
./install.sh                  # builds, starts, prints the one-time setup token
```

Open http://127.0.0.1:8787, enter the setup token, create the owner. `./healthcheck.sh` checks
health and core readiness. The container runs non-root with a read-only root filesystem, no
capabilities, `no-new-privileges`, and pid/memory/CPU limits. Volumes: `data` (gateway.db),
`home` (the terminals' home), `workspace` (the only Files/Git folder; or a host folder via
`REA_WORKSPACE`, then readable and writable by `REA_UID`).

## HTTPS on a private LAN (Caddy profile)

1. In `.env`: `REA_LAN_IP=<this machine's LAN address>`, `REA_HOSTNAME=rea.lan`,
   `REA_GW_ORIGINS=https://rea.lan`, `REA_GW_COOKIE_SECURE=1`.
2. Make `rea.lan` resolve to that address on your devices (your router's DNS or hosts files).
3. `docker compose --profile https up -d`. Caddy uses its own local CA (`tls internal`): install
   its root certificate on your devices (`docker compose cp https:/data/caddy/pki/authorities/local/root.crt .`).

## Tailscale

Keep the gateway on 127.0.0.1 and run `tailscale serve --bg 8787` on the host (your tailnet only,
HTTPS by Tailscale). Set `REA_GW_ORIGINS=https://<machine>.<tailnet>.ts.net` and
`REA_GW_COOKIE_SECURE=1`. Do not use Funnel (that is public).

## Cloudflare Tunnel

Only behind Cloudflare Access (an identity policy) **and** the gateway's own login. Point the
tunnel at `http://127.0.0.1:8787`, set `REA_GW_ORIGINS=https://<your hostname>` and
`REA_GW_COOKIE_SECURE=1`. Never publish the gateway without both layers.

## Backup and restore

```sh
./backup.sh --workspace                          # backups/<UTC time>/ : gateway.db, workspace.tar.gz, SHA256SUMS (0600)
./restore.sh backups/<UTC time> --workspace       # checks sums, stops, restores, starts
```

Backups of `gateway.db` are consistent online copies (SQLite backup API). Restoring restarts the
container: programs running inside it end (nothing is re-run); the owner account and sessions come
back. Tested: backup → database loss (setup screen) → restore → owner signs in, workspace back.

## Upgrades and migrations

Rebuild with `docker compose up -d --build`. The database schema is versioned (`user_version`); a
gateway refuses a database from a newer version instead of changing it. Back up first.
