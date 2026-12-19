# Fixed guest script for the smoke's shell mode: PID 1 runs it as `/bin/sh -e /script`, never the host.
# run.sh compares its exact output and exit code 43; -e must stop it before the last line.
word=$(echo llehs | busybox rev)
echo "$word $((6 * 7))"
echo "$(busybox uname -sm) $(busybox id -u):$(busybox id -g)"
echo "PATH=$PATH HOME=${HOME-unset}"
echo "script stderr" >&2
(exit 43)
echo "never printed"
