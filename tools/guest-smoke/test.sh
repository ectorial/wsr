#!/bin/sh
# Behavioral test for the opt-in guest smoke harness: boots the fixed guest once per mode.
set -u
here=$(cd "$(dirname "$0")" && pwd)
status=0
expect() {
    mode=$1 want_code=$2 want=$3
    out=$("$here/run.sh" "$mode" 2>/dev/null)
    code=$?
    got=$(printf '%s\n' "$out" | grep -v '^limits: \|^scope: ')
    if [ "$got" = "$want" ] && [ "$code" = "$want_code" ]; then
        echo "ok: $mode"
    else
        printf 'FAIL: %s exit %s\n--- got\n%s\n--- want\n%s\n' "$mode" "$code" "$got" "$want"
        status=1
    fi
}
boot="kernel sha256: verified
vm state: stopped
console: kernel ran /init and it started
guest result: valid experimental frame"
gone="teardown: no helper or VM service left"
expect ok 0 "$boot
exit code: 0
stdout bytes: 20
stderr bytes: 0
$gone"
expect fail 0 "$boot
exit code: 1
stdout bytes: 0
stderr bytes: 22
$gone"
expect mixed 0 "$boot
exit code: 37
stdout bytes: 7
stderr bytes: 7
frame: exact expected bytes
$gone"
expect credentials 0 "$boot
exit code: 0
stdout bytes: 37
stderr bytes: 0
frame: exact expected bytes
$gone"
expect descriptors 0 "$boot
exit code: 0
stdout bytes: 36
stderr bytes: 29
frame: exact expected bytes
$gone"
expect shell 0 "kernel sha256: verified
userland sha256: verified
vm state: stopped
console: kernel ran /init and it started
guest result: valid experimental frame
exit code: 43
stdout bytes: 56
stderr bytes: 14
frame: exact expected bytes
$gone"
expect workflow 0 "kernel sha256: verified
userland sha256: verified
script: extracted step smoke:2 of workflow.yml
vm state: stopped
console: kernel ran /init and it started
guest result: valid experimental frame
exit code: 29
stdout bytes: 38
stderr bytes: 16
frame: exact expected bytes
$gone"
# Job modes run a whole job in one boot: smoke stops at step two, so step three sends nothing.
job_boot() {
    printf '%s\n' "kernel sha256: verified" "userland sha256: verified" \
        "script: extracted all $2 steps of job $1 of workflow.yml" "vm state: stopped" \
        "console: kernel ran /init and it started"
}
expect job 0 "$(job_boot smoke 3)
guest result: valid experimental frame
exit code: 0
stdout bytes: 19
stderr bytes: 0
guest result: valid experimental frame
exit code: 29
stdout bytes: 38
stderr bytes: 16
frame: exact expected bytes
$gone"
expect job-pass 0 "$(job_boot passing 2)
guest result: valid experimental frame
exit code: 0
stdout bytes: 11
stderr bytes: 0
guest result: valid experimental frame
exit code: 0
stdout bytes: 0
stderr bytes: 11
frame: exact expected bytes
$gone"
# BusyBox shell builtins on the pinned BusyBox sh. /bin holds only busybox and sh, so PATH cannot supply them;
# unresolved shows that a non-builtin applet name is not found there either.
expect job-builtins 0 "$(job_boot builtins 3)
guest result: valid experimental frame
exit code: 0
stdout bytes: 6
stderr bytes: 7
guest result: valid experimental frame
exit code: 29
stdout bytes: 0
stderr bytes: 0
frame: exact expected bytes
$gone"
expect job-builtin-false 0 "$(job_boot builtin-false 1)
guest result: valid experimental frame
exit code: 1
stdout bytes: 0
stderr bytes: 0
frame: exact expected bytes
$gone"
expect job-unresolved 0 "$(job_boot unresolved 1)
guest result: valid experimental frame
exit code: 127
stdout bytes: 0
stderr bytes: 33
frame: exact expected bytes
$gone"
# A later step's overflow keeps the finished first step's frame, then sends a header declaring 65537 bytes.
expect job-overflow 0 "$(job_boot overflow 2)
console: guest reported output over bound
guest result: valid experimental frame
exit code: 0
stdout bytes: 29
stderr bytes: 0
frame: exact expected bytes
$gone"
expect overflow 1 "kernel sha256: verified
vm state: stopped
console: kernel ran /init and it started
console: guest reported output over bound
guest result: refused
$gone"
expect hang 124 "kernel sha256: verified
vm state: watchdog stopped the guest
console: kernel ran /init and it started
$gone"
# Scratch for the checks below: unique per run and removed on exit. Setup errors fail the test.
smoke=$(cd "$here/../.." && pwd)/target/guest-smoke
scratch=$(mktemp -d "$smoke/test.XXXXXX") || { echo "FAIL: setup: scratch directory"; exit 1; }
trap 'rm -rf "$scratch"' EXIT
trap 'exit 130' INT TERM
setup() { "$@" || { echo "FAIL: setup: $*"; exit 1; }; }
# Preparation writes only its fixed cache: an override is refused before curl, which here only records.
setup mkdir "$scratch/bin"
{ printf 'sentinel\n' > "$scratch/sentinel" &&
    printf '#!/bin/sh\ntouch "%s/curl-ran"\nexit 1\n' "$scratch" > "$scratch/bin/curl"; } ||
    { echo "FAIL: setup: sentinel and curl recorder"; exit 1; }
setup chmod +x "$scratch/bin/curl"
out=$(PATH="$scratch/bin:$PATH" WSR_GUEST_SMOKE_KERNEL=$scratch/sentinel "$here/run.sh" prepare 2>&1)
code=$?
if [ "$code" = 2 ] && [ "$out" = "prepare: WSR_GUEST_SMOKE_KERNEL is not accepted" ] &&
    [ "$(cat "$scratch/sentinel")" = sentinel ] && [ ! -e "$scratch/curl-ran" ]; then
    echo "ok: prepare refuses kernel override"
else
    printf 'FAIL: prepare override exit %s\n%s\n' "$code" "$out"
    status=1
fi
out=$(PATH="$scratch/bin:$PATH" WSR_GUEST_SMOKE_USERLAND=$scratch/sentinel "$here/run.sh" prepare 2>&1)
code=$?
if [ "$code" = 2 ] && [ "$out" = "prepare: WSR_GUEST_SMOKE_USERLAND is not accepted" ] &&
    [ "$(cat "$scratch/sentinel")" = sentinel ] && [ ! -e "$scratch/curl-ran" ]; then
    echo "ok: prepare refuses userland override"
else
    printf 'FAIL: prepare userland override exit %s\n%s\n' "$code" "$out"
    status=1
fi
# With both cached files intact, preparing again downloads nothing.
out=$(PATH="$scratch/bin:$PATH" "$here/run.sh" prepare 2>&1)
code=$?
if [ "$code" = 0 ] && [ ! -e "$scratch/curl-ran" ]; then
    echo "ok: prepare reuses the cache"
else
    printf 'FAIL: prepare reuse exit %s\n%s\n' "$code" "$out"
    status=1
fi
# A corrupted copy of the prepared kernel must be refused before anything is built or booted.
bad=$scratch/corrupt-kernel
setup cp "$smoke/cache/kata-4.4.0-vmlinux-6.18.62-211" "$bad"
setup dd if=/dev/zero of="$bad" bs=1 count=1 seek=4096 conv=notrunc 2>/dev/null
out=$(WSR_GUEST_SMOKE_KERNEL=$bad "$here/run.sh" ok 2>&1)
code=$?
if [ "$code" = 2 ] && [ "$out" = "kernel sha256: mismatch; refusing to boot" ]; then
    echo "ok: corrupt kernel"
else
    printf 'FAIL: corrupt kernel exit %s\n%s\n' "$code" "$out"
    status=1
fi
# So must a corrupted copy of the prepared userland, and shell mode must not start without one.
bad=$scratch/corrupt-userland
setup cp "$smoke/cache/alpine-minirootfs-3.25.1-aarch64.tar.gz" "$bad"
setup dd if=/dev/zero of="$bad" bs=1 count=1 seek=4096 conv=notrunc 2>/dev/null
out=$(WSR_GUEST_SMOKE_USERLAND=$bad "$here/run.sh" shell 2>&1)
code=$?
if [ "$code" = 2 ] && [ "$out" = "kernel sha256: verified
userland sha256: mismatch; refusing to boot" ]; then
    echo "ok: corrupt userland"
else
    printf 'FAIL: corrupt userland exit %s\n%s\n' "$code" "$out"
    status=1
fi
out=$(WSR_GUEST_SMOKE_USERLAND=$scratch/absent "$here/run.sh" shell 2>&1)
code=$?
if [ "$code" = 2 ] && [ "$out" = "userland: missing; run tools/guest-smoke/run.sh prepare first" ]; then
    echo "ok: missing userland"
else
    printf 'FAIL: missing userland exit %s\n%s\n' "$code" "$out"
    status=1
fi
# Each committed PID 1 must be exactly what init.c builds, in either directory and from an empty cache;
# the Ubuntu variant adds -DWSR_UBUNTU.
committed=crates/wsr-sandbox/guest/init-aarch64
for dir in one second; do
    for init in init-aarch64 init-ubuntu-aarch64; do
        build=$scratch/$dir-$init
        define=
        [ "$init" = init-aarch64 ] || define=-DWSR_UBUNTU
        setup mkdir "$build"
        setup cp "$here/init.c" "$build/init.c"
        if ZIG_GLOBAL_CACHE_DIR=$build/cache ZIG_LOCAL_CACHE_DIR=$build/cache zig cc -target aarch64-linux-musl \
            -static -Os -s ${define:+"$define"} -o "$build/init" "$build/init.c" &&
            cmp "$build/init" "$here/../../${committed%/*}/$init"; then
            echo "ok: committed $init rebuilds in directory $dir"
        else
            echo "FAIL: committed $init differs from init.c built by zig $(zig version); it needs 0.17.1"
            status=1
        fi
    done
done
# Workflow and job modes must refuse a failed or empty extraction before anything is built or booted. The
# workflow has no override, so these run a scratch copy of the harness; zig and swiftc only record.
tree=$scratch/tree
setup mkdir -p "$tree/tools" "$tree/target/debug" "$tree/target/guest-smoke/cache" "$tree/${committed%/*}"
setup cp "$here/../../$committed" "$tree/$committed"
setup cp -R "$here/../../crates/wsr-sandbox/helper" "$tree/crates/wsr-sandbox/helper"
setup cp -R "$here" "$tree/tools/guest-smoke"
# Links only the pinned assets: swiftc rejects one cache at two paths.
setup ln -s "$smoke"/cache/kata-* "$smoke"/cache/alpine-* "$tree/target/guest-smoke/cache"
for tool in zig swiftc; do
    printf '#!/bin/sh\ntouch "%s/built"\nexit 1\n' "$scratch" > "$scratch/bin/$tool" ||
        { echo "FAIL: setup: $tool recorder"; exit 1; }
    setup chmod +x "$scratch/bin/$tool"
done
# An altered or missing PID 1 is refused in the scratch tree before anything is built or booted.
refuses_init() {
    out=$(PATH="$scratch/bin:$PATH" "$tree/tools/guest-smoke/run.sh" ok 2>&1)
    code=$?
    if [ "$code" = 2 ] && [ "$out" = "$2" ] && [ ! -e "$scratch/built" ]; then
        echo "ok: $1 init"
    else
        printf 'FAIL: %s init exit %s\n%s\n' "$1" "$code" "$out"
        status=1
    fi
    rm -f "$scratch/built"
}
setup dd if=/dev/zero of="$tree/$committed" bs=1 count=1 conv=notrunc 2>/dev/null
refuses_init altered "kernel sha256: verified
init sha256: mismatch; refusing to boot"
setup rm "$tree/$committed"
refuses_init missing "init: missing $tree/$committed"
setup cp "$here/../../$committed" "$tree/$committed"
# refuses NAME REASON [MODE]: REASON must appear on stderr, so a refusal for another cause does not pass.
refuses() {
    out=$(PATH="$scratch/bin:$PATH" "$tree/tools/guest-smoke/run.sh" "${3:-workflow}" 2>"$scratch/stderr")
    code=$?
    if [ "$code" = 2 ] && [ "$out" = "kernel sha256: verified
userland sha256: verified" ] && grep -qF -e "$2" "$scratch/stderr" && [ ! -e "$scratch/built" ] &&
        [ "$(tail -n 1 "$scratch/stderr")" = "script: not extracted; refusing to boot" ]; then
        echo "ok: $1"
    else
        printf 'FAIL: %s exit %s\n%s\n%s\n' "$1" "$code" "$out" "$(cat "$scratch/stderr")"
        status=1
    fi
}
# The real wsr refuses an x64 job; stand-ins then fail after printing a script, and print nothing.
setup ln -s "$smoke/../debug/wsr" "$tree/target/debug/wsr"
setup sed 's/ubuntu-24.04-arm/ubuntu-24.04/' "$here/workflow.yml" > "$tree/tools/guest-smoke/workflow.yml"
refuses "workflow refused by wsr" "--literal-plan accepts only"
setup rm "$tree/target/debug/wsr"
printf '#!/bin/sh\necho "echo partial"\necho "stand-in failed" >&2\nexit 1\n' > "$tree/target/debug/wsr"
setup chmod +x "$tree/target/debug/wsr"
refuses "failed extraction with output" "stand-in failed"
printf '#!/bin/sh\necho "stand-in empty" >&2\n' > "$tree/target/debug/wsr"
refuses "empty extracted script" "stand-in empty"
# later NAME REASON COMMANDS: step one extracts, then every later step's extraction runs COMMANDS.
later() {
    printf '#!/bin/sh\ncase "$*" in *:1) echo "echo one" ;; *) %s ;; esac\n' "$3" > "$tree/target/debug/wsr"
    refuses "$1" "$2" job
}
later "job: failed later extraction" "stand-in failed" 'echo "echo partial"; echo "stand-in failed" >&2; exit 1'
later "job: silent failed later extraction" "stand-in silent" 'echo "stand-in silent" >&2; exit 1'
later "job: empty later script" "stand-in empty" 'echo "stand-in empty" >&2'
later "job: more steps than the bound" "job: more than 8 steps" 'echo "echo more"'
# The host must refuse any job stream but the exact one. Stand-in tools replace the build and the VM, which
# returns a chosen stream; the first case proves that they pass the right one.
setup ln -sf "$smoke/../debug/wsr" "$tree/target/debug/wsr"
# First, in a real guest: a step killed without passing the output bound must also send no frame.
setup sed 's/- run: echo "step one.*/- run: kill -9 $$/' "$here/workflow.yml" > "$tree/tools/guest-smoke/workflow.yml"
out=$("$tree/tools/guest-smoke/run.sh" job 2>&1)
code=$?
if [ "$code" = 1 ] && printf '%s\n' "$out" | grep -qxF "console: kernel ran /init and it started" &&
    printf '%s\n' "$out" | grep -qxF "job stream: frame 1 missing or truncated"; then
    echo "ok: killed step sends no frame"
else
    printf 'FAIL: killed step exit %s\n%s\n' "$code" "$out"
    status=1
fi
setup cp "$here/workflow.yml" "$tree/tools/guest-smoke/workflow.yml"
# shellcheck disable=SC2016 # The stand-in expands these, not this script.
{ printf '#!/bin/sh\nwhile [ "$1" != -o ]; do shift; done\ncp "%s/vm" "$2"\n' "$scratch" > "$scratch/bin/zig" &&
    cp "$scratch/bin/zig" "$scratch/bin/swiftc" &&
    cat > "$scratch/vm" << EOF; } || { echo "FAIL: setup: stand-in build and VM"; exit 1; }
#!/bin/sh
printf 'Run /init as init process\nwsr guest smoke: init started\n' > "\$3/console.log"
cp "$scratch/stream" "\$3/result.bin"
EOF
setup chmod +x "$scratch/vm"
# stream NAME CODE REASON BYTES: BYTES is a printf format; REASON must appear in the output.
stream() {
    # shellcheck disable=SC2059 # The fixed frames are the format: their escapes are the bytes.
    setup printf "$4" > "$scratch/stream"
    out=$(PATH="$scratch/bin:$PATH" "$tree/tools/guest-smoke/run.sh" job 2>&1)
    code=$?
    if [ "$code" = "$2" ] && printf '%s\n' "$out" | grep -qxF -e "$3"; then
        echo "ok: job stream $1"
    else
        printf 'FAIL: job stream %s exit %s\n%s\n' "$1" "$code" "$out"
        status=1
    fi
}
one='WSR\001\000\000\000\000\023\000\000\000\000step one uid 65534\n'
two='WSR\001\035\000\000\000\046\000\000\000\020step two: total 21\nfrom Linux aarch64\nstep two stderr\n'
stream exact 0 "frame: exact expected bytes" "$one$two"
stream "missing a frame" 1 "job stream: frame 2 missing or truncated" "$one"
stream "missing its last byte" 1 "job stream: frame 2 missing or truncated" "$one${two%??}"
stream "with an extra frame" 1 "job stream: bytes after the last expected frame" "$one$two$one"
stream "with a trailing byte" 1 "job stream: bytes after the last expected frame" "$one${two}x"
stream "with a changed byte" 1 "frame: differs from the expected bytes" "$one${two%??}x"
exit $status
