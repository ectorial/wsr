#!/bin/sh
# Opt-in ARM64 macOS developer smoke: boots a fixed synthetic Linux guest. MODE: ok|fail|mixed|credentials|descriptors|overflow|hang.
# "run.sh prepare" fetches the pinned Kata Containers guest kernel once; boots reuse it offline and
# recheck its SHA-256 each time. Never redistributed; see docs/sandbox/README.md.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
mode=${1:-ok}
cache=$root/target/guest-smoke/cache
kata=4.4.0
archive=kata-static-substrate-$kata-arm64.tar.zst
archive_sha=227cb3de0e98da47d5d9b3c48f263aa81e232345e6b1ce56de4dc374cf178e41
member=./opt/kata/share/kata-containers/vmlinux-6.18.62-211
kernel_sha=daa09cde28472ee6afad203a20c94a6ce1c96c9d8dffafdd4c0e87c59262d64a
kernel_cache=$cache/kata-$kata-vmlinux-6.18.62-211
kernel_src=${WSR_GUEST_SMOKE_KERNEL:-$kernel_cache}  # Boots only; the pin still applies.
vm_service=com.apple.Virtualization.VirtualMachine
sha() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
case $mode in ok | fail | mixed | credentials | descriptors | overflow | hang | prepare) ;; *) echo "usage: run.sh [prepare|ok|fail|mixed|credentials|descriptors|overflow|hang]" >&2; exit 2 ;; esac
mkdir -p "$cache"
if [ "$mode" = prepare ]; then
    # Preparation writes only the fixed cache path: refuse an override before any network access.
    [ -z "${WSR_GUEST_SMOKE_KERNEL+set}" ] || { echo "prepare: WSR_GUEST_SMOKE_KERNEL is not accepted" >&2; exit 2; }
    dl=$(mktemp -d "$root/target/guest-smoke/prepare.XXXXXX")
    trap 'rm -rf "$dl"' EXIT
    curl -fsSL --proto =https -o "$dl/$archive" \
        "https://github.com/kata-containers/kata-containers/releases/download/$kata/$archive"
    [ "$(sha "$dl/$archive")" = "$archive_sha" ] || { echo "archive sha256: mismatch" >&2; exit 2; }
    zstd -qdc "$dl/$archive" | tar -xf - -C "$dl" "$member"  # Only the pinned kernel member.
    [ "$(sha "$dl/$member")" = "$kernel_sha" ] || { echo "kernel sha256: mismatch" >&2; exit 2; }
    mv "$dl/$member" "$kernel_cache"
    echo "kernel: prepared $kernel_cache"
    exit 0
fi
[ -f "$kernel_src" ] || { echo "kernel: missing; run tools/guest-smoke/run.sh prepare first" >&2; exit 2; }
run=$(mktemp -d "$root/target/guest-smoke/run.XXXXXX")  # Only this run's directory is removed.
trap 'rm -rf "$run"' EXIT
trap 'exit 130' INT TERM
mkdir -p "$run/tmp" "$run/root/dev"
export TMPDIR="$run/tmp" ZIG_GLOBAL_CACHE_DIR="$cache/zig" ZIG_LOCAL_CACHE_DIR="$cache/zig"
export CLANG_MODULE_CACHE_PATH="$cache/clang"
cp "$kernel_src" "$run/kernel"
[ "$(sha "$run/kernel")" = "$kernel_sha" ] || {
    echo "kernel sha256: mismatch; refusing to boot" >&2
    exit 2
}
echo "kernel sha256: verified"
for c in init child; do
    zig cc -target aarch64-linux-musl -static -Os -o "$run/root/$c" "$here/$c.c"
done
chmod 0555 "$run/root/child"  # Readable and executable for the unprivileged uid PID 1 drops to.
(cd "$run/root" && find . | cpio -o -H newc -R 0:0 --quiet > "$run/root.cpio")  # Root-owned initramfs.
swiftc -swift-version 5 -O -module-cache-path "$cache/swift" -o "$run/vm" "$here/vm.swift"
codesign --force --sign - --entitlements "$here/vm.entitlements" "$run/vm" 2>/dev/null
services_before=$(pgrep -f "$vm_service" | wc -l)
status=0
"$run/vm" "$run/kernel" "$run/root.cpio" "$run" "$mode" || status=$?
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
        ok | credentials | descriptors) set -- --expect-exit 0 ;;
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
# has only the marker the child prints after verifying its dropped credentials; descriptors has the
# markers the child writes to stdout and stderr only after finding descriptors 3 through 1023 closed.
case $mode in
    mixed) frame='WSR\001\045\000\000\000\007\000\000\000\007\000\377out\n\200\376\000err\r\n' ;;
    credentials) frame='WSR\001\000\000\000\000\045\000\000\000\000wsr guest smoke: credentials dropped\n' ;;
    descriptors) frame='WSR\001\000\000\000\000\044\000\000\000\035wsr guest smoke: descriptors closed\nwsr guest smoke: stderr open\n' ;;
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
