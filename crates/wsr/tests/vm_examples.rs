//! Opt-in `wsr run` of the `example-vm-*.yml` dogfood workflows in the real VM, ARM64 macOS only.
//! GitHub runs the same unchanged files. On a fresh machine, first run
//! `cargo test -p wsr --test vm_examples -- --ignored passing_example_runs_every_step` alone: it
//! downloads and caches the pinned guest files, which the two cache refusal tests (no VM, real
//! kernel copied from that cache) need. Then run the whole suite with `-- --ignored`.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Runs one example; returns its exit code, stdout, and stderr after WSR's experimental warning.
fn run(name: &str) -> (Option<i32>, String, String) {
    run_file(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.github/workflows")
            .join(name),
    )
}

fn run_file(file: &Path) -> (Option<i32>, String, String) {
    run_file_with_env(file, &[])
}

fn run_file_with_env(file: &Path, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_wsr"))
        .arg("run")
        .arg(file)
        .args(["--job", "steps"])
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    let (notice, rest) = stderr.split_once('\n').unwrap();
    assert_eq!(
        notice,
        "warning: wsr run: execution is experimental and isolation is unproven; run only trusted workflows. The guest is WSR's Ubuntu Base 24.04.5 on a pinned kernel, not GitHub's runner image. It has no checkout, network or GitHub variables, and only Ubuntu Base's commands."
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    (output.status.code(), stdout, rest.to_owned())
}

/// Stderr of a job whose step 1 is `wsr-missing-command`, after WSR's experimental warning.
const MISSING_STDERR: &str = "/script.1: 1: wsr-missing-command: not found\n\
    warning: wsr run: exit code 127 often means a command was not found; the guest has Ubuntu Base's packages, not GitHub's runner image\n\
    error: wsr run: step 1 exited with code 127\n";

#[test]
#[ignore = "boots a real VM"]
fn passing_example_runs_every_step() {
    assert_eq!(
        run("example-vm-pass.yml"),
        (
            Some(0),
            "first step stdout\nsecond step stdout\n".to_owned(),
            "first step stderr\n".to_owned()
        )
    );
}

#[test]
#[ignore = "boots a real VM"]
fn ubuntu_example_shows_the_pinned_guest() {
    let (code, stdout, stderr) = run("example-vm-ubuntu.yml");
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    // The pinned guest fixes these. The rest of os-release and `ls --version` is not checked.
    let (os_release, rest) = stdout.split_once("aarch64\n").unwrap();
    assert!(
        os_release.starts_with("PRETTY_NAME=\"Ubuntu 24.04.5 LTS\"\n"),
        "{stdout}"
    );
    assert!(os_release.contains("\nVERSION_ID=\"24.04\"\n"), "{stdout}");
    assert!(
        rest.starts_with("1001\nrunner\nls (GNU coreutils) 9.4\n"),
        "{stdout}"
    );
    assert!(rest.ends_with("\nglibc 2.39\n"), "{stdout}");
}

#[test]
#[ignore = "boots a real VM"]
fn failing_example_stops_at_the_failing_step() {
    assert_eq!(
        run("example-vm-fail.yml"),
        (
            Some(1),
            "first step stdout\nbefore exit\n".to_owned(),
            "first step stderr\nerror: wsr run: step 2 exited with code 29\n".to_owned()
        )
    );
}

#[test]
#[ignore = "boots a real VM"]
fn scripts_example_runs_a_pipeline_and_expansions() {
    assert_eq!(
        run("example-vm-scripts.yml"),
        (Some(0), "a\nwsr-3\n".to_owned(), String::new())
    );
}

#[test]
#[ignore = "boots a real VM"]
fn missing_example_fails_with_127_and_the_hint() {
    assert_eq!(
        run("example-vm-missing.yml"),
        (Some(1), String::new(), MISSING_STDERR.to_owned())
    );
}

#[test]
#[ignore = "boots a real VM"]
fn bash_example_runs_both_bash_forms() {
    // No `shell:` is Bash without pipefail; `shell: bash` has it.
    assert_eq!(
        run("example-vm-bash.yml"),
        (
            Some(0),
            "two of 3\npipefail off\ndouble brackets\npipefail on\n".to_owned(),
            String::new()
        )
    );
}

#[test]
#[ignore = "boots a real VM"]
fn env_example_applies_each_level_and_keeps_values() {
    let stdout = "workflow job step []\nother case\n\
        true false 3 -7 -999999999999999 -0 999999999999999 1.10 TrUe 0xdeadbeef-build\n\
        a'b $HOME `id` $(id) \"q\" \\\nlast\n\
        job workflow unset\n";
    assert_eq!(
        run("example-vm-env.yml"),
        (Some(0), stdout.to_owned(), String::new())
    );
}

#[test]
#[ignore = "boots a real VM"]
fn only_declared_bash_fails_a_failing_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    let outcome = |shell: &str| {
        let file = dir.path().join("pipeline.yml");
        let workflow = format!(
            "on: workflow_dispatch\npermissions: {{}}\njobs:\n  steps:\n    runs-on: ubuntu-24.04-arm\n    steps:\n      - {shell}run: |\n          false | true\n          echo after\n"
        );
        std::fs::write(&file, workflow).unwrap();
        run_file(&file)
    };
    assert_eq!(
        outcome("shell: bash\n        "),
        (
            Some(1),
            String::new(),
            "error: wsr run: step 1 exited with code 1\n".to_owned()
        )
    );
    assert_eq!(outcome(""), (Some(0), "after\n".to_owned(), String::new()));
}

#[test]
#[ignore = "boots a real VM"]
fn each_step_gets_its_own_env_unchanged_over_the_jobs_and_workflows() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("env.yml");
    // `HOSTILE` would run commands or end the quoting if any shell read it as code.
    let workflow = r#"on: workflow_dispatch
env: {EMPTY: workflow, LEVEL: workflow, FLAG: workflow}
jobs:
  steps:
    runs-on: ubuntu-24.04-arm
    env: {LEVEL: job, FLAG: job}
    steps:
      - shell: sh
        env: {FLAG: true, COUNT: 3, HOSTILE: "a'b $HOME `id` $(id) \"q\" \\ \nlast"}
        run: |
          echo "$FLAG $COUNT"
          printf '%s\n' "$HOSTILE"
      - run: echo "${HOSTILE-unset} $HOME $EMPTY $LEVEL $FLAG"
      - shell: bash
        env: {EMPTY: "", PATH: /nowhere}
        run: |
          echo "[${EMPTY-unset}] $PATH"
          false | true
"#;
    std::fs::write(&file, workflow).unwrap();
    let stdout = "true 3\na'b $HOME `id` $(id) \"q\" \\ \nlast\nunset /home/runner workflow job job\n[] /nowhere\n";
    // Pipefail still applies, so the declared Bash step fails.
    let stderr = "error: wsr run: step 3 exited with code 1\n";
    assert_eq!(
        run_file(&file),
        (Some(1), stdout.to_owned(), stderr.to_owned())
    );
}

#[test]
#[ignore = "boots a real VM"]
fn quoted_echo_prints_its_word_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("quoted.yml");
    std::fs::write(
        &file,
        r#"on: workflow_dispatch
permissions: {}
jobs:
  steps:
    runs-on: ubuntu-24.04-arm
    steps:
      - shell: sh
        run: |
          echo '$HOME `id` "q" *'
          echo "=== Build: 50% (a/b) [x], 'ok'! *"
          echo "to stderr" >&2
          echo ' not >&2 '
"#,
    )
    .unwrap();
    assert_eq!(
        run_file(&file),
        (
            Some(0),
            "$HOME `id` \"q\" *\n=== Build: 50% (a/b) [x], 'ok'! *\n not >&2 \n".to_owned(),
            "to stderr\n".to_owned()
        )
    );
}

#[test]
#[ignore = "boots a real VM"]
fn comment_lines_are_ignored_by_the_guest_shell() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("comments.yml");
    std::fs::write(
        &file,
        r#"on: workflow_dispatch
permissions: {}
jobs:
  steps:
    runs-on: ubuntu-24.04-arm
    steps:
      - shell: sh
        run: |
          #!/bin/sh
          echo first
          # $(id) `id` "unbalanced ' exit 9
          echo "second" >&2
            # indented
          # ends with a backslash \
          echo third
"#,
    )
    .unwrap();
    assert_eq!(
        run_file(&file),
        (Some(0), "first\nthird\n".to_owned(), "second\n".to_owned())
    );
}

#[test]
#[ignore = "boots a real VM"]
fn guest_environment_does_not_inherit_the_host_marker() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("environment.yml");
    std::fs::write(
        &file,
        r#"on: workflow_dispatch
permissions: {}
jobs:
  steps:
    runs-on: ubuntu-24.04-arm
    steps:
      - shell: sh
        run: export -p
      - shell: sh
        run: export -p
"#,
    )
    .unwrap();
    // Set on the child only. Exact stdout shows neither step's exports hold it. Each step's text is
    // the Ubuntu PID 1's fixed HOME and PATH, the shell's PWD, and no SHLVL, which dash does
    // not export. The BusyBox guest printed `PATH='/bin'`, `PWD='/'` and `SHLVL='1'`. This is
    // consistent with the Ubuntu PID 1 and shell; another with identical exports would also pass.
    // It does not show that the rest of the root is Ubuntu Base.
    let marker = [("WSR_BOUNDARY_MARKER_4f1c9e", "host-secret-7d2b83")];
    let env = "export HOME='/home/runner'\n\
        export PATH='/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin'\n\
        export PWD='/home/runner'\n";
    assert_eq!(
        run_file_with_env(&file, &marker),
        (Some(0), env.repeat(2), String::new())
    );
}

#[test]
#[ignore = "boots a real VM"]
fn sleep_waits_in_the_guest() {
    let dir = tempfile::tempdir().unwrap();
    let timed = |seconds: u32| {
        let file = dir.path().join(format!("sleep-{seconds}.yml"));
        std::fs::write(
            &file,
            format!(
                r#"on: workflow_dispatch
permissions: {{}}
jobs:
  steps:
    runs-on: ubuntu-24.04-arm
    steps:
      - shell: sh
        run: |
          echo before
          sleep {seconds}
          echo after
"#
            ),
        )
        .unwrap();
        let start = Instant::now();
        (run_file(&file), start.elapsed())
    };
    let want = (Some(0), "before\nafter\n".to_owned(), String::new());
    let (quick, before) = timed(0);
    assert_eq!(quick, want);
    let (slow, slept) = timed(2);
    assert_eq!(slow, want);
    let (quick, after) = timed(0);
    assert_eq!(quick, want);
    // Boot time varies, and the first run may also build the cached image, so the faster `sleep 0`
    // run is the baseline. A sleep that returned at once would take about as long.
    let base = before.min(after);
    assert!(
        slept >= base + Duration::from_millis(1500),
        "sleep 0 took {base:?}, sleep 2 took {slept:?}"
    );
}

#[test]
#[ignore = "boots a real VM"]
fn both_streams_at_the_limit_are_printed_in_full() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("full.yml");
    let out = "x".repeat(65_535);
    let err = "y".repeat(65_535);
    std::fs::write(
        &file,
        format!(
            r#"on: workflow_dispatch
permissions: {{}}
jobs:
  steps:
    runs-on: ubuntu-24.04-arm
    steps:
      - shell: sh
        run: |
          echo {out}
          echo {err} >&2
"#,
        ),
    )
    .unwrap();
    let (code, stdout, stderr) = run_file(&file);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stdout, format!("{out}\n"));
    assert_eq!(stderr, format!("{err}\n"));
}

#[test]
#[ignore = "boots a real VM"]
fn an_overflow_keeps_the_finished_steps_logs() {
    check_overflow(" >&2", "");
    check_overflow("", " >&2");
}

fn check_overflow(other: &str, overflowing: &str) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("overflow.yml");
    std::fs::write(
        &file,
        format!(
            r#"on: workflow_dispatch
permissions: {{}}
jobs:
  steps:
    runs-on: ubuntu-24.04-arm
    steps:
      - shell: sh
        run: |
          echo first step done
          echo first step stderr >&2
      - shell: sh
        run: |
          echo hidden{other}
          echo {}{overflowing}
      - shell: sh
        run: echo never
"#,
            "x".repeat(65_536)
        ),
    )
    .unwrap();
    let stderr = "first step stderr\nerror: wsr run: step 2 exceeded the 65536-byte limit for stdout or stderr\n";
    let want = (Some(1), "first step done\n".to_owned(), stderr.to_owned());
    assert_eq!(run_file(&file), want);
}

#[test]
#[ignore = "boots a real VM"]
fn general_scripts_run_in_the_guest() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("general.yml");
    // The unselected job's variable does not veto the selection; step 2 runs what step 1 created.
    std::fs::write(
        &file,
        r#"on: workflow_dispatch
permissions: {}
jobs:
  steps:
    runs-on: ubuntu-24.04-arm
    steps:
      - shell: sh
        run: |
          printf '%s\n' '#!/bin/sh' 'echo created ran' > "$HOME/made"
          chmod u+x "$HOME/made"
      - shell: sh
        run: |
          "$HOME/made"
  other:
    runs-on: ubuntu-24.04-arm
    steps:
      - shell: sh
        run: echo "$GITHUB_SHA"
"#,
    )
    .unwrap();
    assert_eq!(
        run_file(&file),
        (Some(0), "created ran\n".to_owned(), String::new())
    );
}

#[test]
#[ignore = "boots a real VM"]
fn a_missing_command_fails_with_127_and_the_hint() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("missing.yml");
    std::fs::write(
        &file,
        "on: workflow_dispatch\npermissions: {}\njobs:\n  steps:\n    runs-on: ubuntu-24.04-arm\n    steps:\n      - shell: sh\n        run: wsr-missing-command\n      - shell: sh\n        run: echo never\n",
    )
    .unwrap();
    // The extra `echo never` step does not run: stdout stays empty.
    assert_eq!(
        run_file(&file),
        (Some(1), String::new(), MISSING_STDERR.to_owned())
    );
}

/// The cached Ubuntu Base 24.04.5 image's name: its pinned SHA-256, as a literal.
const IMAGE: &str = "sha256-09434e87590424f98cab8177e69e5ea0e4692507e590a448dff1430831531561";

/// Runs `wsr run` under a network-denied sandbox with a temporary `HOME` whose cache holds the real
/// pinned kernel (copied; the real cache is only read) and, if given, an Ubuntu image file. Returns the
/// exit code, stdout, stderr, the sorted cache file names and the image file afterwards.
fn run_with_kernel_cached(
    image: Option<&[u8]>,
) -> (Option<i32>, String, String, Vec<String>, Option<Vec<u8>>) {
    let real = Path::new(&std::env::var_os("HOME").unwrap())
        .join("Library/Application Support/wsr/guest")
        .join(format!("sha256-{}", wsr_sandbox::KERNEL_SHA256));
    let kernel = std::fs::read(&real).unwrap_or_else(|_| {
        panic!("the kernel is not cached at {real:?}; run `passing_example_runs_every_step` first")
    });
    let home = tempfile::tempdir().unwrap();
    let cache = home.path().join("Library/Application Support/wsr/guest");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(
        cache.join(format!("sha256-{}", wsr_sandbox::KERNEL_SHA256)),
        kernel,
    )
    .unwrap();
    if let Some(image) = image {
        std::fs::write(cache.join(IMAGE), image).unwrap();
    }
    let file = home.path().join("flow.yml");
    std::fs::write(&file, "on: push\npermissions: {}\njobs:\n  one:\n    runs-on: ubuntu-24.04-arm\n    steps:\n      - shell: sh\n        run: echo MARKER-RAN\n").unwrap();
    let output = Command::new("/usr/bin/sandbox-exec")
        .args(["-p", "(version 1)(allow default)(deny network*)"])
        .arg(env!("CARGO_BIN_EXE_wsr"))
        .arg("run")
        .arg(&file)
        .args(["--job", "one"])
        .env("HOME", home.path())
        .output()
        .unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    let image_after = std::fs::read(cache.join(IMAGE)).ok();
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
        names,
        image_after,
    )
}

#[test]
#[ignore = "needs the real cached kernel; boots no VM"]
fn missing_base_image_with_a_valid_kernel_starts_no_vm() {
    let (code, stdout, stderr, cache, _) = run_with_kernel_cached(None);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(stdout, "");
    // curl's status text between the parentheses depends on the sandbox.
    assert!(
        stderr.starts_with("error: wsr run: guest setup failed: could not prepare the Ubuntu Base 24.04.5 image: download failed ("),
        "{stderr}"
    );
    assert!(
        stderr.ends_with(") from https://cdimage.ubuntu.com/ubuntu-base/releases/24.04.5/release/ubuntu-base-24.04.5-base-arm64.tar.gz\n"),
        "{stderr}"
    );
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert_eq!(cache, [format!("sha256-{}", wsr_sandbox::KERNEL_SHA256)]);
}

#[test]
#[ignore = "needs the real cached kernel; boots no VM"]
fn damaged_base_image_with_a_valid_kernel_starts_no_vm() {
    let (code, stdout, stderr, cache, image) = run_with_kernel_cached(Some(b"damaged"));
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "error: wsr run: guest setup failed: could not prepare the Ubuntu Base 24.04.5 image: the file does not match its pin\n"
    );
    let mut expected = [
        format!("sha256-{}", wsr_sandbox::KERNEL_SHA256),
        IMAGE.to_owned(),
    ];
    expected.sort();
    assert_eq!(cache, expected);
    assert_eq!(image.as_deref(), Some(&b"damaged"[..]));
}
