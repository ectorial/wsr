use std::io;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Spawns the VM helper with stdin closed and waits for it at most `deadline` (D-036).
/// Returns its exit status, or `None` when no status was seen before the deadline: then a still
/// running helper was sent SIGKILL and reaped. An error after spawning, including a failed kill,
/// may leave the helper running. Reaping after SIGKILL waits on the kernel without a further bound.
/// The caller's stdout and stderr settings are kept.
pub fn supervise_helper(
    command: &mut Command,
    deadline: Duration,
) -> io::Result<Option<ExitStatus>> {
    wait_or_kill(command.stdin(Stdio::null()).spawn()?, deadline)
}

fn wait_or_kill(mut child: Child, deadline: Duration) -> io::Result<Option<ExitStatus>> {
    let start = Instant::now();
    loop {
        let status = child.try_wait();
        // Measured after polling: a status first seen at or past the deadline is a timeout.
        let remaining = deadline.saturating_sub(start.elapsed());
        match status {
            Ok(Some(status)) => return Ok((!remaining.is_zero()).then_some(status)),
            Ok(None) if !remaining.is_zero() => {
                thread::sleep(remaining.min(Duration::from_millis(10)));
            }
            // Past the deadline, or the status is unknown: SIGKILL, then reap. A failed kill
            // returns its error instead of waiting on a helper that may still run.
            unfinished => {
                child.kill()?;
                child.wait()?;
                return unfinished.map(|_| None);
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    // `ps -p` still lists an unreaped zombie, so its failure shows the child is gone.
    fn listed(pid: u32) -> bool {
        Command::new("/bin/ps")
            .args(["-p", &pid.to_string()])
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    #[test]
    fn reports_exit_status_before_deadline() {
        for (program, code) in [("/usr/bin/true", 0), ("/usr/bin/false", 1)] {
            let child = Command::new(program).spawn().unwrap();
            let pid = child.id();
            let status = wait_or_kill(child, Duration::from_secs(10)).unwrap();
            assert_eq!(status.and_then(|status| status.code()), Some(code));
            assert!(!listed(pid));
        }
    }

    #[test]
    fn deadline_kills_and_reaps_helper() {
        let child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        let start = Instant::now();
        assert!(
            wait_or_kill(child, Duration::from_millis(100))
                .unwrap()
                .is_none()
        );
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(!listed(pid));
    }

    #[test]
    fn success_first_seen_after_deadline_is_a_timeout() {
        let mut child = Command::new("/usr/bin/true").spawn().unwrap();
        assert!(child.wait().unwrap().success());
        // The cached status is observed only after a zero deadline has expired.
        assert!(wait_or_kill(child, Duration::ZERO).unwrap().is_none());
    }

    #[test]
    fn missing_helper_is_an_error() {
        let error = supervise_helper(
            &mut Command::new("/nonexistent/wsr-vm-helper"),
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
