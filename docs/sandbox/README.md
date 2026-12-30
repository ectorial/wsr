# Execution backends

[D-035](../context/decisions.md#d-035--from-inspection-to-local-execution) requires a VM
boundary for system jobs on developer machines. OCI containers run inside that boundary.
Per-step grants still apply, except for the temporary exception in
[D-036](../context/decisions.md#d-036--execute-jobs-through-wsr-run-next), which plans the
first execution through `wsr run`. [D-038](../context/decisions.md#d-038--versioned-ubuntu-runner-images)
defines the subsequent move from the BusyBox fixture to Ubuntu runner images.

Today `wsr run FILE --job ID` experimentally runs one job in a guest VM on Apple silicon macOS; see the
[CLI contract](../cli/README.md#guest-commands). The developer smoke below and opt-in tests also boot a guest
there. Nothing here is isolation evidence yet.

```mermaid
flowchart LR
    R[Authorized requirements] --> C{Enforceable backend?}
    C -->|Yes| E[Execute within grants]
    C -->|No| D[Reject before workload]
```

## Current scaffold

[wsr-wasix](../../crates/wsr-wasix/src/lib.rs) contains documentation only, and
[wsr-sandbox](../../crates/wsr-sandbox/src/lib.rs) has only the guest pieces below.
There is no implemented component runtime or isolated shell executor. The legacy tier names do
not choose Wasmtime, Wasmer, WASIX, a WASI version, or a measured startup time.

`wsr-sandbox` has a pure function, `append_job_scripts`, which appends a cpio `newc` archive of a job's
ordered scripts (1 to 8, at most 1 MiB in total) to a prepared initramfs held in memory, as
`script.1` to `script.8`, mode 0444 and root-owned, after zero padding to a multiple of 4 bytes. Invalid
jobs are refused with the image unchanged. It executes nothing. `wsr run` calls its Ubuntu variant,
`append_ubuntu_job`, which first adds the Ubuntu PID 1 as `init`, before staging and booting the job; that is not isolation evidence.

`wsr-sandbox` also carries the guest's prebuilt PID 1: `guest_init` returns a stripped static ARM64 build of
[init.c](../../tools/guest-smoke/init.c), pinned by `GUEST_INIT_SHA256`, whose rustdoc gives the rebuild
command. It links musl ([notice](../../crates/wsr-sandbox/guest/COPYRIGHT-musl)) and Zig runtime code
([notice](../../crates/wsr-sandbox/guest/COPYRIGHT-zig)). The kernel, userland and PID 1 have separate pins.

`base_image` in the same crate joins that PID 1 with BusyBox and its musl loader, passed in as bytes, into an
uncompressed `newc` archive to which `append_job_scripts` can append a job: `bin`, `dev` and `lib`, the two
files, the `sh` and `sleep` links and `init`, all root-owned with zero timestamps in a fixed order. The same input gives
the same bytes. It does not check its inputs, so the caller must verify their digests. The smoke still builds its own image with `cpio`. In a one-off manual
check on one ARM64 Mac, not a repeatable test, the pinned kernel booted this image with the smoke workflow's
scripts appended: `passing` ran both steps and `smoke` stopped at step 2 with exit 29.
This is not isolation evidence.

`read_pinned_file` in the same crate returns a file's bytes only if its SHA-256 equals a given 64-character
lowercase pin and it has at most a given number of bytes. The final path component must be a regular file, not a
link or FIFO; on Unix the open uses `O_NOFOLLOW | O_NONBLOCK`, and parent directories may be links. Elsewhere a
swap between check and open is not prevented. It never downloads, and it is not
isolation evidence.

`read_tar_members` in the same crate returns the exact bytes of named regular files from an uncompressed tar stream, in
memory and within a limit per member and in total. It reads through the end marker and refuses pax and GNU extensions,
name prefixes and base-256 sizes rather than guess. A manual run on December 20, 2026, fed by `zstd` and `gzip`,
returned the pinned Kata 4.4.0 kernel digest (an 18,883,072-byte member, 103,440,384 bytes read through the end marker)
and the same Alpine busybox and loader bytes as `tar`, and refused limits one byte lower. Only the opt-in VM boot test below reads the real Alpine archive;
no automated test reads the real Kata archive. The function does not decompress or download, and it is
not isolation evidence.

`read_tar_gz_members` does the same for a gzip archive held in memory. It decompresses to the end of the gzip stream
within the total limit, so a truncated stream or a wrong checksum is refused.
It is not isolation evidence.

`base_image_from_archive` joins these: it loads a local copy of the pinned Alpine 3.25.1 archive, builds `base_image`
from its busybox and loader, and returns the image only if its SHA-256 is `BASE_IMAGE_SHA256`. A manual run on the
real archive on December 20, 2026 gave that image; ordinary tests use a small synthetic archive, and only the
opt-in VM boot test builds it from the real one. It downloads nothing.

`kernel_from_archive` does the same for the kernel in a local copy of the pinned Kata 4.4.0 archive, and returns it only
if its SHA-256 is `KERNEL_SHA256`. The `ruzstd` decoder neither compares the zstd checksum nor refuses data after the
frame, so WSR checks both; WSR also lowers its window limit from 128 MiB to the archive's 4 MiB. A manual run on the
real archive on December 20, 2026 gave the pinned kernel; automated tests use synthetic frames. It downloads nothing.

`store_guest_asset` keeps such a result on disk: it writes bytes into a directory the caller names, as `sha256-<hex>`,
through a synced temporary file in that directory and a rename. It replaces an existing file or symbolic link, and
refuses a directory there. On Unix new directories get mode at most 0700 and files at most 0600. The same user can
still change the files, so a loader must check digests.

`load_prepared_guest` returns the kernel and base image from such a directory only if both match `KERNEL_SHA256` and
`BASE_IMAGE_SHA256`. `NotPrepared` means a file is absent; any other error names the damaged or unreadable file, also
for a symbolic link or directory in its place. It never prepares or downloads. No product code calls it, and it is
not isolation evidence.

`ensure_guest` checks each cached file and fetches only missing assets. It invokes `/usr/bin/curl` with
an empty environment and configuration disabled, using fixed upstream HTTPS URLs, up to five redirects
and 180 seconds per archive. The temporary archive is bounded to its pinned size plus one probe byte.
Each archive and output must match its pin before storage. A retry reuses successful writes. A damaged
file causes an error. On Apple silicon Macs, `wsr run FILE --job ID` calls `ensure_ubuntu_guest` after validation:
the same kernel, then the Ubuntu image through `ensure_ubuntu_image`, with the same checks.

After assembly, `BootFiles::stage` writes the verified kernel and job initramfs to separate files
(mode at most 0600) in a fresh directory (at most 0700) under `/tmp`, ignoring `TMPDIR`.
The scripts never enter the asset cache. Dropping the guard attempts cleanup even on error.
A crash or failed removal can leave scripts on disk. The paths offer no protection against
the same user. On Apple silicon builds from this repository, the same directory also receives the VM
helper (mode 0500): `wsr-sandbox`'s build script compiles `crates/wsr-sandbox/helper/vm.swift` and ad hoc
signs it with `vm.entitlements`, so users need no toolchain or manual signing at run time. The smoke
uses the same files. Without `swiftc`, or unless host and target are both Apple silicon, nothing
is embedded and `wsr run` refuses setup after admission and host checks, before the guest cache or any download.
`supervise_helper` polls for an exit status until the deadline. A status first seen at or after the deadline
is reported as a timeout. If the helper is still running at the deadline, it tries to kill and reap it. A
failed kill returns an error and may leave the helper running.
`BootFiles::run_helper` runs the staged helper as `KERNEL INITRAMFS OUT "job N" SECONDS 256` with an empty environment
under that deadline and returns the raw, untrusted `result.bin` only after exit 0. A missing file or one over
the helper's 1,048,680-byte bound (1 MiB of logs plus eight 13-byte headers) is an error.
Other exits and timeouts carry no results. An exit first seen at or
after the deadline is a timeout; reaping after SIGKILL and reading the file have no time bound. The helper refuses
an unreadable kernel or initramfs before configuring a VM. `wsr run` calls `run_ubuntu_helper` with the job's `timeout-minutes`,
otherwise 5 minutes. It passes the helper a watchdog of that deadline rounded up to whole seconds plus 5 s, a
backstop if `wsr` dies; the helper refuses a missing value or one outside 1 to 305 before configuring a VM.
The last argument is the guest's memory in MiB, and the helper refuses anything but 256 or 1024 the same way.
`run_helper` passes 256. `run_ubuntu_helper` passes 1024 for the Ubuntu guest (D-038, provisional);
the opt-in `ubuntu_` tests below call it too.
The opt-in `crates/wsr-sandbox/tests/vm_boot.rs` (`cargo test -p wsr-sandbox --test vm_boot -- --ignored`,
after `run.sh prepare`) boots the pinned guest through `run_helper`. On one Apple M4 Max (December 22, 2026)
a two-step job returned its exact frames. For a deadline kill, the test observed the VM service, which launchd
starts, in the last `ps` listing before the kill (begun under 1 s earlier) and gone within 5 s of the helper
call's return; a VM that stopped by itself in the final sampling interval would look the same. That the guest
was then in its looping step is inferred from the service's CPU time. Other hosts and kills at other moments,
such as during boot, are untested.

[wsr-shell](../../crates/wsr-shell/src/lib.rs) has an experimental Rust decoder for one untrusted
Linux guest step result from a dedicated finite stream (format in its rustdoc). It refuses logs over
1 MiB before allocation and bad, truncated, unreadable or trailing input with fixed errors. Logs stay
separate raw bytes, never rendered. Its plain reads block; on Unix, a second API reads an owned
socket against an absolute deadline, rechecked before every read including end of stream, so stalled
or slowly dripping peers are refused. OS timer granularity can delay refusal slightly. Nothing
launches a guest, VM or command. `wsr verify-guest-result` decodes one captured frame from finite
stdin for offline diagnosis, without a deadline, and prints only its exit code and log byte counts.
A matching guest-side encoder writes one frame to any writer, refusing oversized logs before writing
and mapping write or flush failures to a fixed error; a partial frame must be discarded. Its caller
closes the dedicated stream for end of stream and owns any deadline. On Unix, a deadline variant
writes an owned socket, rechecking an absolute deadline before every write, then shuts down its
write side for end of stream; a stalled receiver is refused, and part or all of the frame may
already have been sent on any error. Neither proves a guest or VM.
`read_guest_job_results` decodes one job's back-to-back frames: `steps` frames, or fewer ending at the
first nonzero exit, then end of stream. Each stream is limited to 65,536 bytes (mirroring `init.c`). An
oversized header followed by end of stream marks an overflow in that step and returns the earlier results
with it; after a finished step, so does the 13-byte marker `WSR-SIGNAL-v1` for a step killed by a signal.
Any other error, including bytes after either record, returns no results. Frames carry no index, so order and authenticity are unproven; a step
controls its own logs and exit code; the caller must separately require the VM helper to have exited
successfully; there is no deadline. `wsr run` calls it only after the helper exits 0. It is not isolation evidence.

The opt-in [guest smoke](../../tools/guest-smoke/run.sh) boots one fixed synthetic Linux guest on
ARM64 macOS (Virtualization.framework, ad hoc signed helper with only the virtualization entitlement)
from a Docker-free kernel. `run.sh prepare` explicitly downloads Kata Containers 4.4.0's ARM64
`kata-static-substrate` release asset, checks its pinned SHA-256 (also verified with
`gh release verify-asset` against GitHub's immutable release attestation) and stores only its pinned
`vmlinux-6.18.62-211` under `target/`. Boots never download or fall back to Docker; they reuse that
copy offline and refuse it unless its pinned SHA-256 matches. Nothing is redistributed.
`prepare` also caches the pinned userland described below, and skips any cached file whose digest still
matches. The kernel has
no ISO9660, so the root is a disposable root-owned initramfs of static `init`, `child` and empty `dev`;
PID 1 mounts devtmpfs and remounts the root read-only, then must fail with `EROFS` to create `/probe`
on every boot before it reports its start, hangs or runs a child; otherwise it powers off unreported.
`prepare` writes only its fixed cache paths and refuses `WSR_GUEST_SMOKE_KERNEL` and
`WSR_GUEST_SMOKE_USERLAND` before any download.
PID 1 forks and execs the fixed `child` fixture once, with stdin `/dev/null` and separate
memfd stdout and stderr (64 KiB each, with `RLIMIT_FSIZE` set to 65,537 bytes to detect overflow). Before exec the
child clears supplementary groups, sets real, effective and saved gid and uid to 65534 and sets
`no_new_privs`; after redirecting stdio it closes every descriptor above 2 with Linux `close_range`
(no fallback; failure sends no frame). PID 1 stays root to report and power off. PID 1 waits for its
exit and, if normal, encodes code and raw logs as one frame on a dedicated virtio console for
`wsr verify-guest-result`, with `--expect-exit` set to the fixture's code (0, 1, 29, 37 or 43); overflow
passes no code and must still be refused as malformed. Privilege drop or exec failure, abnormal exit,
capture or console setup errors and overflow send no frame, which the host refuses. PID 1 names an overflow
on the console even if the limit's `SIGXFSZ` killed the child. No network,
share, disk, input or host workload; a 20 s watchdog, output bounds and a teardown check
apply. `test.sh` covers ok, failing, hanging, mixed, credentials, descriptors, shell, workflow, job and overflow
guests, corrupted kernel and userland copies, a missing userland and failed or empty script extraction
refused before boot, refused `prepare`
overrides and cache reuse without a download. It also rebuilds `init.c` in two directories with separate
empty caches, compares both with the committed PID 1 and checks that an altered or missing one is refused
before boot. Mixed compares the exact frame
(exit 37, distinct binary stdout and stderr) with independent expected bytes. Overflow checks that a
128 KiB write is cut at 65,537 bytes and refused without a frame; credentials has the child itself check
every id, empty groups, `no_new_privs` and `EPERM` for regaining uid or gid 0, and must exit 0 with
an exact marker frame. Descriptors plants a writable non-CLOEXEC stdout copy at descriptor 1000
before the drop; the child must find descriptors 3–1023 closed (`EBADF`) and empty stdin, then send an
exact frame with stdout and stderr markers. Evidence of fixed fixtures, not of isolation.

In `shell` mode PID 1 runs the committed [script](../../tools/guest-smoke/script.sh) as
`/bin/sh -e /script` instead of `child`, with the same privilege drop, descriptor close, limits and
capture. That matches GitHub Actions' `sh -e {0}` template for an explicit `shell: sh`; its default
shell and `bash` are not covered. The environment is only `PATH=/bin`, not PID 1's. The shell is
BusyBox from Alpine's versioned 3.25.1 aarch64 minirootfs. `prepare` checks the archive's pinned
SHA-256; when the pin was chosen, it matched Alpine's published digest and the detached signature
verified against Natanael Copa's release key (fingerprint `0482D84022F52DF1C4E7CD43293ACD0907D9495A`).
Scripts do not recheck the signature. Only `shell`, `workflow` and the job modes need the
archive: they recheck the digest, then add just `busybox`, its musl loader and the `sh` link to the initramfs, so other commands run as
`busybox NAME`. Nothing from it runs on the host. The exact frame shows expansion, arithmetic, a
pipeline, `Linux aarch64`, uid and gid 65534, separate stderr, and `-e` stopping the script with exit
43 before its last line.

`workflow` mode differs only in where `/script` comes from: `wsr run --dry-run --literal-plan
--check-linux --linux-arch arm64 --print-script smoke:2` extracts it from the committed
[workflow](../../tools/guest-smoke/workflow.yml). It refuses before building or booting if WSR fails or
prints nothing. The exact frame has the second step's output and its exit 29, not its sibling steps'.
This mode runs exactly that one step, not the rest of its job.

`job`, `job-pass` and `job-overflow` run every step of one fixed job of that workflow, in order in one boot
until a step exits nonzero. The host extracts steps the same way until WSR reports no further step; any other
failure, an empty script or over 8 steps is refused before boot. PID 1 runs each script as a fresh `/bin/sh
-e` child with the same privilege drop, limits and fresh capture files, then sends one frame per started step.
If any step cannot be started or captured, or the first is killed by a signal, it sends nothing at all. If a step
overflows, even when `SIGXFSZ` kills it, PID 1 sends the finished steps' frames, then a 13-byte header declaring 65,537
stdout bytes and no payload. If any other signal kills a later step, the 13-byte marker `WSR-SIGNAL-v1` replaces that header. The host
splits the stream by length fields, checks each frame's exit code and compares every byte. `job` stops at the
second step's exit 29, so the third sends nothing; `job-pass` runs to its last step; `job-overflow` keeps its
first step's frame, then that header. `job-builtins` and `job-builtin-false` run only these builtin
lines (`true`, `false`, `exit N`, `echo TEXT`, ` >&2`) and check that they are shell builtins: `/bin`
holds only `busybox` and `sh`. `job-unresolved` deliberately runs `id`, which exits 127 as not found. The host's refusal of a missing or truncated frame, an extra frame, a trailing byte and a changed byte is
tested only against a stand-in VM that returns a chosen stream, not a real guest. Steps share no workspace,
environment or outputs, and background processes a step leaves are not stopped before the next step, which has
the same uid. No other workflow, job or step can be chosen, and the harness calls `wsr run` only for
previews, not to run jobs. This is a developer smoke on ARM64 macOS, not isolation evidence, Linux-host support or GitHub compatibility.

The smoke needs `zig` (for `child.c`; `test.sh` needs exactly 0.17.1 to rebuild PID 1), a prior `cargo build --locked -p wsr` and, for preparation only, `curl` and `zstd`;
scratch, caches, the kernel and the userland stay in `target/`.

## Accepted design — planned

The Component Model is a core security boundary with typed, explicitly authorized host interfaces.
Ordinary tools use an isolated Linux system backend. Both paths must enforce their stated contracts;
execution is rejected when required restrictions cannot be enforced. Assume malicious workloads.

D-024 selects Bun for compatible GHA JavaScript actions inside the system backend. Bun and child
processes require the same enforced grants and lifecycle limits as other system tools. QuickJS is
not required, and a failing action is not retried under Node or broader permissions. Bun versions,
provisioning, and optional executable bundling remain open; see the [GHA design](../provider/gha/README.md).

Linux jobs run from macOS and Linux machines first. VM-backed Linux execution is needed on macOS;
[D-035](../context/decisions.md#d-035--from-inspection-to-local-execution) requires a VM boundary on developer
hosts, so container-only isolation does not qualify; the concrete Linux-host backend and runtime are open. An explicit broad-access compatibility
profile is accepted, with scope/syntax still unsettled. It never activates automatically.

The supervisor maintains explicit shared job state; step-specific isolation does not erase declared
state or confer trust on shared files. Consult [the security model](../security/README.md) and
[PLAN.md](../context/decisions.md) before implementing a backend or advertising a guarantee.
