//! Opt-in boots of the pinned guest through [`BootFiles::run_helper`] (WSR-04), ARM64 macOS only.
//! They need the files `tools/guest-smoke/run.sh prepare` caches; run them with
//! `cargo test -p wsr-sandbox --test vm_boot -- --ignored`.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use wsr_sandbox::{BootFiles, HelperOutcome, KERNEL_SHA256};

/// One VM at a time, so each test can tell its own VM service from the other's.
static VM: Mutex<()> = Mutex::new(());

fn stage(scripts: &[&str]) -> BootFiles {
    let cache = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/guest-smoke/cache");
    let prepare = "run tools/guest-smoke/run.sh prepare first";
    let kernel = cache.join("kata-4.4.0-vmlinux-6.18.62-211");
    let kernel = wsr_sandbox::read_pinned_file(&kernel, KERNEL_SHA256, 18_883_072)
        .unwrap_or_else(|error| panic!("guest kernel: {error}; {prepare}"));
    let userland = cache.join("alpine-minirootfs-3.25.1-aarch64.tar.gz");
    let mut image = wsr_sandbox::base_image_from_archive(&userland)
        .unwrap_or_else(|error| panic!("guest userland: {error}; {prepare}"));
    wsr_sandbox::append_job_scripts(&mut image, scripts).unwrap();
    let helper = wsr_sandbox::vm_helper().expect("no signed VM helper in this build");
    BootFiles::stage(&kernel, &image, helper).unwrap()
}

/// CPU seconds of each running Virtualization.framework VM service, by process ID.
fn services() -> BTreeMap<u32, f64> {
    let ps = Command::new("/bin/ps")
        .args(["-Ao", "pid=,time=,command="])
        .output()
        .unwrap();
    // Otherwise a failed listing would look like a stopped VM.
    assert!(ps.status.success() && !ps.stdout.is_empty(), "{ps:?}");
    let mut found = BTreeMap::new();
    for line in String::from_utf8(ps.stdout).unwrap().lines() {
        let mut fields = line.split_whitespace();
        let (Some(pid), Some(time)) = (fields.next(), fields.next()) else {
            continue;
        };
        if fields.any(|word| word.contains("com.apple.Virtualization.VirtualMachine")) {
            // `[[hours:]minutes:]seconds.hundredths`.
            let cpu = time.split(':').fold(0.0, |total, part| {
                total * 60.0 + part.parse::<f64>().unwrap()
            });
            found.insert(pid.parse().unwrap(), cpu);
        }
    }
    found
}

/// Runs the job, sampling VM services every 50 ms. Returns its outcome, how long it took, and the
/// CPU seconds last seen for each service not running before.
fn run(
    files: &BootFiles,
    steps: usize,
    deadline: Duration,
) -> (HelperOutcome, Duration, BTreeMap<u32, f64>) {
    let before = services();
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            let mut seen = BTreeMap::new();
            while !done.load(Ordering::Relaxed) {
                seen.extend(
                    services()
                        .into_iter()
                        .filter(|(pid, _)| !before.contains_key(pid)),
                );
                thread::sleep(Duration::from_millis(50));
            }
            seen
        });
        let start = Instant::now();
        let outcome = files.run_helper(NonZeroUsize::new(steps).unwrap(), deadline);
        let elapsed = start.elapsed();
        done.store(true, Ordering::Relaxed);
        (outcome.unwrap(), elapsed, watcher.join().unwrap())
    })
}

/// The one new VM service this run saw, which must exit within 5 s.
fn sole_service_exits(seen: &BTreeMap<u32, f64>) -> (u32, f64) {
    let [(&pid, &cpu)] = seen.iter().collect::<Vec<_>>()[..] else {
        panic!("expected exactly one new VM service, saw {seen:?}");
    };
    let start = Instant::now();
    while services().contains_key(&pid) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "VM service {pid} still running"
        );
        thread::sleep(Duration::from_millis(50));
    }
    (pid, cpu)
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn helper_boots_the_guest_and_returns_its_frames() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let files = stage(&["echo one\n", "busybox uname -sm\necho two >&2\n"]);
    let (outcome, elapsed, seen) = run(&files, 2, Duration::from_secs(15));
    // Two WSR v1 frames, as wsr-shell documents them: exit code 0, then big-endian log lengths.
    let frames = b"WSR\x01\x00\x00\x00\x00\x04\x00\x00\x00\x00one\n\
        WSR\x01\x00\x00\x00\x00\x0e\x00\x00\x00\x04Linux aarch64\ntwo\n";
    assert_eq!(
        outcome,
        HelperOutcome::Stopped(frames.to_vec()),
        "after {elapsed:?}"
    );
    sole_service_exits(&seen);
}

#[test]
#[ignore = "boots the pinned guest; needs tools/guest-smoke/run.sh prepare"]
fn deadline_kill_stops_the_vm() {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let files = stage(&["while :; do :; done\n"]);
    // Well under the helper's own 20 s watchdog, which would otherwise stop the VM itself.
    let (outcome, elapsed, seen) = run(&files, 1, Duration::from_secs(6));
    assert_eq!(outcome, HelperOutcome::TimedOut);
    assert!(elapsed < Duration::from_secs(8), "killed after {elapsed:?}");
    let (pid, cpu) = sole_service_exits(&seen);
    // An idle or still booting guest uses little CPU; only the looping step keeps its vCPU busy.
    assert!(cpu >= 3.0, "VM service {pid} used only {cpu} s of CPU");
}
