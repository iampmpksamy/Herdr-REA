#!/usr/bin/env bash
# HERDR REA M06 Phase L: install-lifecycle test of the Linux packages in a disposable
# ubuntu:24.04 container (nothing is installed on the host). Optionally an "official"
# herdr-core (OFFICIAL_CORE=/path/to/herdr-core) runs in the default session to check
# side-by-side isolation.
#   bash scripts/m06-package-test.sh <dist-dir> [<upgrade-to-dist-dir>]
set -euo pipefail
cd "$(dirname "$0")/.."
dist=$(cd "$1" && pwd)
up=${2:+$(cd "$2" && pwd)}
official=${OFFICIAL_CORE:-}
name=rea-m06-pkgtest
docker rm -f "$name" >/dev/null 2>&1 || true
mkdir -p docs/evidence/m06/package
args=(-v "$dist:/dist:ro" -v "$PWD/docs/evidence/m06/package:/out")
[[ -n $up ]] && args+=(-v "$up:/up:ro")
[[ -n $official ]] && args+=(-v "$official:/official-core:ro")
docker run --rm --name "$name" --label rea-m06=1 -e HOST_UID="$(id -u):$(id -g)" "${args[@]}" -v "$PWD/scripts/m06-package-test-inner.sh:/inner.sh:ro" \
  ubuntu:24.04 bash /inner.sh
