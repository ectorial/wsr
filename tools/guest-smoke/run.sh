#!/bin/sh
# Opt-in ARM64 macOS developer smoke: boots a fixed synthetic Linux guest. MODE: ok|fail|mixed|credentials|overflow|hang.
# Uses the locally installed Docker Desktop kernel (not redistributed); see docs/sandbox/README.md.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
mode=${1:-ok}
kernel_src=/Applications/Docker.app/Contents/Resources/linuxkit/kernel
kernel_sha=d6c74ff0bba899bc61041a8e9e000d1afec947bead096085a0af673051725d6c
vm_service=com.apple.Virtualization.VirtualMachine
case $mode in ok | fail | mixed | credentials | overflow | hang) ;; *) echo "usage: run.sh [ok|fail|mixed|credentials|overflow|hang]" >&2; exit 2 ;; esac
cache=$root/target/guest-smoke/cache
mkdir -p "$cache"
run=$(mktemp -d "$root/target/guest-smoke/run.XXXXXX")  # Only this run's directory is removed.
trap 'rm -rf "$run"' EXIT
trap 'exit 130' INT TERM
mkdir -p "$run/tmp" "$run/iso/dev"
export TMPDIR="$run/tmp" ZIG_GLOBAL_CACHE_DIR="$cache/zig" ZIG_LOCAL_CACHE_DIR="$cache/zig"
export CLANG_MODULE_CACHE_PATH="$cache/clang"
cp "$kernel_src" "$run/kernel"
[ "$(shasum -a 256 "$run/kernel" | cut -d ' ' -f 1)" = "$kernel_sha" ] || {
    echo "kernel sha256: mismatch; refusing to boot" >&2
    exit 2
}
echo "kernel sha256: verified"
for c in init child; do
    zig cc -target aarch64-linux-musl -static -Os -o "$run/iso/$c" "$here/$c.c"
done
chmod 0555 "$run/iso/child"  # Readable and executable for the unprivileged uid PID 1 drops to.
hdiutil makehybrid -quiet -iso -o "$run/root.iso" "$run/iso"
swiftc -swift-version 5 -O -module-cache-path "$cache/swift" -o "$run/vm" "$here/vm.swift"
codesign --force --sign - --entitlements "$here/vm.entitlements" "$run/vm" 2>/dev/null
services_before=$(pgrep -f "$vm_service" | wc -l)
status=0
"$run/vm" "$run/kernel" "$run/root.iso" "$run" "$mode" || status=$?
if [ "$status" = 0 ] || [ "$status" = 124 ]; then
    # Fail closed, hang included: the kernel must start /init and /init must report on the console.
    if grep -q 'Run /init as init process' "$run/console.log" &&
        grep -q 'wsr guest smoke: init started' "$run/console.log"; then
        echo "console: kernel ran /init and it started"
    else
        echo "console: /init start not observed" >&2
        status=1
    fi
fi
if [ "$status" = 0 ] && [ "$mode" = overflow ]; then
    # PID 1 must see the bounded capture exceed its limit and send no frame.
    if grep -q 'wsr guest smoke: output over bound' "$run/console.log" && [ ! -s "$run/result.bin" ]; then
        echo "console: guest refused output over bound; no frame"
    else
        echo "console: output-over-bound refusal not observed" >&2
        status=1
    fi
fi
if [ "$status" = 0 ]; then
    # Each fixture declares a fixed code; overflow sends no frame, so it must still be refused as malformed.
    case $mode in
        ok | credentials) set -- --expect-exit 0 ;;
        fail) set -- --expect-exit 1 ;;
        mixed) set -- --expect-exit 37 ;;
        *) set -- ;;
    esac
    "$root/target/debug/wsr" verify-guest-result "$@" < "$run/result.bin" || {
        status=$?
        echo "guest result: refused"
    }
fi
# Independent expected frames: header, stdout, then stderr. Mixed has distinct binary logs; credentials
# has only the marker the child prints after verifying its dropped credentials.
case $mode in
    mixed) frame='WSR\001\045\000\000\000\007\000\000\000\007\000\377out\n\200\376\000err\r\n' ;;
    credentials) frame='WSR\001\000\000\000\000\045\000\000\000\000wsr guest smoke: credentials dropped\n' ;;
    *) frame= ;;
esac
if [ "$status" = 0 ] && [ -n "$frame" ]; then
    # shellcheck disable=SC2059 # The fixed frame is the format: its escapes are the expected bytes.
    if printf "$frame" | cmp -s - "$run/result.bin"; then
        echo "frame: exact expected bytes"
    else
        echo "frame: differs from the expected bytes" >&2
        status=1
    fi
fi
sleep 1
if pgrep -f "$run/vm" > /dev/null || [ "$(pgrep -f "$vm_service" | wc -l)" -gt "$services_before" ]; then
    echo "teardown: helper or VM service still running" >&2
    exit 1
fi
echo "teardown: no helper or VM service left"
exit "$status"
