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
# A later step's capture error withholds the finished first step's frame too.
expect job-overflow 1 "$(job_boot overflow 2)
console: guest refused output over bound; no frame
guest result: refused
$gone"
expect overflow 1 "kernel sha256: verified
vm state: stopped
console: kernel ran /init and it started
console: guest refused output over bound; no frame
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
# Workflow and job modes must refuse a failed or empty extraction before anything is built or booted. The
# workflow has no override, so these run a scratch copy of the harness; zig and swiftc only record.
tree=$scratch/tree
setup mkdir -p "$tree/tools" "$tree/target/debug" "$tree/target/guest-smoke"
setup cp -R "$here" "$tree/tools/guest-smoke"
setup ln -s "$smoke/cache" "$tree/target/guest-smoke/cache"
for tool in zig swiftc; do
    printf '#!/bin/sh\ntouch "%s/built"\nexit 1\n' "$scratch" > "$scratch/bin/$tool" ||
        { echo "FAIL: setup: $tool recorder"; exit 1; }
    setup chmod +x "$scratch/bin/$tool"
done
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
exit $status
