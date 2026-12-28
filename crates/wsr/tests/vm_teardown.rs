//! Opt-in check that `wsr run` leaves no helper or VM behind after an overflowing job (D-036's
//! `overflow` row), ARM64 macOS only. It needs the cached guest files that
//! `vm_examples::passing_example_runs_every_step` downloads. Run it with
//! `cargo test -p wsr --test vm_teardown -- --ignored`. It is a separate test binary because Cargo runs
//! binaries one after another, whereas tests inside `vm_examples` run in parallel, and it assumes no
//! other VM starts meanwhile.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SERVICE: &str = "com.apple.Virtualization.VirtualMachine";

struct Process {
    pid: u32,
    ppid: u32,
    command: String,
}

impl Process {
    /// The executable, the first word of the command; neither path involved contains a space.
    fn exe(&self) -> &str {
        self.command.split(' ').next().unwrap()
    }

    /// The staged directory, if this is the helper `BootFiles::stage` put at `/tmp/wsr-boot-*/vm`.
    fn staged_dir(&self) -> Option<&Path> {
        let path = Path::new(self.exe());
        let dir = path.parent()?;
        let in_tmp = dir.parent()? == Path::new("/tmp");
        let named = dir.file_name()?.to_str()?.starts_with("wsr-boot-");
        (path.file_name()? == "vm" && in_tmp && named).then_some(dir)
    }
}

/// Every running process. A failed or empty listing must fail the test, not read as "nothing runs".
fn processes() -> Vec<Process> {
    let ps = Command::new("/bin/ps")
        .args(["-Aww", "-o", "pid=,ppid=,command="])
        .output()
        .unwrap();
    assert!(ps.status.success() && !ps.stdout.is_empty(), "{ps:?}");
    String::from_utf8(ps.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let mut words = line.split_whitespace();
            let pid = words.next().unwrap().parse().unwrap();
            let ppid = words.next().unwrap().parse().unwrap();
            let command = words.collect::<Vec<_>>().join(" ");
            Process { pid, ppid, command }
        })
        .collect()
}

fn vm_services(list: &[Process]) -> BTreeSet<u32> {
    let named = |p: &&Process| Path::new(p.exe()).file_name().is_some_and(|n| n == SERVICE);
    list.iter().filter(named).map(|p| p.pid).collect()
}

/// Kills and reaps `wsr` when dropped, so a failed test cannot leave it running.
struct Wsr(Child);

impl Drop for Wsr {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn read_all(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut text = String::new();
        pipe.read_to_string(&mut text).unwrap();
        text
    })
}

#[test]
#[ignore = "boots a real VM"]
fn an_overflowing_job_leaves_no_helper_or_vm() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("overflow.yml");
    let workflow = format!(
        "on: workflow_dispatch\npermissions: {{}}\njobs:\n  steps:\n    runs-on: ubuntu-24.04-arm\n    steps:\n      \
         - shell: sh\n        run: |\n          echo first step done\n          echo first step stderr >&2\n      \
         - shell: sh\n        run: |\n          echo hidden >&2\n          echo {}\n      \
         - shell: sh\n        run: echo never\n",
        "x".repeat(65_536)
    );
    std::fs::write(&file, workflow).unwrap();

    let before = vm_services(&processes());
    let mut wsr = Wsr(Command::new(env!("CARGO_BIN_EXE_wsr"))
        .arg("run")
        .arg(&file)
        .args(["--job", "steps"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap());
    let stdout = read_all(wsr.0.stdout.take().unwrap());
    let stderr = read_all(wsr.0.stderr.take().unwrap());

    // The helper is a direct child of `wsr`; remember its PID and staged directory when seen.
    let deadline = Instant::now() + Duration::from_secs(120);
    let (mut helper, mut seen, mut samples) = (None::<(u32, PathBuf)>, BTreeSet::new(), 0);
    let status = loop {
        let list = processes();
        let child = list
            .iter()
            .find(|p| p.ppid == wsr.0.id() && p.staged_dir().is_some());
        if let Some(child) = child {
            helper = Some((child.pid, child.staged_dir().unwrap().to_owned()));
            samples += 1;
        }
        seen.extend(vm_services(&list).difference(&before));
        if let Some(status) = wsr.0.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "wsr run did not finish in 120 s");
        thread::sleep(Duration::from_millis(20));
    };
    // Look at the system before joining the readers: a leaked helper inherits `wsr`'s stderr, so the
    // join would block until it exits and the leak checks would then pass wrongly.
    let after = processes();
    let end = Instant::now() + Duration::from_secs(5);
    eprintln!("helper seen in {samples} samples, VM services {seen:?}");
    let (pid, staged) = helper.expect("the helper was never seen as a child of wsr");
    assert!(!seen.is_empty(), "no new VM service was ever seen");
    let staged_text = staged.to_str().unwrap();
    assert!(
        after.iter().all(|p| p.pid != pid),
        "helper {pid} still runs"
    );
    assert!(
        after.iter().all(|p| !p.command.contains(staged_text)),
        "a process still uses {staged_text}"
    );
    assert!(!staged.exists(), "{staged_text} was left behind");
    loop {
        let left: Vec<_> = vm_services(&processes())
            .intersection(&seen)
            .copied()
            .collect();
        if left.is_empty() {
            break;
        }
        assert!(Instant::now() < end, "VM services {left:?} still run");
        thread::sleep(Duration::from_millis(50));
    }

    // The same output as `vm_examples::an_overflow_keeps_the_finished_steps_logs`.
    let stderr = stderr.join().unwrap();
    let (notice, rest) = stderr.split_once('\n').unwrap();
    assert!(
        notice.starts_with("warning: wsr run: execution is experimental"),
        "{notice}"
    );
    assert_eq!(
        (status.code(), stdout.join().unwrap(), rest),
        (
            Some(1),
            "first step done\n".to_owned(),
            "first step stderr\nerror: wsr run: step 2 exceeded the 65536-byte limit for stdout or stderr\n"
        )
    );
}
