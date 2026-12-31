//! Opt-in boots of the pinned guest through [`BootFiles::run_helper`] (WSR-04), ARM64 macOS only.
//! They need the files `tools/guest-smoke/run.sh prepare` caches; run them with
//! `cargo test -p wsr-sandbox --test vm_boot -- --ignored`. They assume no other VM starts meanwhile:
//! one would make the "exactly one new VM service" checks fail. The `ubuntu_` tests boot the pinned
//! Ubuntu guest (D-038 (d)) through [`BootFiles::run_ubuntu_helper`]. If its image is missing from the same
//! cache, [`wsr_sandbox::ensure_ubuntu_image`] downloads the archive to a temporary file and caches the image.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::collections::BTreeMap;
use std::io::{Read, Seek};
use std::num::NonZeroUsize;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use wsr_sandbox::StepShell::{Bash, BashDefault, Sh};
use wsr_sandbox::{BootFiles, HelperOutcome, KERNEL_SHA256, StepShell, UBUNTU_IMAGE_SHA256};

/// One VM at a time, so each test can tell its own VM service from the other's.
static VM: Mutex<()> = Mutex::new(());

fn stage(scripts: &[&str]) -> BootFiles {
    stage_padded(scripts, 0)
}

/// [`stage`], with a `newc` archive holding one zero-filled `pad` file of `pad` bytes, if any, between
/// the base image and the scripts.
fn stage_padded(scripts: &[&str], pad: usize) -> BootFiles {
    let cache = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/guest-smoke/cache");
    let prepare = "run tools/guest-smoke/run.sh prepare first";
    let kernel = cache.join("kata-4.4.0-vmlinux-6.18.62-211");
    let kernel = wsr_sandbox::read_pinned_file(&kernel, KERNEL_SHA256, 18_883_072)
        .unwrap_or_else(|error| panic!("guest kernel: {error}; {prepare}"));
    let userland = cache.join("alpine-minirootfs-3.25.1-aarch64.tar.gz");
    let mut image = wsr_sandbox::base_image_from_archive(&userland)
        .unwrap_or_else(|error| panic!("guest userland: {error}; {prepare}"));
    if pad > 0 {
        image.resize(image.len().next_multiple_of(4), 0);
        for (name, mode, size) in [("pad", 0o100_444, pad), ("TRAILER!!!", 0, 0)] {
            // `newc`: magic, then ino, mode, uid, gid, nlink, mtime, filesize, four device numbers,
            // namesize and check, each as 8 hex digits; name and data are each padded to 4 bytes.
            let fields = [0, mode, 0, 0, 1, 0, size, 0, 0, 0, 0, name.len() + 1, 0];
            image.extend(b"070701");
            image.extend(fields.iter().flat_map(|f| format!("{f:08x}").into_bytes()));
            image.extend(name.bytes().chain([0]));
            image.resize(image.len().next_multiple_of(4) + size, 0);
            image.resize(image.len().next_multiple_of(4), 0);
        }
    }
    wsr_sandbox::append_job_scripts(&mut image, scripts).unwrap();
    let helper = wsr_sandbox::vm_helper().expect("no signed VM helper in this build");
    BootFiles::stage(&kernel, &image, helper).unwrap()
}

/// CPU seconds of each running Virtualization.framework VM service, by process ID.
fn services() -> BTreeMap<u32, f64> {
    // A file, not a pipe: macOS has no `pipe2`, so a helper that another thread spawns before Rust marks
    // a new pipe close-on-exec inherits its write end, and reading the listing then waits for the helper.
    let mut file = tempfile::tempfile().unwrap();
    let status = Command::new("/bin/ps")
        .args(["-Aww", "-o", "pid=,time=,comm="])
        .stdout(file.try_clone().unwrap())
        .status()
        .unwrap();
    let mut list = String::new();
    file.rewind().unwrap();
    file.read_to_string(&mut list).unwrap();
    // Otherwise a failed listing would look like a stopped VM.
    assert!(status.success() && !list.is_empty(), "{status}: {list:?}");
    let mut found = BTreeMap::new();
    for line in list.lines() {
        // The executable path, the last field, may contain spaces.
        let Some((pid, rest)) = line.trim_start().split_once(' ') else {
            continue;
        };
        let Some((time, path)) = rest.trim_start().split_once(' ') else {
            continue;
        };
        let name = Path::new(path.trim_start()).file_name();
        if name.is_some_and(|name| name == "com.apple.Virtualization.VirtualMachine") {
            // `[[hours:]minutes:]seconds.hundredths`.
            let cpu = time.split(':').fold(0.0, |total, part| {
                total * 60.0 + part.parse::<f64>().unwrap()
            });
            found.insert(pid.parse().unwrap(), cpu);
        }
    }
    found
}

/// Whether `ps` still lists `pid`, whatever its command.
fn listed(pid: u32) -> bool {
    let ps = Command::new("/bin/ps")
        .args(["-o", "pid=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    match ps.status.code() {
        Some(0) => true,
        Some(1) if ps.stdout.is_empty() => false,
        _ => panic!("{ps:?}"),
    }
}

/// One run: its outcome, how long it took, when the helper returned, when the last listing that
/// finished before that return started, and for each VM service not running before, its CPU
/// seconds and the start of the last listing that included it.
struct Run {
    outcome: HelperOutcome,
    elapsed: Duration,
    returned: Instant,
    last: Instant,
    seen: BTreeMap<u32, (f64, Instant)>,
}

/// Runs the job through `run_helper`; see [`watch`].
fn run(files: &BootFiles, steps: usize, deadline: Duration) -> Run {
    watch(deadline, || {
        files
            .run_helper(NonZeroUsize::new(steps).unwrap(), deadline)
            .unwrap()
    })
}

/// Runs `job`, listing VM services every 50 ms. The watcher also stops 5 s after the deadline,
/// so a panic in `job` cannot hang the test.
fn watch(deadline: Duration, job: impl FnOnce() -> HelperOutcome) -> Run {
    let before = services();
    let done = AtomicBool::new(false);
    let start = Instant::now();
    thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            let (mut seen, mut last) = (BTreeMap::new(), start);
            while !done.load(Ordering::Relaxed)
                && start.elapsed() < deadline + Duration::from_secs(5)
            {
                let at = Instant::now();
                for (pid, cpu) in services() {
                    if !before.contains_key(&pid) {
                        seen.insert(pid, (cpu, at));
                    }
                }
                if !done.load(Ordering::Relaxed) {
                    last = at;
                }
                thread::sleep(Duration::from_millis(50));
            }
            (seen, last)
        });
        let outcome = job();
        let returned = Instant::now();
        done.store(true, Ordering::Relaxed);
        let (seen, last) = watcher.join().unwrap();
        let elapsed = returned - start;
        Run {
            outcome,
            elapsed,
            returned,
            last,
            seen,
        }
    })
}

/// The one new VM service this run saw, which must exit within 5 s of the helper's return.
fn sole_service_exits(run: &Run) -> (u32, f64, Instant) {
    let [(&pid, &(cpu, at))] = run.seen.iter().collect::<Vec<_>>()[..] else {
        panic!("expected exactly one new VM service, saw {:?}", run.seen);
    };
    while listed(pid) {
        assert!(
            run.returned.elapsed() < Duration::from_secs(5),
            "VM service {pid} still running"
        );
        thread::sleep(Duration::from_millis(50));
    }
    // A late poll may first see the service gone after the bound; the loop's check alone would miss it.
    let gone = run.returned.elapsed();
    assert!(
        gone < Duration::from_secs(5),
        "VM service {pid} gone after {gone:?}"
    );
    (pid, cpu, at)
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn helper_boots_the_guest_and_returns_its_frames() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let files = stage(&["echo one\n", "busybox uname -sm\necho two >&2\n"]);
    let run = run(&files, 2, Duration::from_secs(15));
    // Two WSR v1 frames, as wsr-shell documents them: exit code 0, then big-endian log lengths.
    let frames = b"WSR\x01\x00\x00\x00\x00\x04\x00\x00\x00\x00one\n\
        WSR\x01\x00\x00\x00\x00\x0e\x00\x00\x00\x04Linux aarch64\ntwo\n";
    assert_eq!(run.outcome, HelperOutcome::Stopped(frames.to_vec()));
    sole_service_exits(&run);
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn signal_keeps_only_finished_steps_and_stops_the_job() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // Synthetic guest scripts only. Starting the third step would time out the job.
    let files = stage(&[
        "echo one\necho two >&2\n",
        "echo hidden\necho hidden >&2\nkill -9 $$\n",
        "while :; do :; done\n",
    ]);
    let run = run(&files, 3, Duration::from_secs(15));
    sole_service_exits(&run);
    let bytes = b"WSR\x01\x00\x00\x00\x00\x04\x00\x00\x00\x04one\ntwo\nWSR-SIGNAL-v1";
    assert_eq!(run.outcome, HelperOutcome::Stopped(bytes.to_vec()));
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn missing_second_script_is_a_setup_failure_even_though_init_kills_the_child() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let run = run(&stage(&["echo one\n"]), 2, Duration::from_secs(15));
    sole_service_exits(&run);
    assert_eq!(run.outcome, HelperOutcome::Stopped(Vec::new()));
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn eight_steps_fill_both_streams() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // Literal echo scripts for 1 MiB of logs would exceed the 1 MiB script budget.
    let out = "x".repeat(255);
    let err = "y".repeat(255);
    let script =
        format!("i=0; while [ $i -lt 256 ]; do echo {out}; echo {err} >&2; i=$((i+1)); done\n");
    let files = stage(&[script.as_str(); 8]);
    let run = run(&files, 8, Duration::from_secs(15));
    sole_service_exits(&run);
    let HelperOutcome::Stopped(bytes) = run.outcome else {
        panic!("full job failed: {:?}", run.outcome);
    };
    let mut frame = b"WSR\x01\x00\x00\x01\x00\x00\x00\x01\x00\x00".to_vec();
    frame.extend(format!("{out}\n").repeat(256).bytes());
    frame.extend(format!("{err}\n").repeat(256).bytes());
    assert_eq!(bytes.len(), 1_048_680);
    assert!(bytes == frame.repeat(8));
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn deadline_kill_stops_the_vm() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let files = stage(&["while :; do :; done\n"]);
    // The helper's own watchdog, 11 s for this deadline, fires only after the kill.
    let run = run(&files, 1, Duration::from_secs(6));
    assert_eq!(run.outcome, HelperOutcome::TimedOut);
    assert!(
        run.elapsed < Duration::from_secs(8),
        "killed after {:?}",
        run.elapsed
    );
    let (pid, cpu, at) = sole_service_exits(&run);
    // Alive up to the kill: the last listing that finished before the helper returned, begun under
    // 1 s before that return, still included it. A later listing may miss a VM already stopping.
    let (seen, last) = (run.returned - at, run.returned - run.last);
    assert!(
        at >= run.last && last < Duration::from_secs(1),
        "VM service {pid} last seen {seen:?}, last full listing {last:?} before the return"
    );
    // An idle or still booting guest uses little CPU; only the looping step keeps its vCPU busy.
    assert!(cpu >= 3.0, "VM service {pid} used only {cpu} s of CPU");
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn deadline_past_twenty_seconds_is_honored() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let files = stage(&["while :; do :; done\n"]);
    let run = run(&files, 1, Duration::from_secs(25));
    assert_eq!(
        run.outcome,
        HelperOutcome::TimedOut,
        "after {:?}",
        run.elapsed
    );
    let elapsed = run.elapsed.as_secs_f64();
    assert!((25.0..27.0).contains(&elapsed), "killed after {elapsed} s");
    sole_service_exits(&run);
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn orphaned_helper_stops_its_guest_after_seconds() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let files = stage(&["while :; do :; done\n"]);
    let out = files.kernel().with_file_name("out");
    std::fs::create_dir(&out).unwrap();
    // Run directly, as if `wsr` had died: only the helper's own watchdog should stop the guest.
    let run = watch(Duration::from_secs(3), || {
        let mut helper = Command::new(files.helper())
            .args([files.kernel(), files.initramfs(), out])
            .args(["job 1", "3", "256"])
            .env_clear()
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        // Well past the 6 s limit below. A watchdog that never fires must not hang the test or
        // leave a busy VM behind, so past the bound the test tries to stop the helper it started.
        let bound = Duration::from_secs(10);
        let spawned = Instant::now();
        let status = loop {
            if let Ok(Some(status)) = helper.try_wait() {
                break status;
            }
            if spawned.elapsed() >= bound {
                helper
                    .kill()
                    .expect("failed to kill helper after it was not seen to exit in time");
                helper.wait().unwrap();
                panic!("helper not seen to exit within {bound:?}");
            }
            thread::sleep(Duration::from_millis(10));
        };
        HelperOutcome::Failed(status.code())
    });
    assert_eq!(run.outcome, HelperOutcome::Failed(Some(124)));
    let elapsed = run.elapsed.as_secs_f64();
    assert!((3.0..6.0).contains(&elapsed), "stopped after {elapsed} s");
    let (pid, cpu, _) = sole_service_exits(&run);
    assert!(cpu >= 1.0, "VM service {pid} used only {cpu} s of CPU");
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn guest_step_exports_only_the_expected_environment() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // Cargo sets this for every test process; `set_var` would need unsafe code.
    let marker = std::env::var("CARGO_MANIFEST_DIR").expect("the host marker is not set");
    assert!(!marker.is_empty());
    let files = stage(&["export -p\n"]);
    let run = run(&files, 1, Duration::from_secs(15));
    sole_service_exits(&run);
    let HelperOutcome::Stopped(bytes) = run.outcome else {
        panic!("job failed: {:?}", run.outcome);
    };
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        !text.contains("CARGO_MANIFEST_DIR") && !text.contains(&marker),
        "{text:?}"
    );
    // `sh_env` in tools/guest-smoke/init.c gives the step only `PATH=/bin`. BusyBox ash itself exports
    // `PWD` and `SHLVL` at startup. One frame: exit 0, 51 stdout bytes, no stderr.
    let frame = b"WSR\x01\x00\x00\x00\x00\x33\x00\x00\x00\x00\
        export PATH='/bin'\nexport PWD='/'\nexport SHLVL='1'\n";
    assert_eq!(bytes, frame);
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn a_write_past_the_log_cap_kills_the_shell_with_sigxfsz() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // PID 1 discards a step's output once a stream reaches the cap, so the child's status is encoded
    // as finish or timeout: only status 153 (128 + SIGXFSZ) lets the step end. A child that ignored
    // the signal would see EFBIG, and `-e` would end it with another status, so the step would loop.
    let script = format!(
        "status=0\nsh -e -c 'echo {}; echo more' || status=$?\n[ \"$status\" = 153 ] || while :; do :; done\n",
        "x".repeat(65_536)
    );
    let files = stage(&[script.as_str()]);
    let run = run(&files, 1, Duration::from_secs(15));
    sole_service_exits(&run);
    // The overflow header: no code, 65,537 stdout bytes, no stderr bytes.
    let header = b"WSR\x01\x00\x00\x01\x00\x01\x00\x00\x00\x00";
    assert_eq!(
        run.outcome,
        HelperOutcome::Stopped(header.to_vec()),
        "after {:?}",
        run.elapsed
    );
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn an_initramfs_the_size_of_ubuntus_runs_with_1_gib_but_not_256_mib() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // A synthetic Alpine payload, not Ubuntu: it shows only that 1 GiB unpacks and runs an initramfs at
    // least as large as the pinned Ubuntu base image (101,299,064 bytes, D-038), before the startup
    // program and scripts that a real Ubuntu job appends.
    let pad = 101_299_064;
    let deadline = Duration::from_secs(15);
    let frame = b"WSR\x01\x00\x00\x00\x00\x04\x00\x00\x00\x00one\n";
    type Helper = fn(&BootFiles, NonZeroUsize, Duration) -> std::io::Result<HelperOutcome>;
    let runs: [(Helper, &[u8]); 2] = [
        // At 256 MiB the guest stopped on its own with no frame in every observed run; the cause was
        // not established.
        (BootFiles::run_helper, b""),
        (BootFiles::run_ubuntu_helper, frame),
    ];
    for (helper, expected) in runs {
        let files = stage_padded(&["echo one\n"], pad);
        assert!(std::fs::metadata(files.initramfs()).unwrap().len() >= pad as u64);
        let run = watch(deadline, || {
            helper(&files, NonZeroUsize::MIN, deadline).unwrap()
        });
        sole_service_exits(&run);
        let outcome = HelperOutcome::Stopped(expected.to_vec());
        assert_eq!(run.outcome, outcome, "after {:?}", run.elapsed);
    }
}

/// Boots an Ubuntu job of `scripts` through `run_ubuntu_helper` with a 60 s deadline, checks that the call ends
/// within 70 s, its VM service exits and the cached base image still matches its pin, and returns the outcome.
fn run_ubuntu(scripts: &[&str]) -> HelperOutcome {
    run_ubuntu_with_console(scripts).0
}

/// [`run_ubuntu`], also returning the guest's kernel console, which the helper writes beside its results
/// when it finishes; `None` if it did not, as after a deadline kill.
fn run_ubuntu_with_console(scripts: &[&str]) -> (HelperOutcome, Option<String>) {
    let steps: Vec<_> = scripts.iter().map(|script| (Sh, *script)).collect();
    run_ubuntu_steps(&steps, &[])
}

/// [`run_ubuntu`] for steps that each name their shell.
fn run_ubuntu_shells(steps: &[(StepShell, &str)]) -> HelperOutcome {
    run_ubuntu_steps(steps, &[]).0
}

fn run_ubuntu_steps(
    steps: &[(StepShell, &str)],
    env: &[BTreeMap<String, String>],
) -> (HelperOutcome, Option<String>) {
    let cache = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/guest-smoke/cache");
    let kernel = cache.join("kata-4.4.0-vmlinux-6.18.62-211");
    let kernel =
        wsr_sandbox::read_pinned_file(&kernel, KERNEL_SHA256, 18_883_072).unwrap_or_else(|error| {
            panic!("guest kernel: {error}; run tools/guest-smoke/run.sh prepare")
        });
    let mut image = wsr_sandbox::ensure_ubuntu_image(&cache).unwrap();
    wsr_sandbox::append_ubuntu_job(&mut image, steps, env).unwrap();
    let helper = wsr_sandbox::vm_helper().expect("no signed VM helper in this build");
    let files = BootFiles::stage(&kernel, &image, helper).unwrap();
    let (count, deadline) = (
        NonZeroUsize::new(steps.len()).unwrap(),
        Duration::from_secs(60),
    );
    let run = watch(deadline, || {
        files.run_ubuntu_helper(count, deadline).unwrap()
    });
    // D-036's bounded teardown; `elapsed` is the helper call alone, from before boot to its return.
    assert!(
        run.elapsed < deadline + Duration::from_secs(10),
        "after {:?}",
        run.elapsed
    );
    sole_service_exits(&run);
    let cached = cache.join(format!("sha256-{UBUNTU_IMAGE_SHA256}"));
    wsr_sandbox::read_pinned_file(&cached, UBUNTU_IMAGE_SHA256, 101_299_064)
        .expect("the cached Ubuntu image no longer matches its pin");
    let console = std::fs::read(files.kernel().with_file_name("out").join("console.log"));
    let console = console
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    (run.outcome, console)
}

/// Decodes a stream of whole WSR v1 frames into each step's exit code, stdout and stderr.
fn frames(outcome: HelperOutcome) -> Vec<(u8, String, String)> {
    let HelperOutcome::Stopped(bytes) = outcome else {
        panic!("job failed: {outcome:?}");
    };
    let (mut at, mut decoded) = (0, Vec::new());
    while at < bytes.len() {
        assert!(
            bytes[at..].starts_with(b"WSR\x01") && bytes.len() >= at + 13,
            "{bytes:?}"
        );
        let len = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        let (out, err) = (len(at + 5), len(at + 9));
        assert!(bytes.len() - at - 13 >= out + err, "cut short: {bytes:?}");
        let log =
            |from: usize, n: usize| String::from_utf8(bytes[from..from + n].to_vec()).unwrap();
        decoded.push((bytes[at + 4], log(at + 13, out), log(at + 13 + out, err)));
        at += 13 + out + err;
    }
    decoded
}

/// `tools/guest-smoke/init.c`'s overflow record: no code, `LOG_MAX + 1` stdout bytes, no stderr.
const OVERFLOW: &[u8] = b"WSR\x01\x00\x00\x01\x00\x01\x00\x00\x00\x00";

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_job_runs_as_runner_on_a_root_its_steps_share() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // `/tmp` is 1777 in the archive and on the root: PID 1 mounts only `/dev` and `/proc`.
    // `yes` makes "wsr\n" 32,768 times.
    let one = "cat /etc/os-release\nyes wsr | head -c 131072 > /tmp/marker\n";
    let two = "wc -c < /tmp/marker\nyes wsr | head -c 131072 | cmp - /tmp/marker\nid -un\nid -u\nid -g\n\
        grep '^runner:' /etc/passwd\nstat -f -c %T /\nstat -c '%u:%g %a' /\nif touch /probe; then exit 9; fi\n";
    // `tar -xzOf ubuntu-base-24.04.5-base-arm64.tar.gz ./usr/lib/os-release`; `/etc/os-release` links to it.
    let os_release = "PRETTY_NAME=\"Ubuntu 24.04.5 LTS\"\nNAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\n\
        VERSION=\"24.04.5 LTS (Noble Numbat)\"\nVERSION_CODENAME=noble\nID=ubuntu\nID_LIKE=debian\n\
        HOME_URL=\"https://www.ubuntu.com/\"\nSUPPORT_URL=\"https://help.ubuntu.com/\"\n\
        BUG_REPORT_URL=\"https://bugs.launchpad.net/ubuntu/\"\n\
        PRIVACY_POLICY_URL=\"https://www.ubuntu.com/legal/terms-and-policies/privacy-policy\"\n\
        UBUNTU_CODENAME=noble\nLOGO=ubuntu-logo\n";
    assert_eq!(os_release.len(), 400);
    // UID, GID and the passwd entry are the ones `init.c` adds.
    let checks =
        "131072\nrunner\n1001\n1001\nrunner:x:1001:1001::/home/runner:/bin/bash\ntmpfs\n0:0 755\n";
    let refused = "touch: cannot touch '/probe': Permission denied\n";
    let expected = [(0, os_release, ""), (0, checks, refused)];
    let expected = expected.map(|(code, out, err)| (code, out.to_string(), err.to_string()));
    assert_eq!(frames(run_ubuntu(&[one, two])), expected);
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_job_runs_programs_created_by_an_earlier_step() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let create = "umask 077\n\
        printf '%s\\n' '#!/bin/sh' 'echo script ran' > \"$HOME/job-script\"\n\
        cp /usr/bin/id \"$HOME/job-id\"\n\
        if \"$HOME/job-script\"; then exit 1; else printf 'before chmod: %s\\n' \"$?\"; fi\n\
        chmod u+x \"$HOME/job-script\" \"$HOME/job-id\"\n";
    let run = "\"$HOME/job-script\"\n\"$HOME/job-id\" -u\n";
    let refused = "/script.1: 4: /home/runner/job-script: Permission denied\n";
    let expected = [
        (0, "before chmod: 126\n", refused),
        (0, "script ran\n1001\n", ""),
    ];
    let expected = expected.map(|(code, out, err)| (code, out.to_string(), err.to_string()));
    assert_eq!(frames(run_ubuntu(&[create, run])), expected);
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_logs_take_65536_bytes_per_stream_and_refuse_one_more() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let log = "x".repeat(65_536);
    for (redirect, stdout, stderr) in [("", log.as_str(), ""), (" >&2", "", log.as_str())] {
        let fill = |n: usize| format!("head -c {n} /dev/zero | tr '\\0' x{redirect}\n");
        let expected = vec![(0, stdout.to_string(), stderr.to_string())];
        assert_eq!(
            frames(run_ubuntu(&[&fill(65_536)])),
            expected,
            "{redirect:?}"
        );
        let over = run_ubuntu(&[&fill(65_537)]);
        assert_eq!(
            over,
            HelperOutcome::Stopped(OVERFLOW.to_vec()),
            "{redirect:?}"
        );
    }
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_overflow_after_a_step_keeps_that_steps_frame() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let outcome = run_ubuntu(&["echo one\n", "head -c 65537 /dev/zero >&2\n"]);
    let mut bytes = b"WSR\x01\x00\x00\x00\x00\x04\x00\x00\x00\x00one\n".to_vec();
    bytes.extend(OVERFLOW);
    assert_eq!(outcome, HelperOutcome::Stopped(bytes));
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_proc_works_for_runner_but_refuses_kernel_settings() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // `free` runs in a plain assignment, so `sh -e` stops the step if it fails; a pipeline would hide that.
    let step = "grep ' /proc ' /proc/self/mounts\n\
        report=$(free)\necho \"$report\" | head -n 1 | tr -s ' '\n\
        echo \"$report\" | sed -n 2p | cut -d ' ' -f 1\ndf --output=target /\n\
        grep -E '^(Uid|CapEff|NoNewPrivs):' /proc/self/status\n\
        stat -c '%U:%G %a' /proc/sys/vm/drop_caches /proc/sys/kernel/hostname\n\
        before=$(cat /proc/sys/kernel/hostname)\n\
        if printf wsr | tee /proc/sys/kernel/hostname > /dev/null; then exit 9; fi\n\
        [ -n \"$before\" ]\n[ \"$(cat /proc/sys/kernel/hostname)\" = \"$before\" ]\n\
        if test -w /proc/sys/vm/drop_caches; then exit 8; fi\n";
    let out = "proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0\n\
        \x20total used free shared buff/cache available\nMem:\nMounted on\n/\n\
        Uid:\t1001\t1001\t1001\t1001\nCapEff:\t0000000000000000\nNoNewPrivs:\t1\n\
        root:root 200\nroot:root 644\n";
    let err = "tee: /proc/sys/kernel/hostname: Permission denied\n";
    let expected = vec![(0, out.to_string(), err.to_string())];
    assert_eq!(frames(run_ubuntu(&[step])), expected);
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_step_has_descriptors_0_to_3_and_root_only_consoles() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // D-036's device-access row, step 2 exactly. Descriptor 3 is `ls`'s own directory handle.
    let step =
        "ls /proc/self/fd; stat -c '%U:%G %a' /dev/hvc0 /dev/hvc1 /dev/console; ls /proc/1/fd\n";
    let out = "0\n1\n2\n3\nroot:root 600\nroot:root 600\nroot:root 600\n";
    let err = "ls: cannot open directory '/proc/1/fd': Permission denied\n";
    let expected = [(0, "ok\n", ""), (2, out, err)];
    let expected = expected.map(|(code, out, err)| (code, out.to_string(), err.to_string()));
    assert_eq!(frames(run_ubuntu(&["echo ok\n", step])), expected);
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_step_cannot_write_a_frame_to_the_result_port() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // dash names the script PID 1 runs, `/script.2`, and its line; the failed redirection exits 2.
    let err = "/script.2: 1: cannot create /dev/hvc1: Permission denied\n";
    let expected = [(0, "ok\n", ""), (2, "", err)];
    let expected = expected.map(|(code, out, err)| (code, out.to_string(), err.to_string()));
    let step = "printf 'WSR\\001' > /dev/hvc1\n";
    assert_eq!(frames(run_ubuntu(&["echo ok\n", step])), expected);
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_memory_hog_is_killed_by_the_guest_kernel() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // D-036's memory row, step 2 exactly. dash reports perl's SIGKILL as 137 and prints `Killed`.
    let step = "echo start; perl -e 'push @a, \"x\" x 1e6 while 1'\n";
    let (outcome, console) = run_ubuntu_with_console(&["echo ok\n", step]);
    let expected = [(0, "ok\n", ""), (137, "start\n", "Killed\n")];
    let expected = expected.map(|(code, out, err)| (code, out.to_string(), err.to_string()));
    assert_eq!(frames(outcome), expected);
    // Evidence that perl itself ran: the kernel's out-of-memory killer names it, as the runner.
    let console = console.expect("no console log");
    let killed = console.lines().any(|line| {
        line.contains("Out of memory: Killed process ")
            && line.contains(" (perl) total-vm:")
            && line.contains(" UID:1001 ")
    });
    assert!(killed, "no out-of-memory kill of perl in:\n{console}");
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_fork_bomb_overflows_its_log() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // D-036's process row, step 2 exactly. The overflow is the evidence that `b` ran: the step writes
    // 6 bytes before it, and an overflow needs over 65,536 in one stream. A diagnostic copy that kept
    // only the bomb's stderr saw dash's `/script.2: 1: Cannot fork` lines.
    let step = "echo start; b() { b | b; }; b\n";
    let mut bytes = b"WSR\x01\x00\x00\x00\x00\x03\x00\x00\x00\x00ok\n".to_vec();
    bytes.extend(OVERFLOW);
    assert_eq!(
        run_ubuntu(&["echo ok\n", step]),
        HelperOutcome::Stopped(bytes)
    );
}

/// Bash's `$-`, `$BASH_VERSION`, pipefail and an array, then `env`, which is the last section.
const BASH_PROBE: &str = "echo \"version=[$BASH_VERSION]\"\na=(x y)\n[[ ${a[1]} == y ]] && echo array\n\
    echo \"opts=$-\"\nif shopt -qo pipefail; then echo pipefail=on; else echo pipefail=off; fi\n\
    echo --env--\nenv | sort\n";

/// A script of quotes, `$`, backslashes and no final newline.
const VERBATIM: &str = "echo 'it'\\''s $HOME `id` \"q\" \\\\ \\n'\necho \"dq \\\"$HOME\\\" \\\\ \\$x\"\nprintf '%s' last";

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_bash_steps_run_beside_sh_steps() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let sh_probe = "echo \"version=[$BASH_VERSION]\"\necho \"opts=$-\"\necho --env--\nenv | sort\n";
    let steps = [
        (Sh, sh_probe),
        (BashDefault, BASH_PROBE),
        (Bash, BASH_PROBE),
        // No `pipefail` here, so `false | true` passes.
        (BashDefault, "false | true\necho survived\n"),
        (Bash, VERBATIM),
    ];
    let frames = frames(run_ubuntu_shells(&steps));
    assert_eq!(frames.len(), 5);
    assert!(
        frames.iter().all(|f| f.0 == 0 && f.2.is_empty()),
        "{frames:?}"
    );
    let split = |out: &str| {
        let (head, env) = out.split_once("--env--\n").unwrap();
        let env: std::collections::BTreeSet<_> = env.lines().map(str::to_owned).collect();
        (head.to_owned(), env)
    };
    let ((sh, sh_env), (default, default_env), (bash, bash_env)) = (
        split(&frames[0].1),
        split(&frames[1].1),
        split(&frames[2].1),
    );
    assert_eq!(sh, "version=[]\nopts=e\n");
    let head =
        |pipefail| format!("version=[5.2.21(1)-release]\narray\nopts=ehB\npipefail={pipefail}\n");
    assert_eq!((default, bash), (head("off"), head("on")));
    // Bash adds only what it sets itself; both forms see the same environment.
    let added: Vec<_> = default_env.difference(&sh_env).collect();
    assert_eq!(added, ["SHLVL=1", "_=/usr/bin/env"]);
    assert_eq!(sh_env.difference(&default_env).count(), 0);
    assert_eq!(default_env, bash_env);
    assert_eq!(frames[3].1, "survived\n");
    let verbatim = "it's $HOME `id` \"q\" \\\\ \\n\ndq \"/home/runner\" \\ $x\nlast";
    assert_eq!(frames[4].1, verbatim);
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_steps_get_exactly_their_own_env() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // These would run a command, expand or end the quoting if any shell read them as code. The
    // step's shell must still start with an unusable `PATH`.
    let hostile = "a'b $HOME `id` $(id) \"q\" \\ \nlast'";
    let env = |tag: &str| {
        [
            ("HOSTILE", hostile),
            ("TAG", tag),
            ("EMPTY", ""),
            ("PATH", "/nowhere"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .into()
    };
    let show = "echo \"$TAG [${EMPTY-unset}] $PATH $HOME\"\nprintf %s \"$HOSTILE\"\n";
    let steps = [
        (Sh, show),
        (BashDefault, show),
        (Bash, show),
        (Sh, "echo \"${TAG-unset} ${HOSTILE-unset} $PATH\"\n"),
    ];
    let envs = [env("sh"), env("default"), env("bash")];
    let mut expected: Vec<_> = ["sh", "default", "bash"]
        .map(|tag| {
            (
                0,
                format!("{tag} [] /nowhere /home/runner\n{hostile}"),
                String::new(),
            )
        })
        .into();
    expected.push((
        0,
        "unset unset /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\n".to_owned(),
        String::new(),
    ));
    assert_eq!(frames(run_ubuntu_steps(&steps, &envs).0), expected);
}

#[test]
#[ignore = "boots the pinned Ubuntu guest; needs tools/guest-smoke/run.sh prepare"]
fn ubuntu_bash_steps_stop_on_errors_and_report_exit_codes() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    // A failing step ends its job, so each case boots separately.
    let cases = [
        (Bash, "echo before\nfalse | true\necho after\n", 1, ""),
        (Bash, "echo before\nfalse\necho after\n", 1, ""),
        (BashDefault, "echo before\nfalse\necho after\n", 1, ""),
        (
            Bash,
            "echo before\nnosuchcmd\necho after\n",
            127,
            "/bash.1: line 2: nosuchcmd: command not found\n",
        ),
    ];
    for (shell, script, code, err) in cases {
        let expected = vec![(code, "before\n".to_string(), err.to_string())];
        assert_eq!(
            frames(run_ubuntu_shells(&[(shell, script)])),
            expected,
            "{script:?}"
        );
    }
}
