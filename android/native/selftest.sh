#!/usr/bin/env bash
# OpTermix Android: the terminal engine's self-test on a real device. vt_jni.c built as a program
# (-DOPT_MAIN) feeds the engine a known stream and checks the screen, the cursor and a mode it
# reads back; it is pushed to the device over adb, run there and removed.
# Usage: selftest.sh        (the device adb would pick; set ANDROID_SERIAL to name one)
# Run it on a device of each ABI the app ships (arm64-v8a, armeabi-v7a) after the engine, Zig or
# the NDK changes: a wrong screen on one processor does not show on the other.
# Needs build-vt.sh to have run (it uses the libraries that script built under .tools/m10/vt).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
zig=${ZIG:-zig}
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
ndk=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
bin=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
adb=$ANDROID_HOME/platform-tools/adb
work=$repo/.tools/m10/vt
api=29
abi=$("$adb" shell getprop ro.product.cpu.abi | tr -d '\r')
case $abi in
  arm64-v8a) zt=aarch64-linux-android.$api; cc=$bin/aarch64-linux-android$api-clang ;;
  armeabi-v7a) zt=arm-linux-androideabi.$api; cc=$bin/armv7a-linux-androideabi$api-clang ;;
  *) echo "selftest: no build for this device's ABI ($abi)" >&2; exit 2 ;;
esac
[ -f "$work/$abi/lib/libghostty-vt.a" ] || { echo "selftest: run build-vt.sh first (no library for $abi)" >&2; exit 2; }
"$zig" build-obj "$here/vt_abi.zig" -target "$zt" -OReleaseFast -fPIC -fstrip \
  --cache-dir "$work/zig-cache" -femit-bin="$work/$abi/vt_abi.o"
"$cc" -O2 -fPIE -pie -DOPT_MAIN -I"$work/$abi/include" "$here/vt_jni.c" "$work/$abi/vt_abi.o" \
  "$work/$abi/lib/libghostty-vt.a" -o "$work/$abi/vt-selftest"
on=/data/local/tmp/optermix-vt-selftest
"$adb" push "$work/$abi/vt-selftest" "$on" >/dev/null
echo "selftest on $("$adb" shell getprop ro.product.model | tr -d '\r') ($abi, Android $("$adb" shell getprop ro.build.version.release | tr -d '\r')):"
rc=0
"$adb" shell "chmod 755 $on && $on; rc=\$?; rm -f $on; exit \$rc" || rc=$?
exit $rc
