//! Opt-in `wsr run` of the `example-vm-*.yml` dogfood workflows in the real VM, ARM64 macOS only.
//! GitHub runs the same unchanged files. The first run downloads the pinned guest files; run them with
//! `cargo test -p wsr --test vm_examples -- --ignored`.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::path::Path;
use std::process::Command;

/// Runs one example; returns its exit code, stdout, and stderr after WSR's experimental warning.
fn run(name: &str) -> (Option<i32>, String, String) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.github/workflows")
        .join(name);
    let output = Command::new(env!("CARGO_BIN_EXE_wsr"))
        .arg("run")
        .arg(file)
        .args(["--job", "steps"])
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    let (notice, rest) = stderr.split_once('\n').unwrap();
    assert!(
        notice.starts_with("warning: wsr run: execution is experimental"),
        "{stderr}"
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
            "first step stderr\nerror: wsr run: step 2 exited with code 7\n".to_owned()
        )
    );
}
