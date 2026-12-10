#!/usr/bin/env bash
# OpTermix Android (M10): build libghostty-vt for Android with Zig 0.16 and link the JNI shim
# with the NDK's clang. Usage: build-vt.sh <out-dir>  (writes <out-dir>/<abi>/libopt-vt.so for
# arm64-v8a and armeabi-v7a, built for the app's lowest Android: API 29)
# vt_abi.zig is compiled by the same Zig as the library: it makes the one call that hands the
# library a structure by value, which Zig and C compilers do differently on 32-bit ARM.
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
api=29
for abi in arm64-v8a armeabi-v7a; do
  case $abi in
    arm64-v8a) zt=aarch64-linux-android.$api; cc=$bin/aarch64-linux-android$api-clang ;;
    armeabi-v7a) zt=arm-linux-androideabi.$api; cc=$bin/armv7a-linux-androideabi$api-clang ;;
  esac
  (cd "$repo/vendor/ghostty" && ANDROID_HOME=$ANDROID_HOME "$zig" build -Demit-lib-vt -Demit-xcframework=false \
     -Doptimize=ReleaseFast -Dtarget="$zt" --prefix "$work/$abi" --cache-dir "$work/zig-cache")
  "$zig" build-obj "$here/vt_abi.zig" -target "$zt" -OReleaseFast -fPIC -fstrip \
    --cache-dir "$work/zig-cache" -femit-bin="$work/$abi/vt_abi.o"
  mkdir -p "$out/$abi"
  "$cc" -shared -fPIC -O2 -I"$work/$abi/include" "$here/vt_jni.c" "$work/$abi/vt_abi.o" "$work/$abi/lib/libghostty-vt.a" \
    -Wl,-z,max-page-size=16384 -Wl,--gc-sections -s -o "$out/$abi/libopt-vt.so"
done
