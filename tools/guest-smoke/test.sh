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
exit $status
