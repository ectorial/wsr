#!/bin/sh
# Opt-in ARM64 macOS developer smoke: boots a fixed synthetic Linux guest. MODE: ok|fail|mixed|credentials|descriptors|shell|workflow|overflow|hang.
# Workflow mode runs only step smoke:2 of the fixed workflow.yml, as extracted by "wsr run --print-script";
# it accepts no other workflow, job or step.
# "run.sh prepare" fetches the pinned Kata Containers guest kernel and the pinned Alpine userland that
# only shell and workflow modes use, once each; boots reuse them offline and recheck their SHA-256 each time. Never redistributed; see docs/sandbox/README.md.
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
# Alpine's versioned minirootfs. Its archive is cached whole and never executed on the host.
alpine="alpine-minirootfs-3.25.1-aarch64.tar.gz"
alpine_sha=ec3045bc27d4fdb0a6f4405f7f8a71058477832225c03f853f062e949d442964
userland_cache=$cache/$alpine
userland_src=${WSR_GUEST_SMOKE_USERLAND:-$userland_cache}  # Boots only; the pin still applies.
vm_service=com.apple.Virtualization.VirtualMachine
sha() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
case $mode in ok | fail | mixed | credentials | descriptors | shell | workflow | overflow | hang | prepare) ;; *) echo "usage: run.sh [prepare|ok|fail|mixed|credentials|descriptors|shell|workflow|overflow|hang]" >&2; exit 2 ;; esac
guest=$mode  # What PID 1 is told; workflow mode differs from shell mode only in where /script comes from.
[ "$mode" != workflow ] || guest=shell
mkdir -p "$cache"
if [ "$mode" = prepare ]; then
    # Preparation writes only the fixed cache paths: refuse an override before any network access.
    [ -z "${WSR_GUEST_SMOKE_KERNEL+set}" ] || { echo "prepare: WSR_GUEST_SMOKE_KERNEL is not accepted" >&2; exit 2; }
    [ -z "${WSR_GUEST_SMOKE_USERLAND+set}" ] || { echo "prepare: WSR_GUEST_SMOKE_USERLAND is not accepted" >&2; exit 2; }
    dl=$(mktemp -d "$root/target/guest-smoke/prepare.XXXXXX")
    trap 'rm -rf "$dl"' EXIT
    # A cached file whose pinned digest still matches is not downloaded again.
    if [ ! -f "$kernel_cache" ] || [ "$(sha "$kernel_cache")" != "$kernel_sha" ]; then
        curl -fsSL --proto =https -o "$dl/$archive" \
            "https://github.com/kata-containers/kata-containers/releases/download/$kata/$archive"
        [ "$(sha "$dl/$archive")" = "$archive_sha" ] || { echo "archive sha256: mismatch" >&2; exit 2; }
        zstd -qdc "$dl/$archive" | tar -xf - -C "$dl" "$member"  # Only the pinned kernel member.
        [ "$(sha "$dl/$member")" = "$kernel_sha" ] || { echo "kernel sha256: mismatch" >&2; exit 2; }
        mv "$dl/$member" "$kernel_cache"
    fi
    echo "kernel: prepared $kernel_cache"
    if [ ! -f "$userland_cache" ] || [ "$(sha "$userland_cache")" != "$alpine_sha" ]; then
        curl -fsSL --proto =https -o "$dl/$alpine" \
            "https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/aarch64/$alpine"
        [ "$(sha "$dl/$alpine")" = "$alpine_sha" ] || { echo "userland sha256: mismatch" >&2; exit 2; }
        mv "$dl/$alpine" "$userland_cache"
    fi
    echo "userland: prepared $userland_cache"
    exit 0
fi
[ -f "$kernel_src" ] || { echo "kernel: missing; run tools/guest-smoke/run.sh prepare first" >&2; exit 2; }
if [ "$guest" = shell ] && [ ! -f "$userland_src" ]; then
    echo "userland: missing; run tools/guest-smoke/run.sh prepare first" >&2
    exit 2
fi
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
if [ "$guest" = shell ]; then
    cp "$userland_src" "$run/userland"
    [ "$(sha "$run/userland")" = "$alpine_sha" ] || {
        echo "userland sha256: mismatch; refusing to boot" >&2
        exit 2
    }
    echo "userland sha256: verified"
    # Only BusyBox, the musl loader it needs and the sh link; other applets run as "busybox NAME".
    tar -xzf "$run/userland" -C "$run/root" ./bin/busybox ./bin/sh ./lib/ld-musl-aarch64.so.1
    if [ "$mode" = shell ]; then
        cp "$here/script.sh" "$run/root/script"
    elif "$root/target/debug/wsr" run "$here/workflow.yml" --dry-run --literal-plan --check-linux \
        --linux-arch arm64 --print-script smoke:2 > "$run/root/script" && [ -s "$run/root/script" ]; then
        echo "script: extracted step smoke:2 of workflow.yml"
    else
        echo "script: not extracted; refusing to boot" >&2
        exit 2
    fi
    chmod 0444 "$run/root/script"
fi
for c in init child; do
    zig cc -target aarch64-linux-musl -static -Os -o "$run/root/$c" "$here/$c.c"
done
chmod 0555 "$run/root/child"  # Readable and executable for the unprivileged uid PID 1 drops to.
(cd "$run/root" && find . | cpio -o -H newc -R 0:0 --quiet > "$run/root.cpio")  # Root-owned initramfs.
swiftc -swift-version 5 -O -module-cache-path "$cache/swift" -o "$run/vm" "$here/vm.swift"
codesign --force --sign - --entitlements "$here/vm.entitlements" "$run/vm" 2>/dev/null
services_before=$(pgrep -f "$vm_service" | wc -l)
status=0
"$run/vm" "$run/kernel" "$run/root.cpio" "$run" "$guest" || status=$?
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
        shell) set -- --expect-exit 43 ;;
        workflow) set -- --expect-exit 29 ;;
        *) set -- ;;
    esac
    "$root/target/debug/wsr" verify-guest-result "$@" < "$run/result.bin" || {
        status=$?
        echo "guest result: refused"
    }
fi
# Independent expected frames: header, stdout, then stderr. Mixed has distinct binary logs; credentials
# has only the marker the child prints after verifying its dropped credentials; descriptors has the
# markers the child writes to stdout and stderr only after finding descriptors 3 through 1023 closed;
# shell and workflow have what their scripts print before a failing command stops them.
case $mode in
    mixed) frame='WSR\001\045\000\000\000\007\000\000\000\007\000\377out\n\200\376\000err\r\n' ;;
    credentials) frame='WSR\001\000\000\000\000\045\000\000\000\000wsr guest smoke: credentials dropped\n' ;;
    descriptors) frame='WSR\001\000\000\000\000\044\000\000\000\035wsr guest smoke: descriptors closed\nwsr guest smoke: stderr open\n' ;;
    shell) frame='WSR\001\053\000\000\000\070\000\000\000\016shell 42\nLinux aarch64 65534:65534\nPATH=/bin HOME=unset\nscript stderr\n' ;;
    workflow) frame='WSR\001\035\000\000\000\046\000\000\000\020step two: total 21\nfrom Linux aarch64\nstep two stderr\n' ;;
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
