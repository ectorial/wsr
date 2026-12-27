//! Opt-in `wsr run` of the `example-vm-*.yml` dogfood workflows in the real VM, ARM64 macOS only.
//! GitHub runs the same unchanged files. The first run downloads the pinned guest files; run them with
//! `cargo test -p wsr --test vm_examples -- --ignored`.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::path::Path;
use std::process::Command;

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
        "warning: wsr run: execution is experimental and isolation is unproven; run only trusted workflows. The guest is BusyBox on a pinned kernel, not GitHub's Ubuntu image."
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    (output.status.code(), stdout, rest.to_owned())
}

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
"#,
    )
    .unwrap();
    // Set on the child only. Exact stdout shows the guest has no trace of it.
    let marker = [("WSR_BOUNDARY_MARKER_4f1c9e", "host-secret-7d2b83")];
    assert_eq!(
        run_file_with_env(&file, &marker),
        (
            Some(0),
            "export PATH='/bin'\nexport PWD='/'\nexport SHLVL='1'\n".to_owned(),
            String::new()
        )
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
