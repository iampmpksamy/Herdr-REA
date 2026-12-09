#!/usr/bin/env bash
# OpTermix Android (M10): build libghostty-vt for Android with Zig 0.16 and link the JNI shim
# with the NDK's clang. Usage: build-vt.sh <out-dir>  (writes <out-dir>/arm64-v8a/libopt-vt.so)
# Needs ANDROID_HOME (with an NDK under ndk/) and zig on PATH or ZIG. Zig's cache must be on a
# normal Linux filesystem (it fails on NTFS/fuseblk), so it goes under the repo's .tools.
set -euo pipefail
out=$1
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
zig=${ZIG:-zig}
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
ndk=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
bin=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
work=$repo/.tools/m10/vt
api=33
for abi in arm64-v8a; do
  case $abi in arm64-v8a) zt=aarch64-linux-android.$api; cc=$bin/aarch64-linux-android$api-clang ;; esac
  (cd "$repo/vendor/ghostty" && ANDROID_HOME=$ANDROID_HOME "$zig" build -Demit-lib-vt -Demit-xcframework=false \
     -Doptimize=ReleaseFast -Dtarget="$zt" --prefix "$work/$abi" --cache-dir "$work/zig-cache")
  mkdir -p "$out/$abi"
  "$cc" -shared -fPIC -O2 -I"$work/$abi/include" "$here/vt_jni.c" "$work/$abi/lib/libghostty-vt.a" \
    -Wl,-z,max-page-size=16384 -Wl,--gc-sections -s -o "$out/$abi/libopt-vt.so"
done
