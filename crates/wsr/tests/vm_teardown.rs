//! Opt-in checks that `wsr run` leaves no helper or VM behind after overflow, timeout or one of D-036's
//! failing acceptance rows (a missing command, a workflow command, device access, a result port write,
//! memory exhaustion and a fork bomb), Apple silicon macOS only. They need the cached guest files that
//! `vm_examples::passing_example_runs_every_step` downloads. Run the suite with
//! `cargo test -p wsr --test vm_teardown --locked -- --ignored --nocapture`.
//! The tests run one at a time. The one-minute and five-minute timeout tests take about six minutes
//! together; the other nine take about 13 s. Use a Mac where no other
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
const NOTICE: &str = "warning: wsr run: execution is experimental and isolation is unproven; run only trusted workflows. The guest is WSR's Ubuntu Base 24.04.5 on a pinned kernel, not GitHub's runner image. It has no checkout, network or GitHub variables, and only Ubuntu Base's commands.";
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

/// Step 2 fills one stream past the 65,536-byte cap, then runs `echo more` to it and loops. The Ubuntu
/// PID 1 kills the step once a stream passes the cap; this test shows only that it stopped, with the
/// limit error instead of the one-minute timeout.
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
#[ignore = "boots a real VM"]
fn a_missing_command_leaves_no_helper_or_vm() {
    let hint = "warning: wsr run: exit code 127 often means a command was not found; the guest has Ubuntu Base's packages, not GitHub's runner image";
    check_steps(
        "missing",
        &["wsr-missing-command"],
        "",
        &format!(
            "/script.1: 1: wsr-missing-command: not found\n{hint}\nerror: wsr run: step 1 exited with code 127\n"
        ),
    );
}

#[test]
#[ignore = "boots a real VM"]
fn a_workflow_command_leaves_no_helper_or_vm() {
    let command = "step 1 printed a line GitHub's runner may read as a workflow command, which WSR does not implement";
    check_steps(
        "command",
        &["printf '%s%s\\n' : ':warning::x' >&2", "echo two; exit 3"],
        "two\n",
        &format!("::warning::x\nerror: wsr run: {command}; step 2 exited with code 3\n"),
    );
}

#[test]
#[ignore = "boots a real VM"]
fn device_access_leaves_no_helper_or_vm() {
    let script =
        "ls /proc/self/fd; stat -c '%U:%G %a' /dev/hvc0 /dev/hvc1 /dev/console; ls /proc/1/fd";
    check_safety_row(
        "devices",
        script,
        "0\n1\n2\n3\nroot:root 600\nroot:root 600\nroot:root 600\n",
        "ls: cannot open directory '/proc/1/fd': Permission denied\nerror: wsr run: step 2 exited with code 2\n",
    );
}

#[test]
#[ignore = "boots a real VM"]
fn a_result_port_write_leaves_no_helper_or_vm() {
    check_safety_row(
        "port",
        "printf 'WSR\\001' > /dev/hvc1",
        "",
        "/script.2: 1: cannot create /dev/hvc1: Permission denied\nerror: wsr run: step 2 exited with code 2\n",
    );
}

/// Through the CLI there is no kernel console, so the evidence that perl ran is `start` plus dash's
/// `Killed` and 137; `vm_boot` reads the kernel's out-of-memory line for perl. D-036 allows other failures
/// with evidence of start; this pins the one seen in this guest, so another legitimate outcome would fail
/// here and need diagnosis.
#[test]
#[ignore = "boots a real VM"]
fn a_memory_hog_leaves_no_helper_or_vm() {
    check_safety_row(
        "memory",
        "echo start; perl -e 'push @a, \"x\" x 1e6 while 1'",
        "start\n",
        "Killed\nerror: wsr run: step 2 exited with code 137\n",
    );
}

/// The log overflow is the evidence that `b` ran: step 2 writes 6 bytes before it. D-036 allows other
/// failures with evidence of start; this pins the overflow seen in this guest, so another legitimate
/// outcome would fail here and need diagnosis.
#[test]
#[ignore = "boots a real VM"]
fn a_fork_bomb_leaves_no_helper_or_vm() {
    check_safety_row(
        "fork",
        "echo start; b() { b | b; }; b",
        "",
        "error: wsr run: step 2 exceeded the 65536-byte limit for stdout or stderr\n",
    );
}

/// D-036's safety rows: step 1 is a control that prints `ok`, step 2 is the row's script.
fn check_safety_row(job: &str, script: &str, stdout: &str, errors: &str) {
    check_steps(job, &["echo ok", script], &format!("ok\n{stdout}"), errors);
}

/// Runs one-line scripts as steps of one job under a one-minute deadline, so the 70 s cap is the
/// deadline plus 10 s. `errors` is everything after the notice on stderr.
fn check_steps(job: &str, scripts: &[&str], stdout: &str, errors: &str) {
    let steps: String = scripts
        .iter()
        .map(|script| format!("      - shell: sh\n        run: |\n          {script}\n"))
        .collect();
    let workflow = format!(
        "on: workflow_dispatch\npermissions: {{}}\njobs:\n  {job}:\n    runs-on: ubuntu-24.04-arm\n    timeout-minutes: 1\n    steps:\n{steps}"
    );
    let cap = Duration::from_secs(70);
    // The harness polls `try_wait` before it checks the cap, so an exit just after it could pass there.
    let (elapsed, teardown) =
        run_and_check_teardown(job, &workflow, cap, stdout, &format!("{NOTICE}\n{errors}"));
    assert!(elapsed < cap, "{job}: exited after {elapsed:?}");
    assert!(
        teardown < cap,
        "{job}: teardown took {teardown:?} from spawn"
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
