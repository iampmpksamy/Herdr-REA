# Self-hosting the OpTermix web gateway (the Hub)

Private by default: the gateway listens on 127.0.0.1. Nothing here configures your firewall,
DNS, router, tunnel or another host for you. From 0.8.0 the gateway is the M08 Hub; upgrading an
0.7.0 installation migrates its database: follow [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md).
From 0.9.0 the image is `optermix-hub` (program `/opt/optermix/optermix-hub`); upgrading a 0.8.0
installation changes no data, but use `install.sh`, never a plain `docker compose up`
([MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#hub-self-hosted-compose)).

The settings keep the prefix `REA_` (and the desktop's `HERDR_`): "REA" is the internal name,
kept for compatibility so that an existing `.env` keeps working. The Compose project default
`REA_PROJECT=herdr-rea` is kept for the same reason (volume names). <!-- name-check: keep (the kept self-host project name) -->

## Three ways terminals can live — choose deliberately

| Model | What runs where | When |
|---|---|---|
| **1. Container-owned** (the Compose setup) | Gateway, web app and a private herdr-core in one container. Terminals run **inside the container** as user `rea`, in the `/workspace` volume. | A separate, contained workspace reachable from browsers. It does **not** see the host's terminals, home or official Herdr. |
| **2. Host core** | Run `optermix-hub` directly on your computer as your user, with `REA_GW_HC` pointing at OpTermix's bundled `hc` (e.g. `/opt/optermix/core/hc`) and `REA_GW_CORE_SESSION=herdr-rea` to share the desktop app's terminals. | Browser access to the same terminals the desktop shows. The gateway then acts as you. |
| **3. Remote machines** | Either model above, adding machines in Settings → Machines; their terminals run there under herdr-core over OpenSSH. | Servers you already reach with `ssh`. |

A container never gets the host's terminals unless you deliberately run model 2. The Compose
file mounts no Docker socket, no host home and no host core socket.

## Model 1: Docker Compose (localhost)

```sh
cd deployment/self-host
cp .env.example .env          # review it (REA_PROJECT is required; see below)
./install.sh                  # builds, starts, prints the one-time setup token
```

**Project name.** `REA_PROJECT` in `.env` names the Compose project (containers, volumes,
network) and is required. On a host that also runs the CasaOS app, choose another name than
`herdr-rea` before the first start: that app's project is `herdr-rea` too. `install.sh`, <!-- name-check: keep (the kept CasaOS project name) -->
`backup.sh` and `restore.sh` refuse a gateway container created from another folder, but a plain
`docker compose` command run here acts on whatever project has that name, and would stop, replace
or remove the app's container. Prefer the scripts: `./install.sh` applies `.env` changes too, and
`./install.sh --no-build` does so without building.

Open http://127.0.0.1:8787, enter the setup token, create the owner. `./healthcheck.sh` checks
health and core readiness. The container runs non-root with a read-only root filesystem, no
capabilities, `no-new-privileges`, and pid/memory/CPU limits. Volumes: `data` (gateway.db,
`hub.key` — the Hub's identity key, sensitive — and `backups/`, the automatic pre-migration
copies), `home` (the terminals' home), `workspace` (the only Files/Git folder; or a host folder via
`REA_WORKSPACE`, then readable and writable by `REA_UID`). The image is tagged
`optermix-hub:<REA_VERSION>-uid<REA_UID>`; an upgrade builds a new tag and leaves the old one
for a rollback. `install.sh` builds only when `REA_VERSION` is this tree's version
(`gateway/Cargo.toml`, or that version plus a `-suffix`) and never rebuilds an existing tag that it
did not build from this version (such as the 0.7.0 image an upgrade leaves behind); `install.sh
--no-build` starts an existing image without building.

Desktop connections (the M08 connector and pairing) are off: `REA_HUB_CONNECTORS=0`, and the
device routes (the connector socket, pairing requests and polls, self-revoke) answer 404.
`GET /api/v2/hub` is always public, and the owner's pairing routes need the owner's sign-in.
`REA_HUB_CONNECTORS=1` only lets the owner turn them on in Settings
([DEVICE-PAIRING.md](DEVICE-PAIRING.md)).

Phones and tablets (the OpTermix Android app, 0.10.0 and later; [ANDROID-APP.md](ANDROID-APP.md))
are off as well: `REA_HUB_MOBILE=0`. `REA_HUB_MOBILE=1` only lets the owner turn them on in
Settings › Server connection ("Allow phones and tablets"); a phone pairs with the same pairing
window and fingerprint check as a desktop, and is listed and revoked under My devices.

## HTTPS on a private LAN (Caddy profile)

1. In `.env`: `REA_LAN_IP=<this machine's LAN address>`, `REA_HOSTNAME=rea.lan`,
   `REA_GW_ORIGINS=https://rea.lan`, `REA_GW_COOKIE_SECURE=1` (another port than 443:
   `REA_HTTPS_PORT=<port>` and `REA_GW_ORIGINS=https://rea.lan:<port>`).
2. Make `rea.lan` resolve to that address on your devices (your router's DNS or hosts files).
3. `COMPOSE_PROFILES=https` in `.env`, then `./install.sh` (it starts Caddy too). Caddy uses its
   own local CA (`tls internal`): install its root certificate on your devices
   (`docker compose cp https:/data/caddy/pki/authorities/local/root.crt .`; plain `docker
   compose`: only with this deployment's own `REA_PROJECT`, see above).
4. Client addresses: set `REA_GW_TRUSTED_PROXIES` to this deployment's network subnet, which
   `./install.sh` prints (network `<REA_PROJECT>_default`; never another project's, such as the
   CasaOS app's `herdr-rea_default`). By hand, from this folder:
   `docker network inspect "$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.NetworkID}}{{end}}' "$(docker compose ps -q gateway)")" -f '{{range .IPAM.Config}}{{.Subnet}} {{end}}'`.
   Keep `REA_GW_CLIENT_IP_HEADER=x-forwarded-for`, then `./install.sh --no-build`. Without it
   every browser has Caddy's address, and five failed sign-ins from anyone lock everyone out for
   ten minutes. Caddy replaces `X-Forwarded-For` with the address it sees and drops
   `Cf-Connecting-Ip`/`True-Client-Ip`, so a browser cannot choose its own address. Programs on
   this host using the published 127.0.0.1 port come from that network's gateway address and are
   trusted too: any local account or host-network container can then choose its reported address
   (accepted risk; only the global sign-in limit still applies to them, see
   [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#new-settings)).

## Tailscale

Keep the gateway on 127.0.0.1 and run `tailscale serve --bg 8787` on the host (your tailnet only,
HTTPS by Tailscale). Set `REA_GW_ORIGINS=https://<machine>.<tailnet>.ts.net` and
`REA_GW_COOKIE_SECURE=1`. Do not use Funnel (that is public).

## Cloudflare Tunnel

Only behind Cloudflare Access (an identity policy) **and** the gateway's own login. Point the
tunnel at `http://127.0.0.1:8787`, set `REA_GW_ORIGINS=https://<your hostname>` and
`REA_GW_COOKIE_SECURE=1`. Never publish the gateway without both layers.

cloudflared reaches the published port through docker-proxy, so the gateway sees every request
from this deployment's network gateway address. Trust exactly that address and Cloudflare's
header: `REA_GW_TRUSTED_PROXIES=<gateway>/32`, with the address `./install.sh` prints (by hand,
from this folder: `docker inspect -f '{{range .NetworkSettings.Networks}}{{.Gateway}} {{end}}' "$(docker compose ps -q gateway)"`;
never another project's network such as the CasaOS app's `herdr-rea_default`), and
`REA_GW_CLIENT_IP_HEADER=cf-connecting-ip`, then `./install.sh --no-build`. A network created
without a fixed subnet can get another address when it is re-created: pin it (`networks:` with
`ipam`, as `deployment/casaos/docker-compose.yml` does) or check the value after each
re-creation.

Accepted risk: every local account and host-network container on this host that can reach
`127.0.0.1:<REA_PORT>` arrives from that same address and can choose its reported address with
`CF-Connecting-IP`, avoiding the per-address sign-in limit and setting the address shown in
Sessions and the audit log; only the global sign-in limit (30 failures per 10 minutes) still
applies to them. On a host shared with other people, leave `REA_GW_TRUSTED_PROXIES` empty instead
([MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#new-settings)).

Desktop connections through Access need a decision first: the recommended way is a Cloudflare
Access service token for the connector (`optermix-connector access set`) next to the person's
identity policy, never a bypass of the owner's routes
([MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#pairing-through-cloudflare-access)).

## Backup and restore

```sh
./backup.sh --workspace                          # backups/<UTC time>/ : gateway.db, hub.key, workspace.tar.gz, INFO, SHA256SUMS (0600, folder 0700)
./restore.sh backups/<UTC time> --workspace       # checks sums, stops, restores gateway.db and hub.key, starts
./restore.sh backups/<UTC time> --no-start        # the same, gateway left stopped (rollback to another image)
```

Backups of `gateway.db` are consistent online copies (SQLite backup API); `hub.key` comes with
them from 0.8.0 on (the gateway's `backup` command writes it beside the copy). While it runs,
`backup.sh` puts that temporary copy into the data volume and removes it again; the workspace
archive is streamed out of the container. A schema-2 database
opens only next to the key it was made with, so `restore.sh` restores both, refuses a schema-2
backup without `hub.key`, and keeps a different current key as `hub.key.replaced-<UTC time>`.
It never deletes the current database: it copies the backup in first, then keeps the current
`gateway.db` (with its `-wal`/`-shm`) as `gateway.db.replaced-<UTC time>` (0600). Back up the
current state before a restore unless it is lost; delete `*.replaced-*` files once you no longer
need them.
Treat backups as secrets: they hold the password hash, session ids and the Hub key. Restoring
restarts the container: programs running inside it end (nothing is re-run); the owner account and
sessions come back. `REA_BACKUP_DIR` puts backups elsewhere (created 0700 when missing, otherwise
left as it is; a relative path, like the restore folder, is taken from the folder you run the
script in); `COMPOSE_FILE` and
`COMPOSE_PROJECT_NAME` point both scripts at another deployment with a `gateway` service (the
CasaOS tile, the upgrade drill); without them, `install.sh`, `backup.sh` and `restore.sh` refuse
a gateway container created from another folder (a CasaOS app is also project `herdr-rea`: give <!-- name-check: keep (the kept CasaOS project name) -->
this deployment its own `REA_PROJECT` in `.env` on such a host). Tested (M07): backup → database loss (setup screen) → restore →
owner signs in, workspace back. Tested (M08 drill, `docs/evidence/m08/s18/`): after losing
`gateway.db` and `hub.key` the gateway restarts with a new Hub identity; restoring the 0.8.0 backup
over it brings back the original Hub id and key fingerprint and keeps the new database and key
aside (0600).

## Upgrades and migrations

`./install.sh` from the new release (set `REA_VERSION` to it in `.env`): it checks the version,
backs up first when the running image differs, builds the new tag and starts it. The database schema is versioned (`user_version`); a gateway refuses a
database from a newer version instead of changing it, and 0.8.0 copies a 0.7.0 database to
`backups/` before migrating it. Steps, checks and the rollback: [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md).
