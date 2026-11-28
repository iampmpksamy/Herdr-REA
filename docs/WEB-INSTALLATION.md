# Herdr REA in the browser — installation

Two ways, both private by default:

- **Docker Compose** (recommended): see [SELF-HOST-DEPLOYMENT.md](SELF-HOST-DEPLOYMENT.md).
- **From source on your computer** (shares your own terminals, model 2):

```sh
cd gateway && cargo build --release --locked          # Rust 1.95.0
cd ../web && npm ci && npx ng build                    # Node 22
REA_GW_WEB=$PWD/dist/web/browser \
REA_GW_HC=/opt/herdr-rea/core/hc REA_GW_CORE_SESSION=herdr-rea \
REA_GW_ROOTS=$HOME/projects REA_GW_DATA=$HOME/.local/share/herdr-rea-web \
REA_GW_COOKIE_SECURE=0 ../gateway/target/release/herdr-rea-gateway
```

The first start writes a one-time setup token into the data folder (readable only by you); open
http://127.0.0.1:8787, enter it, create the owner (12+ character password). Then sign in.

## Install as an app (PWA)

In Chrome or Edge: the install icon in the address bar, or menu → Install Herdr REA. On Android
Chrome: menu → Add to Home screen. Installation needs HTTPS or `localhost`. The installed app
caches only its own static files; your terminals, files and sign-in are never stored offline.

## Supported browsers (tested)

Google Chrome 158, Firefox 159 and the WebKit engine 27.2 (Playwright builds of Firefox and WebKit)
on Linux, automated end-to-end. Phone and tablet layouts were tested with browser emulation
(360×800, 390×844, 768×1024, 1024×768), not on real devices. Real Safari was not tested.
