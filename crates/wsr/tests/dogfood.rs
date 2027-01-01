//! Static inspection acceptance on the real dogfood `.github/workflows/example-*.yml` files.
//! Inspection success is not WSR execution support or GitHub Actions compatibility.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const HEAD: &str = "Inspection only; execution compatibility is not assessed.
Trigger: workflow_dispatch (not evaluated)
  Input: mode
    Type: choice
    Description: fail intentionally produces a failed workflow run
    Required: true
    Default: \"pass\" (not applied)
    Options: [\"pass\", \"fail\"]
Permissions (requested; not granted):
  contents: read
";

const PYTHON: &str = "Job: python
  Runner: ubuntu-latest
  Timeout minutes: 5 (not applied)
  Step 1: uses actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
    With (not passed to any action):
      persist-credentials: false
  Step 2: uses actions/setup-python@6d4fd22b20465ccc0f7354476588e8df7c9ca0e0
    With (not passed to any action):
      python-version: \"3.13\"
  Step 3: run (Run example tests directly (native reference))
    Working directory: examples/python-basic (not resolved)
    Env (not bound):
      WSR_EXAMPLE_MODE: \"${{ inputs.mode }}\" (unevaluated)
";

const SHELL: &str = "Job: shell
  Runner: ubuntu-latest
  Timeout minutes: 5 (not applied)
  Step 1: run (Controlled shell outcome)
    Shell: sh (not selected)
    Env (not bound):
      WSR_EXAMPLE_MODE: \"${{ inputs.mode }}\" (unevaluated)
";

const VM_PASS: &str = "Workflow: Example VM pass
Inspection only; execution compatibility is not assessed.
Trigger: workflow_dispatch (not evaluated)
Permissions: {} (requested; not granted)
Job: steps
  Runner: ubuntu-24.04-arm
  Timeout minutes: 5 (not applied)
  Step 1: run (Write to both streams)
    Shell: sh (not selected)
  Step 2: run (Finish)
    Shell: sh (not selected)
";

const VM_UBUNTU: &str = "Workflow: Example VM Ubuntu
Inspection only; execution compatibility is not assessed.
Trigger: workflow_dispatch (not evaluated)
Permissions: {} (requested; not granted)
Job: steps
  Runner: ubuntu-24.04-arm
  Timeout minutes: 5 (not applied)
  Step 1: run (Show the OS and CPU)
    Shell: sh (not selected)
  Step 2: run (Show the user and GNU tools)
    Shell: sh (not selected)
";

const VM_MISSING: &str = "Workflow: Example VM missing command
Inspection only; execution compatibility is not assessed.
Trigger: workflow_dispatch (not evaluated)
Permissions: {} (requested; not granted)
Job: steps
  Runner: ubuntu-24.04-arm
  Timeout minutes: 5 (not applied)
  Step 1: run (Run a missing command on purpose (fails))
    Shell: sh (not selected)
";

const VM_SCRIPTS: &str = "Workflow: Example VM scripts
Inspection only; execution compatibility is not assessed.
Trigger: workflow_dispatch (not evaluated)
Permissions: {} (requested; not granted)
Job: steps
  Runner: ubuntu-24.04-arm
  Timeout minutes: 5 (not applied)
  Step 1: run (Pipe through sort and head)
    Shell: sh (not selected)
  Step 2: run (Expand a variable and arithmetic)
    Shell: sh (not selected)
";

const VM_BASH: &str = "Workflow: Example VM bash
Inspection only; execution compatibility is not assessed.
Trigger: workflow_dispatch (not evaluated)
Permissions: {} (requested; not granted)
Job: steps
  Runner: ubuntu-24.04-arm
  Timeout minutes: 5 (not applied)
  Step 1: run (Bash with no shell declared)
  Step 2: run (Bash declared)
    Shell: bash (not selected)
";

const VM_ENV: &str = "Workflow: Example VM env
Inspection only; execution compatibility is not assessed.
Trigger: workflow_dispatch (not evaluated)
Permissions: {} (requested; not granted)
Env (not bound):
  EMPTIED: \"workflow\"
  JOB_WINS: \"workflow\"
  LEVEL: \"workflow\"
  STEP_WINS: \"workflow\"
Job: steps
  Runner: ubuntu-24.04-arm
  Timeout minutes: 5 (not applied)
  Env (not bound):
    JOB_WINS: \"job\"
    STEP_WINS: \"job\"
    level: \"other case\"
  Step 1: run (The nearest level wins)
    Shell: sh (not selected)
    Env (not bound):
      EMPTIED: \"\"
      STEP_WINS: \"step\"
  Step 2: run (Values arrive as written)
    Shell: bash (not selected)
    Env (not bound):
      BELOW_ZERO: -7
      COUNT: 3
      HEX_TEXT: \"0xdeadbeef-build\"
      LARGE: 999999999999999
      LOWEST: -999999999999999
      MINUS_ZERO: \"-0\"
      MIXED: \"TrUe\"
      NO: false
      QUOTED: \"1.10\"
      TEXT: \"a'b $HOME `id` $(id) \\\"q\\\" \\\\\\nlast\"
      YES: true
  Step 3: run (Another step\\'s values are gone)
";

const VM_FAIL: &str = "Workflow: Example VM fail
Inspection only; execution compatibility is not assessed.
Trigger: workflow_dispatch (not evaluated)
Permissions: {} (requested; not granted)
Job: steps
  Runner: ubuntu-24.04-arm
  Timeout minutes: 5 (not applied)
  Step 1: run (Write to both streams)
    Shell: sh (not selected)
  Step 2: run (Fail on purpose)
    Shell: sh (not selected)
  Step 3: run (Must not run)
    Shell: sh (not selected)
";

// Golden table: (file, workflow name, run-name prefix, job report). An empty prefix means no
// `mode` input or run name; the last field is then the whole report.
const CASES: [(&str, &str, &str, &str); 9] = [
    (
        "example-python.yml",
        "Example Python reference",
        "Python reference",
        PYTHON,
    ),
    (
        "example-shell.yml",
        "Example shell reference",
        "Shell reference",
        SHELL,
    ),
    ("example-vm-bash.yml", "Example VM bash", "", VM_BASH),
    ("example-vm-env.yml", "Example VM env", "", VM_ENV),
    ("example-vm-fail.yml", "Example VM fail", "", VM_FAIL),
    (
        "example-vm-missing.yml",
        "Example VM missing command",
        "",
        VM_MISSING,
    ),
    ("example-vm-pass.yml", "Example VM pass", "", VM_PASS),
    (
        "example-vm-scripts.yml",
        "Example VM scripts",
        "",
        VM_SCRIPTS,
    ),
    ("example-vm-ubuntu.yml", "Example VM Ubuntu", "", VM_UBUNTU),
];

fn workflows() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows")
}

fn example(name: &str) -> PathBuf {
    workflows().join(name)
}

fn example_names(directory: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_type().unwrap().is_file())
        // A non-UTF-8 name cannot match `example-*.yml`; skip it rather than panic.
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with("example-") && name.ends_with(".yml"))
        .collect();
    names.sort();
    names
}

fn golden_names() -> Vec<String> {
    let mut names: Vec<_> = CASES.iter().map(|case| case.0.to_owned()).collect();
    names.sort();
    names
}

// Backlog B-10: a new dogfood example cannot land without a golden case.
#[test]
fn every_dogfood_example_has_a_golden_case() {
    assert_eq!(example_names(&workflows()), golden_names());
}

// The guard sees an example added beside the real ones (in a temporary copy, not the repo).
#[test]
fn dogfood_guard_detects_an_example_without_a_golden_case() {
    let directory = tempfile::tempdir().unwrap();
    for entry in fs::read_dir(workflows()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            fs::copy(&path, directory.path().join(path.file_name().unwrap())).unwrap();
        }
    }
    assert_eq!(example_names(directory.path()), golden_names());
    fs::write(directory.path().join("example-extra.yml"), "on: push\n").unwrap();
    assert_ne!(example_names(directory.path()), golden_names());
}

fn snapshot(directory: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut entries: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    entries.sort();
    entries
}

#[test]
fn dogfood_examples_inspect_with_expected_output_and_execute_nothing() {
    for (name, title, run_name, job) in CASES {
        let expected = if run_name.is_empty() {
            job.to_owned()
        } else {
            format!(
                "Workflow: {title}\nRun name: {run_name} — ${{{{ inputs.mode }}}} (unevaluated; expression syntax not validated)\n{HEAD}{job}"
            )
        };
        let source = fs::read(example(name)).unwrap();

        // A copy beside sentinels. On Unix, every PATH command is replaced by one that leaves a
        // marker; the trap evidence is Unix-only, the golden assertions are not.
        let directory = tempfile::tempdir().unwrap();
        let bin = tempfile::tempdir().unwrap();
        let marker = directory.path().join("executed");
        #[cfg(unix)]
        for command in ["sh", "bash", "python", "python3", "git", "pwsh"] {
            use std::os::unix::fs::PermissionsExt;
            let path = bin.path().join(command);
            fs::write(
                &path,
                "#!/bin/sh\n/usr/bin/touch \"$WSR_EXECUTION_MARKER\"\n",
            )
            .unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            // Positive control: each trap leaves the marker when it is run. On Linux a child
            // forked concurrently by another test can briefly hold the new file open (ETXTBSY).
            let mut attempts = 0;
            let status = loop {
                match Command::new(&path)
                    .env("WSR_EXECUTION_MARKER", &marker)
                    .status()
                {
                    Err(error)
                        if error.kind() == std::io::ErrorKind::ExecutableFileBusy
                            && attempts < 100 =>
                    {
                        attempts += 1;
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    result => break result.unwrap(),
                }
            };
            assert!(status.success() && marker.exists(), "{command} trap");
            fs::remove_file(&marker).unwrap();
        }
        fs::write(directory.path().join(name), &source).unwrap();
        fs::write(directory.path().join("wsr.toml"), "invalid config sentinel").unwrap();
        let before = snapshot(directory.path());

        for file in [directory.path().join(name), example(name)] {
            let output = Command::new(env!("CARGO_BIN_EXE_wsr"))
                .arg("inspect")
                .arg(&file)
                .current_dir(directory.path())
                .env("PATH", bin.path())
                .env("WSR_EXECUTION_MARKER", &marker)
                .output()
                .expect("run inspection");
            assert_eq!(output.status.code(), Some(0), "{name}: {output:?}");
            assert!(output.stderr.is_empty(), "{name}: {output:?}");
            assert_eq!(
                String::from_utf8(output.stdout).unwrap(),
                expected,
                "{}",
                file.display()
            );
        }
        assert!(!marker.exists(), "{name}: a command was executed");
        assert_eq!(snapshot(directory.path()), before, "{name}");
        assert_eq!(fs::read(example(name)).unwrap(), source, "{name}");
    }
}

// `wsr run FILE --job steps` validates the whole file (inspection, `needs`, the 5-minute limit, the
// step and script limits, the variable scan) before it checks the host, the helper or HOME. With
// a relative HOME it then stops on one of the errors below, before any cache access, download or VM.
// Seeing one of them therefore means the file was accepted; a refused file gives a different message.
#[test]
fn shipped_vm_examples_pass_wsr_run_validation() {
    let names: Vec<_> = example_names(&workflows())
        .into_iter()
        .filter(|name| name.starts_with("example-vm-"))
        .collect();
    assert!(!names.is_empty());
    let apple_silicon = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    for name in names {
        let directory = tempfile::tempdir().unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_wsr"))
            .args(["run"])
            .arg(example(&name))
            .args(["--job", "steps"])
            .current_dir(directory.path())
            .env("HOME", "relative-home")
            .output()
            .expect("run wsr");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim_end().strip_prefix("error: ").unwrap_or("");
        let host_error = if apple_silicon {
            stderr.starts_with("wsr run: this build has no signed VM helper; ")
                || stderr == "wsr run: guest setup requires an absolute HOME"
        } else {
            stderr == "wsr run: guest setup requires macOS on Apple silicon"
        };
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(output.stdout.is_empty(), "{name}: {output:?}");
        assert!(host_error, "{name} was refused or failed early: {stderr}");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0, "{name}");
    }
}

// The decoded scripts of job `steps`, complete and in step order, as `wsr run` would receive them.
fn steps_scripts(name: &str) -> Vec<String> {
    steps_plan(name)
        .take_scripts("steps")
        .unwrap_or_else(|| panic!("{name} has no job `steps`"))
}

fn steps_plan(name: &str) -> wsr_gha::LiteralPlan {
    let raw = fs::read(example(name)).unwrap();
    wsr_gha::try_literal_plan_arm64(&raw).unwrap_or_else(|_| panic!("{name} is not a literal plan"))
}

// D-036's table scripts and the Bash and env examples, as compared with GitHub in tests/reference-runs.md.
// Changing any of these needs a new reference run, recorded there, before this test is updated.
#[test]
fn compared_scripts_match_the_recorded_github_reference_runs() {
    assert_eq!(
        steps_scripts("example-vm-scripts.yml"),
        [
            "printf 'b\\na\\n' | sort | head -n 1\n",
            "x=wsr; echo \"${x}-$((1 + 2))\"\n",
        ]
    );
    assert_eq!(
        steps_scripts("example-vm-missing.yml"),
        ["wsr-missing-command\n"]
    );
    let pipefail =
        "if shopt -oq pipefail; then echo \"pipefail on\"; else echo \"pipefail off\"; fi\n";
    assert_eq!(
        steps_scripts("example-vm-bash.yml"),
        [
            format!("arr=(one two three)\necho \"${{arr[1]}} of ${{#arr[@]}}\"\n{pipefail}"),
            format!("[[ abc == a* ]] && echo \"double brackets\"\n{pipefail}"),
        ]
    );
}

// As above, for the env example's scripts and the values each step gets after merging all three levels.
#[test]
fn compared_env_matches_the_recorded_github_reference_run() {
    assert_eq!(
        steps_scripts("example-vm-env.yml"),
        [
            "echo \"$LEVEL $JOB_WINS $STEP_WINS [${EMPTIED-unset}]\"\necho \"$level\"\n",
            "echo \"$YES $NO $COUNT $BELOW_ZERO $LOWEST $MINUS_ZERO $LARGE $QUOTED $MIXED $HEX_TEXT\"\nprintf '%s\\n' \"$TEXT\"\n",
            "echo \"$STEP_WINS $EMPTIED ${COUNT-unset}\"",
        ]
    );
    let inherited = [
        ("LEVEL", "workflow"),
        ("JOB_WINS", "job"),
        ("STEP_WINS", "job"),
        ("EMPTIED", "workflow"),
        ("level", "other case"),
    ];
    let own: [&[(&str, &str)]; 3] = [
        &[("STEP_WINS", "step"), ("EMPTIED", "")],
        &[
            ("YES", "true"),
            ("NO", "false"),
            ("COUNT", "3"),
            ("BELOW_ZERO", "-7"),
            ("LOWEST", "-999999999999999"),
            ("MINUS_ZERO", "-0"),
            ("LARGE", "999999999999999"),
            ("QUOTED", "1.10"),
            ("MIXED", "TrUe"),
            ("HEX_TEXT", "0xdeadbeef-build"),
            ("TEXT", "a'b $HOME `id` $(id) \"q\" \\\nlast"),
        ],
        &[],
    ];
    let expected = own.map(|own| {
        let pairs = inherited.iter().chain(own);
        pairs.map(|(k, v)| (k.to_string(), v.to_string())).collect()
    });
    let env = steps_plan("example-vm-env.yml").take_env("steps");
    assert_eq!(env, Some(Vec::from(expected)));
}
