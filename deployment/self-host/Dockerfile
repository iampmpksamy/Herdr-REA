# HERDR REA M07: self-hosted gateway + web app + its own herdr-core (container-owned terminals).
# Build from the repository root: docker build -f deployment/self-host/Dockerfile .
# Base images are version-pinned; the Linux core is fetched and SHA-256-checked.

FROM node:22.23.5-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npx ng build --configuration production

FROM rust:1.95.0-slim-bookworm AS gateway
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /src
# The gateway embeds the desktop's registry, Files script and core minimum at build time.
COPY defaults/programs.json defaults/programs.json
COPY defaults/mods/files/ops.js defaults/mods/files/ops.js
COPY distribution/core-version distribution/core-version
COPY protocol/rea-protocol/ protocol/rea-protocol/
COPY gateway/ gateway/
RUN cd gateway && cargo build --release --locked

FROM debian:bookworm-slim AS core
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
RUN curl -fsSL --retry 3 -o /tmp/core.tar.gz https://releases.herdr.dev/core/0.1.22/herdr-core-linux-x86_64.tar.gz \
 && echo "3054ec3992ce80c5715d721caa9dcefa6056721d15dc113f4750afce763ba5df  /tmp/core.tar.gz" | sha256sum -c \
 && mkdir /core && tar -xzf /tmp/core.tar.gz -C /core --no-same-owner \
 && echo "b8a6ed378e1c8be04452aa23cf12ddec87f1479627d6b4f9ed7ab65abe8f619f  /core/herdr-core" | sha256sum -c

FROM debian:bookworm-slim
# What terminals and the Files/Git operations need inside the container; no compilers, no sudo.
RUN apt-get update && apt-get install -y --no-install-recommends bash git openssh-client ca-certificates procps less vim-tiny locales \
 && sed -i 's/^# *\(en_US.UTF-8\)/\1/' /etc/locale.gen && locale-gen && rm -rf /var/lib/apt/lists/*
ARG REA_UID=10001
RUN useradd --create-home --uid "${REA_UID}" --shell /bin/bash rea && install -d -o rea -g rea -m 0700 /data /workspace /run/rea
COPY --from=core /core/herdr-core /opt/herdr-rea/core/herdr-core
COPY --from=core /core/LICENSE /core/THIRD-PARTY-NOTICES /opt/herdr-rea/core/
RUN ln -s herdr-core /opt/herdr-rea/core/hc
COPY --from=gateway /src/gateway/target/release/herdr-rea-gateway /opt/herdr-rea/herdr-rea-gateway
COPY --from=web /src/web/dist/web/browser /opt/herdr-rea/web
COPY LICENSE NOTICE-REA.md /opt/herdr-rea/
ENV LANG=en_US.UTF-8 \
    PATH=/opt/herdr-rea/core:/usr/local/bin:/usr/bin:/bin \
    XDG_RUNTIME_DIR=/run/rea \
    REA_GW_BIND=0.0.0.0:8787 \
    REA_GW_DATA=/data \
    REA_GW_WEB=/opt/herdr-rea/web \
    REA_GW_HC=/opt/herdr-rea/core/hc \
    REA_GW_ROOTS=/workspace
USER rea
WORKDIR /workspace
EXPOSE 8787
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 CMD ["/opt/herdr-rea/herdr-rea-gateway", "healthcheck"]
STOPSIGNAL SIGTERM
ENTRYPOINT ["/opt/herdr-rea/herdr-rea-gateway"]
