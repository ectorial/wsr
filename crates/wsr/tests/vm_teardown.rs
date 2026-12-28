//! Opt-in checks that `wsr run` leaves no helper or VM behind after overflow or timeout (D-036),
//! Apple silicon macOS only. They need the cached guest files that
//! `vm_examples::passing_example_runs_every_step` downloads. Run the suite with
//! `cargo test -p wsr --test vm_teardown --locked -- --ignored --nocapture`.
//! The tests run one at a time and take about six and a half minutes. Use a Mac where no other
//! Virtualization VM starts or stops during the suite, since that changes the before-and-after
//! count. On a heavily loaded Mac the sampler may miss the short-lived overflow helper and fail.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::collections::BTreeSet;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{fs, thread};

const SERVICE: &str = "com.apple.Virtualization.VirtualMachine";
const NOTICE: &str = "warning: wsr run: execution is experimental and isolation is unproven; run only trusted workflows. The guest is BusyBox on a pinned kernel, not GitHub's Ubuntu image.";
static VM: Mutex<()> = Mutex::new(());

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

    /// The staged directory, if this is the helper `BootFiles::stage` put at `wsr-boot-*/vm`.
    fn staged_dir(&self) -> Option<&Path> {
        let path = Path::new(self.exe());
        let dir = path.parent()?;
        let boot = dir.file_name()?.to_str()?.starts_with("wsr-boot-");
        (boot && path.file_name()? == "vm").then_some(dir)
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

/// Kills the process group holding `wsr` and the helper when dropped, so a failed test cannot leave
/// them running; the VM service, started by launchd, stops because its helper is gone. If `/bin/kill`
/// cannot start, only `wsr` is killed (so the wait ends) and the helper's own watchdog ends it.
struct Wsr(Child);

impl Drop for Wsr {
    fn drop(&mut self) {
        let group = format!("-{}", self.0.id());
        let _ = Command::new("/bin/kill")
            .args(["-KILL", "--", &group])
            .stderr(Stdio::null())
            .status();
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "boots a real VM"]
fn an_overflowing_job_leaves_no_helper_or_vm() {
    let workflow = format!(
        "on: workflow_dispatch\npermissions: {{}}\njobs:\n  steps:\n    runs-on: ubuntu-24.04-arm\n    steps:\n      \
         - shell: sh\n        run: |\n          echo first step done\n          echo first step stderr >&2\n      \
         - shell: sh\n        run: |\n          echo hidden >&2\n          echo {}\n      \
         - shell: sh\n        run: echo never\n",
        "x".repeat(65_536)
    );
    // The same output as `vm_examples::an_overflow_keeps_the_finished_steps_logs`.
    run_and_check_teardown(
        "steps",
        &workflow,
        Duration::from_secs(120),
        "first step done\n",
        &format!(
            "{NOTICE}\nfirst step stderr\nerror: wsr run: step 2 exceeded the 65536-byte limit for stdout or stderr\n"
        ),
    );
}

#[test]
#[ignore = "boots a real VM"]
fn an_overflow_that_kills_the_shell_on_stdout_leaves_no_helper_or_vm() {
    check_killed_shell("");
}

#[test]
#[ignore = "boots a real VM"]
fn an_overflow_that_kills_the_shell_on_stderr_leaves_no_helper_or_vm() {
    check_killed_shell(" >&2");
}

/// Step 2 fills one stream to the 65,537-byte cap, then runs `echo more` to it and loops. PID 1 runs
/// `sh -e`, so the shell ends at that `echo` whether SIGXFSZ killed it or a write error did; this test
/// shows only that it stopped there, with the limit error instead of the one-minute timeout. That the
/// signal killed it is shown by `vm_boot::a_write_past_the_log_cap_kills_the_shell_with_sigxfsz` in
/// `wsr-sandbox`.
fn check_killed_shell(redirect: &str) {
    let workflow = format!(
        "on: workflow_dispatch\npermissions: {{}}\njobs:\n  killed:\n    runs-on: ubuntu-24.04-arm\n    timeout-minutes: 1\n    steps:\n      \
         - shell: sh\n        run: |\n          echo first step done\n          echo first step stderr >&2\n      \
         - shell: sh\n        run: |\n          echo {}{redirect}\n          echo more{redirect}\n          while :; do :; done\n      \
         - shell: sh\n        run: echo never\n",
        "x".repeat(65_536)
    );
    run_and_check_teardown(
        "killed",
        &workflow,
        Duration::from_secs(120),
        "first step done\n",
        &format!(
            "{NOTICE}\nfirst step stderr\nerror: wsr run: step 2 exceeded the 65536-byte limit for stdout or stderr\n"
        ),
    );
}

#[test]
#[ignore = "boots a real VM and waits one minute"]
fn a_one_minute_timeout_leaves_no_helper_or_vm() {
    check_loop_timeout("timeout", "    timeout-minutes: 1\n", 60);
}

#[test]
#[ignore = "boots a real VM and waits five minutes"]
fn a_hanging_job_leaves_no_helper_or_vm() {
    check_loop_timeout("hang", "", 300);
}

fn check_loop_timeout(job: &str, timeout_setting: &str, seconds: u64) {
    let workflow = format!(
        "on: workflow_dispatch\npermissions: {{}}\njobs:\n  {job}:\n    runs-on: ubuntu-24.04-arm\n{timeout_setting}    steps:\n      \
         - shell: sh\n        run: echo first step done\n      \
         - shell: sh\n        run: 'while :; do :; done'\n      \
         - shell: sh\n        run: echo never\n",
    );
    let limit = Duration::from_secs(seconds);
    let cap = limit + Duration::from_secs(10);
    // WSR-19 tracks keeping logs from finished steps when a job times out.
    let (elapsed, teardown) = run_and_check_teardown(
        job,
        &workflow,
        cap,
        "",
        &format!("{NOTICE}\nerror: wsr run: the job timed out after {seconds}s\n"),
    );
    assert!(
        (limit..cap).contains(&elapsed),
        "{job}: exited after {elapsed:?}"
    );
    assert!(
        teardown < cap,
        "{job}: teardown took {teardown:?} from spawn"
    );
}

fn run_and_check_teardown(
    job: &str,
    workflow: &str,
    wait_cap: Duration,
    expected_stdout: &str,
    expected_stderr: &str,
) -> (Duration, Duration) {
    let _vm = VM.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workflow.yml");
    fs::write(&file, workflow).unwrap();

    let before = vm_services(&processes());
    let create = |name| Stdio::from(fs::File::create(dir.path().join(name)).unwrap());
    let mut command = Command::new(env!("CARGO_BIN_EXE_wsr"));
    command
        .arg("run")
        .arg(&file)
        .args(["--job", job])
        .stdout(create("stdout"))
        .stderr(create("stderr"))
        .process_group(0);
    let start = Instant::now();
    let mut wsr = Wsr(command.spawn().unwrap());

    // The helper is a direct child of `wsr`; remember its PID and staged directory when seen.
    let deadline = start + wait_cap;
    let (mut helper, mut seen, mut samples) = (None::<(u32, PathBuf)>, BTreeSet::<u32>::new(), 0);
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
        assert!(
            Instant::now() < deadline,
            "wsr run did not finish in {wait_cap:?}"
        );
        thread::sleep(Duration::from_millis(20));
    };
    let exited = Instant::now();
    let elapsed = exited - start;
    let end = exited + Duration::from_secs(5);
    let after = processes();
    eprintln!("{job}: wsr exited after {elapsed:.3?}");
    let read = |name| fs::read_to_string(dir.path().join(name)).unwrap();
    assert_eq!(
        (
            status.code(),
            read("stdout").as_str(),
            read("stderr").as_str()
        ),
        (Some(1), expected_stdout, expected_stderr)
    );
    eprintln!("helper seen in {samples} samples, VM services {seen:?}");
    let (pid, staged) = helper.expect("the helper was never seen as a child of wsr");
    assert!(!seen.is_empty(), "no new VM service was ever seen");
    let name = staged.file_name().unwrap().to_str().unwrap();
    assert!(
        after.iter().all(|p| p.pid != pid),
        "helper {pid} still runs"
    );
    assert!(
        after.iter().all(|p| !p.command.contains(name)),
        "a process still uses {name}"
    );
    assert!(!staged.try_exists().unwrap(), "{staged:?} was left behind");
    // Any VM service that was not there before, even one first seen after `wsr` exited.
    loop {
        let left = vm_services(&processes()).difference(&before).count();
        let late = Instant::now() > end;
        if left == 0 && !late {
            break;
        }
        assert!(!late, "{left} new VM services were still there after 5 s");
        thread::sleep(Duration::from_millis(50));
    }

    let teardown = start.elapsed();
    eprintln!("{job}: teardown confirmed after {teardown:.3?} from spawn");
    (elapsed, teardown)
}
