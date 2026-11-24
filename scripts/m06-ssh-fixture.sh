#!/usr/bin/env bash
# HERDR REA M06: a disposable SSH test machine in Docker, for Phase H/J tests only.
#
#   bash scripts/m06-ssh-fixture.sh up   <name> <port>   start (or restart) a fixture
#   bash scripts/m06-ssh-fixture.sh down <name>          remove that fixture
#   bash scripts/m06-ssh-fixture.sh rekey <name>         new host key (changed-key test)
#   bash scripts/m06-ssh-fixture.sh env                  print the test ssh wrapper's PATH
#
# Only containers named rea-m06-* are touched. They listen on 127.0.0.1 only, accept
# key authentication only, and carry the verified Linux herdr-core as the remote `hc`.
# The person's ~/.ssh is never read or written: tests put .tools/ssh-test/bin first on
# PATH, whose `ssh` always passes -F with an isolated config, key and known_hosts.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
T=$ROOT/.tools/ssh-test
IMAGE=rea-m06-sshd:1
CORE=${REA_CORE_DIR:-$ROOT/.tools/vendor-core-linux/0.1.22}

prepare() {
  mkdir -p "$T/bin" "$T/image"
  chmod 700 "$T"
  [[ -f $T/id_ed25519 ]] || ssh-keygen -q -t ed25519 -N '' -C rea-m06-test -f "$T/id_ed25519"
  touch "$T/known_hosts"
  cat > "$T/config" <<EOF
# Isolated test config (never ~/.ssh). Unknown or changed host keys are refused.
Host *
  UserKnownHostsFile $T/known_hosts
  GlobalKnownHostsFile /dev/null
  StrictHostKeyChecking yes
  IdentityFile $T/id_ed25519
  IdentitiesOnly yes
  IdentityAgent none
  BatchMode yes
  ConnectTimeout 5
  ServerAliveInterval 5
  ServerAliveCountMax 2
EOF
  for f in "$T"/hosts.d/*.conf; do [[ -e $f ]] && cat "$f" >> "$T/config"; done
  cat > "$T/bin/ssh" <<EOF
#!/bin/sh
exec /usr/bin/ssh -F "$T/config" "\$@"
EOF
  chmod 755 "$T/bin/ssh"
  cp "$T/id_ed25519.pub" "$T/image/authorized_keys"
  install -m 755 "$CORE/herdr-core" "$T/image/herdr-core"
  cat > "$T/image/Dockerfile" <<'EOF'
FROM ubuntu:24.04
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server git python3 ca-certificates \
 && rm -rf /var/lib/apt/lists/* && mkdir -p /run/sshd && useradd -m -s /bin/bash rea \
 && rm -f /etc/ssh/ssh_host_*
COPY herdr-core /usr/local/bin/herdr-core
RUN ln -s herdr-core /usr/local/bin/hc
COPY --chown=rea:rea --chmod=600 authorized_keys /home/rea/.ssh/authorized_keys
RUN chmod 700 /home/rea/.ssh && chown rea:rea /home/rea/.ssh \
 && printf 'PasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitRootLogin no\nAllowUsers rea\n' > /etc/ssh/sshd_config.d/rea.conf
# A fresh host key per container start unless one is kept in the volume.
CMD ["/bin/sh", "-c", "[ -f /keys/ssh_host_ed25519_key ] || ssh-keygen -q -t ed25519 -N '' -f /keys/ssh_host_ed25519_key; exec /usr/sbin/sshd -D -e -h /keys/ssh_host_ed25519_key"]
EOF
  docker build -q -t "$IMAGE" "$T/image" >/dev/null
}

name_ok() { [[ $1 =~ ^rea-m06-[a-z0-9-]+$ ]] || { echo "fixture names must match rea-m06-*" >&2; exit 2; }; }

case "${1:-}" in
  up)
    name_ok "$2"; prepare
    docker rm -f "$2" >/dev/null 2>&1 || true
    docker run -d --name "$2" --label rea-m06=1 -p "127.0.0.1:$3:22" -v "$2-keys:/keys" "$IMAGE" >/dev/null
    for _ in $(seq 50); do ssh-keyscan -p "$3" -t ed25519 127.0.0.1 2>/dev/null | grep -q ed25519 && break; sleep 0.2; done
    mkdir -p "$T/hosts.d"
    printf 'Host %s\n  HostName 127.0.0.1\n  Port %s\n  User rea\n' "$2" "$3" > "$T/hosts.d/$2.conf"
    prepare
    echo "fixture $2 on 127.0.0.1:$3 (host key NOT yet trusted; add it with: trust $2)"
    ;;
  trust)
    # Explicit, separate step: record the fixture's current key as a person would.
    name_ok "$2"
    port=$(docker port "$2" 22 | sed 's/.*://')
    ssh-keyscan -p "$port" -t ed25519 127.0.0.1 2>/dev/null | sed "s/^\[127.0.0.1\]:$port/[127.0.0.1]:$port/" >> "$T/known_hosts"
    echo "trusted $2"
    ;;
  rekey)
    name_ok "$2"
    docker exec "$2" sh -c 'rm -f /keys/ssh_host_ed25519_key*'
    docker restart "$2" >/dev/null
    echo "host key of $2 changed"
    ;;
  down)
    name_ok "$2"; docker rm -f "$2" >/dev/null 2>&1 || true; docker volume rm "$2-keys" >/dev/null 2>&1 || true; rm -f "$T/hosts.d/$2.conf"; echo "removed $2"
    ;;
  env) echo "$T/bin" ;;
  *) sed -n 2,12p "$0"; exit 2 ;;
esac
