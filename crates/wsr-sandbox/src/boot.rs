use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::num::NonZeroUsize;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;
use tempfile::TempDir;

/// Most bytes the helper keeps from the guest's result port: `vm.swift`'s own bound.
const MAX_RESULT_BYTES: u64 = 8 * 13 + (1 << 20);

/// How one [`BootFiles::run_helper`] call ended (D-036). Only `Stopped` carries results.
#[derive(Debug, PartialEq, Eq)]
pub enum HelperOutcome {
    /// The helper exited 0 after the guest stopped. The bytes are the untrusted result stream,
    /// still to be decoded and checked against the job.
    Stopped(Vec<u8>),
    /// Any other exit: its code (124 watchdog, 3 output bound, 1 error), or none for a signal.
    Failed(Option<i32>),
    /// No status observed before the deadline; a still-running helper was killed and reaped.
    TimedOut,
}

/// Private boot paths for one job. Dropping the guard removes the directory and all three files
/// on a best-effort basis. A killed process may leave scripts on disk.
pub struct BootFiles(TempDir);

impl BootFiles {
    /// Stage the verified kernel, assembled job image and VM helper without consulting TMPDIR.
    pub fn stage(kernel: &[u8], initramfs: &[u8], helper: &[u8]) -> io::Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("wsr-boot-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        Self::write(dir, kernel, initramfs, helper)
    }

    fn write(dir: TempDir, kernel: &[u8], initramfs: &[u8], helper: &[u8]) -> io::Result<Self> {
        let files = Self(dir);
        for (path, bytes, mode) in [
            (files.kernel(), kernel, 0o600),
            (files.initramfs(), initramfs, 0o600),
            (files.helper(), helper, 0o500),
        ] {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(path)?
                .write_all(bytes)?;
        }
        Ok(files)
    }

    /// Runs the staged helper for a job of `steps` scripts in a 256 MiB guest, with a status deadline
    /// of `deadline`, an empty environment, stdin closed, stdout discarded and stderr inherited. Results are read only
    /// after exit 0; a missing or oversized result file is an error, never success. As in
    /// [`crate::supervise_helper`], an exit first observed at or after the deadline is a timeout.
    /// Reaping after SIGKILL and reading the result file have no time bound. The helper's
    /// descendants are not killed. On one Apple M4 Max (December 22, 2026) the opt-in
    /// `tests/vm_boot.rs` observed the launchd-started VM service in the last `ps` listing before a
    /// deadline kill (begun under 1 s earlier) and gone within 5 s of this call's return; a VM that
    /// stopped by itself in the final sampling interval would look the same. Its CPU time suggests the
    /// guest was in its looping step. Other hosts and other moments of a kill are untested.
    ///
    /// The helper's own watchdog, a backstop if this process dies, gets the deadline rounded up to whole
    /// seconds plus 5. A deadline over 300 s, which would exceed the helper's 305 s limit, is refused
    /// with [`io::ErrorKind::InvalidInput`] before anything runs.
    ///
    /// Call this once per staged [`BootFiles`]: a second call fails because the output directory already
    /// exists, even after a failed or timed-out run. Stage again to retry.
    pub fn run_helper(&self, steps: NonZeroUsize, deadline: Duration) -> io::Result<HelperOutcome> {
        self.run_with_memory(steps, deadline, 256)
    }

    /// [`Self::run_helper`] with a 1 GiB guest, sized for the 101,299,064-byte Ubuntu base image plus
    /// the startup program and scripts appended to it (D-038; the size is provisional). Nothing calls it from `wsr run` yet. The opt-in
    /// `tests/vm_boot.rs` boots an Alpine image padded to at least that size and the pinned Ubuntu guest through it.
    pub fn run_ubuntu_helper(
        &self,
        steps: NonZeroUsize,
        deadline: Duration,
    ) -> io::Result<HelperOutcome> {
        self.run_with_memory(steps, deadline, 1024)
    }

    fn run_with_memory(
        &self,
        steps: NonZeroUsize,
        deadline: Duration,
        mib: u32,
    ) -> io::Result<HelperOutcome> {
        if deadline > Duration::from_secs(300) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "job deadline exceeds 300 s",
            ));
        }
        let watchdog = deadline.as_secs() + u64::from(deadline.subsec_nanos() > 0) + 5;
        let out = self.0.path().join("out");
        fs::create_dir(&out)?;
        let mut command = Command::new(self.helper());
        command
            .args([self.kernel(), self.initramfs(), out.clone()])
            .arg(format!("job {steps}"))
            .arg(watchdog.to_string())
            .arg(mib.to_string())
            .env_clear()
            .stdout(Stdio::null());
        match crate::supervise_helper(&mut command, deadline)? {
            None => Ok(HelperOutcome::TimedOut),
            Some(status) if !status.success() => Ok(HelperOutcome::Failed(status.code())),
            Some(_) => {
                let mut bytes = Vec::new();
                File::open(out.join("result.bin"))?
                    .take(MAX_RESULT_BYTES + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_RESULT_BYTES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "guest result exceeds the helper's bound",
                    ));
                }
                Ok(HelperOutcome::Stopped(bytes))
            }
        }
    }

    /// Kernel path valid while this guard is held.
    pub fn kernel(&self) -> PathBuf {
        self.0.path().join("kernel")
    }

    /// Job initramfs path valid while this guard is held.
    pub fn initramfs(&self) -> PathBuf {
        self.0.path().join("initramfs")
    }

    /// VM helper path, owner read and execute only, valid while this guard is held.
    pub fn helper(&self) -> PathBuf {
        self.0.path().join("vm")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn private_boot_files_live_only_with_guard() {
        let kernel = b"kernel\0";
        let image = b"base\0script";
        let files = BootFiles::stage(kernel, image, b"vm").unwrap();
        let dir = files.0.path().to_owned();
        assert_eq!(dir.parent(), Some(Path::new("/tmp")));
        assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        for (path, bytes) in [
            (files.kernel(), &kernel[..]),
            (files.initramfs(), &image[..]),
        ] {
            assert_eq!(path.parent(), Some(dir.as_path()));
            assert_eq!(fs::read(&path).unwrap(), bytes);
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        let other = BootFiles::stage(kernel, image, b"vm").unwrap();
        assert_ne!(other.kernel(), files.kernel());
        drop(files);
        assert!(!dir.try_exists().unwrap());
        assert_eq!(fs::read(other.initramfs()).unwrap(), image);
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn staged_helper_is_signed_for_virtualization_and_runs() {
        use std::process::Command;
        let files =
            BootFiles::stage(b"k", b"i", crate::vm_helper().expect("embedded helper")).unwrap();
        let helper = files.helper();
        assert_eq!(helper.parent(), files.kernel().parent());
        assert_eq!(
            helper.metadata().unwrap().permissions().mode() & 0o777,
            0o500
        );
        let codesign = |args: &[&str]| Command::new("codesign").args(args).arg(&helper).output();
        assert!(
            codesign(&["--verify", "--strict"])
                .unwrap()
                .status
                .success()
        );
        let entitlements = codesign(&["-d", "--entitlements", "-", "--xml"]).unwrap();
        let text = String::from_utf8_lossy(&entitlements.stdout);
        assert!(text.contains("com.apple.security.virtualization"), "{text}");
        // Without arguments the helper prints its usage and exits 1 before touching a VM.
        let usage = Command::new(&helper).output().unwrap();
        assert_eq!(usage.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&usage.stderr).starts_with("vm: usage"));
        let dir = files.0.path();
        let vm = |extra: &[&str]| {
            Command::new(&helper)
                .args([files.kernel(), files.initramfs(), dir.into()])
                .args(extra)
                .output()
                .unwrap()
        };
        // With readable boot files, a missing or bad SECONDS or MIB is refused before any VM is configured.
        let usage = "vm: usage: vm KERNEL INITRAMFS OUT_DIR MODE SECONDS MIB\n";
        for missing in [&["job 1"][..], &["job 1", "20"]] {
            let missing = vm(missing);
            assert_eq!(missing.status.code(), Some(1));
            assert_eq!(String::from_utf8_lossy(&missing.stderr), usage);
        }
        for bad in ["", "0", "306", "1.5", "x", "-1"] {
            let refused = vm(&["job 1", bad, "256"]);
            assert_eq!(refused.status.code(), Some(1), "{bad:?}");
            let expected = format!("vm: SECONDS must be an integer from 1 to 305, not {bad:?}\n");
            assert_eq!(String::from_utf8_lossy(&refused.stderr), expected);
        }
        for bad in [
            "", "0", "255", "512", "1025", "x", "-1", "+256", "0256", "+1024", "01024",
        ] {
            let refused = vm(&["job 1", "20", bad]);
            assert_eq!(refused.status.code(), Some(1), "{bad:?}");
            let expected = format!("vm: MIB must be 256 or 1024, not {bad:?}\n");
            assert_eq!(String::from_utf8_lossy(&refused.stderr), expected);
        }
        // A missing kernel is refused before any VM is configured: exit 1, never a stop.
        fs::remove_file(files.kernel()).unwrap();
        let missing = Command::new(&helper)
            .args([files.kernel(), files.initramfs(), dir.into()])
            .args(["job 1", "20", "256"])
            .output()
            .unwrap();
        assert_eq!(missing.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&missing.stderr);
        let expected = format!("vm: cannot read {}\n", files.kernel().display());
        assert_eq!(stderr, expected);
        let outcome = files.run_helper(NonZeroUsize::MIN, Duration::from_secs(30));
        assert_eq!(outcome.unwrap(), HelperOutcome::Failed(Some(1)));
    }

    // On Linux a child forked concurrently by another test can briefly hold the new helper open
    // (ETXTBSY); each retry restages, since a run consumes its output directory.
    fn run_fake(script: &str, deadline: Duration) -> io::Result<HelperOutcome> {
        run_fake_with(BootFiles::run_helper, script, deadline)
    }

    type Run = fn(&BootFiles, NonZeroUsize, Duration) -> io::Result<HelperOutcome>;

    fn run_fake_with(run: Run, script: &str, deadline: Duration) -> io::Result<HelperOutcome> {
        let helper = format!("#!/bin/sh\n{script}\n");
        for _ in 0..100 {
            let files = BootFiles::stage(b"K", b"I", helper.as_bytes()).unwrap();
            match run(&files, NonZeroUsize::new(2).unwrap(), deadline) {
                Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                result => return result,
            }
        }
        panic!("staged stand-in stayed busy");
    }

    #[test]
    fn helper_gets_boot_paths_job_mode_and_no_environment() {
        let script = r#"printf '%s|%s|%s|' "$#" "$4" "${HOME-unset}" > "$3/result.bin"
cat "$1" "$2" >> "$3/result.bin""#;
        let outcome = run_fake(script, Duration::from_secs(10)).unwrap();
        assert_eq!(
            outcome,
            HelperOutcome::Stopped(b"6|job 2|unset|KI".to_vec())
        );
    }

    #[test]
    fn alpine_gets_256_mib_and_ubuntu_1024() {
        let script = r#"printf '%s|%s' "$#" "$6" > "$3/result.bin""#;
        let deadline = Duration::from_secs(10);
        for (run, expected) in [
            (BootFiles::run_helper as Run, "6|256"),
            (BootFiles::run_ubuntu_helper, "6|1024"),
        ] {
            let outcome = run_fake_with(run, script, deadline).unwrap();
            assert_eq!(outcome, HelperOutcome::Stopped(expected.into()));
        }
    }

    #[test]
    fn watchdog_outlasts_the_deadline_by_five_whole_seconds() {
        let script = r#"printf '%s' "$5" > "$3/result.bin""#;
        for (deadline, watchdog) in [(10_000, "15"), (2_500, "8"), (300_000, "305")] {
            let outcome = run_fake(script, Duration::from_millis(deadline)).unwrap();
            assert_eq!(outcome, HelperOutcome::Stopped(watchdog.into()));
        }
        let over = run_fake(script, Duration::from_millis(300_001)).unwrap_err();
        assert_eq!(over.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn only_a_clean_stop_with_bounded_results_succeeds() {
        let deadline = Duration::from_secs(10);
        let failed = run_fake(r#": > "$3/result.bin"; exit 124"#, deadline).unwrap();
        assert_eq!(failed, HelperOutcome::Failed(Some(124)));
        let missing = run_fake("exit 0", deadline).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        let at_bound = format!(r#"head -c {MAX_RESULT_BYTES} /dev/zero > "$3/result.bin""#);
        let Ok(HelperOutcome::Stopped(bytes)) = run_fake(&at_bound, deadline) else {
            panic!("result at the bound refused");
        };
        assert_eq!(bytes.len() as u64, MAX_RESULT_BYTES);
        let over = format!(
            r#"head -c {} /dev/zero > "$3/result.bin""#,
            MAX_RESULT_BYTES + 1
        );
        let error = run_fake(&over, deadline).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn result_bound_is_the_helpers() {
        assert_eq!(MAX_RESULT_BYTES, 1_048_680);
        let swift = include_str!("../helper/vm.swift");
        assert!(swift.contains("let result = Capture(limit: 8 * 13 + (1 << 20))"));
    }

    #[test]
    fn hung_helper_times_out() {
        let outcome = run_fake(
            r#": > "$3/result.bin"; exec sleep 30"#,
            Duration::from_millis(100),
        );
        assert_eq!(outcome.unwrap(), HelperOutcome::TimedOut);
    }

    #[test]
    fn second_file_failure_removes_partial_staging() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().to_owned();
        fs::create_dir(path.join("initramfs")).unwrap();
        let result = BootFiles::write(dir, b"kernel", b"image", b"vm");
        assert_eq!(
            result.err().map(|e| e.kind()),
            Some(io::ErrorKind::AlreadyExists)
        );
        assert!(!path.try_exists().unwrap());
    }
}
