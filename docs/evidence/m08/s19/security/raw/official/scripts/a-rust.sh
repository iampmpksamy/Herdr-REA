#!/usr/bin/env bash
# Job A: Rust (rea-protocol, connector default and test-adapters, gateway: tests and clippy), the
# debug Hub and the two connector copies the suites use.
set -u
. "$(dirname "$0")/lib.sh"
mkdir -p "$B"
step snap-before-a bash -c "$SBX snapshot > $OUT/snap-before-a.json"
step protocol-test bash -c 'cd protocol/rea-protocol && cargo test --offline --all-features -j 2 --no-fail-fast'
step protocol-clippy bash -c 'cd protocol/rea-protocol && cargo clippy --offline --all-features --all-targets -j 2 -- -D warnings'
step connector-clippy bash -c 'cd connector && cargo clippy --offline --all-targets -j 2 -- -D warnings'
step connector-clippy-adapters bash -c 'cd connector && cargo clippy --offline --all-targets --features test-adapters -j 2 -- -D warnings'
step connector-test bash -c 'cd connector && cargo test --offline -j 2 --no-fail-fast'
step connector-test-adapters bash -c 'cd connector && cargo test --offline -j 2 --no-fail-fast --features test-adapters'
step gateway-test bash -c 'cd gateway && cargo test --offline -j 2 --no-fail-fast'
step gateway-clippy bash -c 'cd gateway && cargo clippy --offline --all-targets -j 2 -- -D warnings'
step gateway-build bash -c 'cd gateway && cargo build --offline -j 2'
step connector-builds bash -c "cd connector && cargo build --offline -j 2 --features test-adapters && cp target/debug/herdr-rea-connector $B/herdr-rea-connector-test-adapters && cargo build --offline -j 2 && cp target/debug/herdr-rea-connector $B/herdr-rea-connector-default"
step verify-bins bash -c "d=\$(grep -c -a rea-fake-agentpermission $B/herdr-rea-connector-default); a=\$(grep -c -a rea-fake-agentpermission $B/herdr-rea-connector-test-adapters); echo default=\$d adapters=\$a; cmp -s connector/target/debug/herdr-rea-connector $B/herdr-rea-connector-default && echo target-is-default; [ \"\$d\" = 0 ] && [ \"\$a\" -ge 1 ]"
step snap-after-a bash -c "$SBX snapshot > $OUT/snap-after-a.json; cmp $OUT/snap-before-a.json $OUT/snap-after-a.json && echo SNAPSHOTS-MATCH"
echo "== job A done $(date -Is)" >> "$REG/done.txt"
