use std::io::Write as _;
use std::process::{Command, Output, Stdio};

// `slow` is the only job with a timeout; nothing else depends on it.
const FLOW: &str = "\
on: push
defaults: {run: {shell: sh}}
jobs:
  test:
    runs-on: ubuntu-24.04
    needs: [build]
    steps: [{run: touch one}, {run: touch two}]
  lint: {runs-on: ubuntu-24.04, steps: [{run: touch lint}]}
  build: {runs-on: ubuntu-24.04, steps: [{run: touch build}]}
  slow: {runs-on: ubuntu-24.04, timeout-minutes: 5, steps: [{run: touch slow}]}
";
const BUILD: &str = r#"["build",[],["touch build"]]"#;
const LINT: &str = r#"["lint",[],["touch lint"]]"#;
const TEST: &str = r#"["test",["build"],["touch one","touch two"]]"#;
const CHECK: [&str; 3] = ["--dry-run", "--literal-plan", "--check-plan"];
const SELECT: [&str; 4] = ["--job", "test", "--job", "lint"];
const MISMATCH: &str = "input does not equal the selected literal plan";

fn plan(jobs: &[&str]) -> String {
    format!(r#"["wsr:plan/sh@0.1.0",[{}]]"#, jobs.join(","))
}

fn run(args: &[&str], input: &str) -> Output {
    run_flow(FLOW, args, input)
}

/// Runs against a fresh copy of `flow` and proves that no script created a file.
fn run_flow(flow: &str, args: &[&str], input: &str) -> Output {
    let directory = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    std::fs::write(directory.path().join("flow.yml"), flow).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_wsr"));
    command.args(["run", "flow.yml"]).args(args);
    command.current_dir(&directory).stdin(Stdio::piped());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes()); // May be refused early.
    let output = child.wait_with_output().unwrap();
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
    output
}

/// The exact message also proves that neither scripts nor input are echoed.
fn assert_refused(select: &[&str], input: &str, message: &str) {
    let output = run(&[&CHECK, select].concat(), input);
    assert_eq!(output.status.code(), Some(1), "{input}: {output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let expected = format!("error: wsr run: flow.yml: --check-plan: {message}\n");
    assert_eq!(String::from_utf8_lossy(&output.stderr), expected, "{input}");
}

#[test]
fn equal_selected_plan_adds_one_scope_line_to_the_normal_preview() {
    let line = "Plan check: stdin plan equals the previewed literal plan (job order, IDs, prerequisites, scripts, no timeouts); plan origin, script syntax and safety not checked; nothing executed or granted\n";
    let selections: [(&[&str], &[&str]); 2] = [
        (&SELECT, &[BUILD, LINT, TEST]),
        (&SELECT[..2], &[BUILD, TEST]),
    ];
    for (select, jobs) in selections {
        let checked = run(&[&CHECK, select].concat(), &plan(jobs));
        assert_eq!(checked.status.code(), Some(0), "{checked:?}");
        assert!(checked.stderr.is_empty(), "{checked:?}");
        let stdout = String::from_utf8(checked.stdout).unwrap();
        assert_eq!(stdout.matches(line).count(), 1, "{stdout}");
        // Without the flag, stdin is ignored and the preview is otherwise identical.
        let normal = run(&[&CHECK[..2], select].concat(), "not a plan");
        assert_eq!(normal.status.code(), Some(0), "{normal:?}");
        assert_eq!(stdout.replace(line, "").as_bytes(), normal.stdout);
    }
}

#[test]
fn any_difference_from_the_selected_plan_is_refused() {
    let test = |needs: &str, scripts: &str| format!(r#"["test",[{needs}],[{scripts}]]"#);
    let scripts = r#""touch one","touch two""#;
    let changed = [
        test(r#""build""#, r#""touch one","touch owt""#), // Equal length.
        test(r#""build""#, r#""touch two","touch one""#),
        test(r#""build""#, r#""touch one""#),
        test("", scripts),
        test(r#""lint""#, scripts),
        test(r#""build","build""#, scripts),
        TEST.replacen("test", "Test", 1),
    ];
    for job in &changed {
        assert_refused(&SELECT, &plan(&[BUILD, LINT, job]), MISMATCH);
    }
    // Reordered independent jobs, then missing, extra and unselected ones.
    assert_refused(&SELECT, &plan(&[LINT, BUILD, TEST]), MISMATCH);
    assert_refused(&SELECT, &plan(&[BUILD, TEST]), MISMATCH);
    assert_refused(&SELECT[..2], &plan(&[BUILD, LINT, TEST]), MISMATCH);
    assert_refused(&SELECT[2..], &plan(&[BUILD]), MISMATCH);
}

#[test]
fn selected_timeouts_are_refused_because_the_format_has_none() {
    let slow = r#"["slow",[],["touch slow"]]"#;
    let message = "wsr:plan/sh@0.1.0 cannot represent a selected job's timeout-minutes";
    assert_refused(&["--job", "slow"], &plan(&[slow]), message);
    assert_refused(&[], &plan(&[BUILD, LINT, slow, TEST]), message);
}

#[test]
fn invalid_input_fails_the_same_validation_as_verify_plan() {
    let malformed = "input is not a valid wsr:plan/sh@0.1.0 plan";
    for input in ["", "secret", r#"["wsr:plan/sh@0.1.1",[]]"#] {
        assert_refused(&SELECT, input, malformed);
    }
    let rule = "jobs need unique IDs, earlier prerequisites and nonblank scripts without NUL";
    assert_refused(&SELECT, &plan(&[TEST, BUILD]), rule);
    let expression = BUILD.replace("touch build", "${{ secret }}");
    assert_refused(
        &SELECT,
        &plan(&[&expression]),
        "a script contains an expression",
    );
    let unsafe_id = LINT.replace("\"lint", "\"a b");
    assert_refused(
        &SELECT,
        &plan(&[&unsafe_id]),
        "a job ID is not a safe ASCII identifier",
    );
    let large = plan(&[BUILD, LINT, TEST]) + &" ".repeat(1024 * 1024);
    assert_refused(&SELECT, &large, "input exceeds 1048576 bytes");
}

#[test]
fn check_plan_requires_dry_run_and_literal_plan() {
    for args in [&CHECK[2..], &CHECK[1..], &["--dry-run", "--check-plan"]] {
        let output = run(args, "");
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("required arguments were not provided"),
            "{stderr}"
        );
    }
}

/// A 0.1.0 job and the fourth JSON value that makes it a 0.2.0 one.
type Timed<'a> = (&'a str, &'a str);

fn timed(jobs: &[Timed]) -> String {
    let job = |(job, minutes): &Timed| format!("{},{minutes}]", &job[..job.len() - 1]);
    let jobs: Vec<_> = jobs.iter().map(job).collect();
    format!(r#"["wsr:plan/sh@0.2.0",[{}]]"#, jobs.join(","))
}

const SLOW: &str = r#"["slow",[],["touch slow"]]"#;

#[test]
fn timed_plan_equal_to_the_selection_is_accepted() {
    let line = "Plan check: stdin plan equals the previewed literal plan (job order, IDs, prerequisites, scripts, timeouts); plan origin, script syntax and safety not checked; nothing executed or granted\n";
    let all = [(BUILD, "null"), (LINT, "null"), (SLOW, "5"), (TEST, "null")];
    let selections: [(&[&str], &[Timed]); 3] = [
        (&[], &all),
        (&["--job", "slow"], &all[2..3]),
        (&["--job", "lint"], &all[1..2]),
    ];
    for (select, jobs) in selections {
        let checked = run(&[&CHECK, select].concat(), &timed(jobs));
        assert_eq!(checked.status.code(), Some(0), "{checked:?}");
        assert!(checked.stderr.is_empty(), "{checked:?}");
        let stdout = String::from_utf8(checked.stdout).unwrap();
        assert_eq!(stdout.matches(line).count(), 1, "{stdout}");
        let normal = run(&[&CHECK[..2], select].concat(), "");
        assert_eq!(stdout.replace(line, "").as_bytes(), normal.stdout);
    }
}

#[test]
fn timed_plan_with_any_other_timeout_is_refused() {
    let slow = ["--job", "slow"];
    // Different, in seconds, then absent.
    for minutes in ["6", "300", "4294967295", "null"] {
        assert_refused(&slow, &timed(&[(SLOW, minutes)]), MISMATCH);
    }
    // Extra, then moved to another job.
    assert_refused(&["--job", "lint"], &timed(&[(LINT, "5")]), MISMATCH);
    let moved = [(BUILD, "null"), (LINT, "5"), (SLOW, "null"), (TEST, "null")];
    assert_refused(&[], &timed(&moved), MISMATCH);
    let script = SLOW.replace("touch slow", "touch wols");
    assert_refused(&slow, &timed(&[(&script, "5")]), MISMATCH);
    let malformed = "input is not a valid wsr:plan/sh@0.2.0 plan";
    for minutes in ["0", "\"5\"", "5,null"] {
        assert_refused(&slow, &timed(&[(SLOW, minutes)]), malformed);
    }
}

// `test` needs `build` (5); `bare` declares no timeout; `long` (9) is unrelated to both.
const TIMED: &str = "\
on: push
defaults: {run: {shell: sh}}
jobs:
  build: {runs-on: ubuntu-24.04, timeout-minutes: 5, steps: [{run: touch build}]}
  test: {runs-on: ubuntu-24.04, needs: [build], timeout-minutes: 3, steps: [{run: touch test}]}
  after: {runs-on: ubuntu-24.04, needs: bare, timeout-minutes: 1, steps: [{run: touch after}]}
  bare: {runs-on: ubuntu-24.04, needs: [build], steps: [{run: touch bare}]}
  long: {runs-on: ubuntu-24.04, timeout-minutes: 9, steps: [{run: touch long}]}
";
const LIMIT: &str = "--max-job-minutes";
const OVER: &str = "error: wsr run: flow.yml: every selected job must declare a timeout within --max-job-minutes\n";

#[test]
fn max_job_minutes_accepts_a_selection_within_the_limit_and_says_it_is_not_enforced() {
    for (select, limit) in [("test", "5"), ("test", "4294967295"), ("long", "9")] {
        let args = [&CHECK[..2], &["--job", select]].concat();
        let output = run_flow(TIMED, &[&args[..], &[LIMIT, limit]].concat(), "");
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        let line = format!(
            "Timeout policy: every selected job declares at most {limit} minutes; declarations only, not enforced\n"
        );
        assert_eq!(stdout.matches(&line).count(), 1, "{stdout}");
        // Otherwise identical to the default preview, which has no policy line.
        let normal = run_flow(TIMED, &args, "");
        assert_eq!(stdout.replace(&line, "").as_bytes(), normal.stdout);
        assert!(!String::from_utf8_lossy(&normal.stdout).contains("Timeout policy"));
    }
}

#[test]
fn max_job_minutes_refuses_a_longer_or_absent_timeout_in_the_selected_closure() {
    // Its own timeout, a longer prerequisite, an absent own timeout, and the whole workflow.
    let cases: [(&[&str], &str); 6] = [
        (&["--job", "after"], "9"),
        (&["--job", "long"], "8"),
        (&["--job", "test"], "4"),
        (&["--job", "bare"], "9"),
        (&["--job", "test", "--job", "long"], "5"),
        (&[], "4294967295"),
    ];
    for (select, limit) in cases {
        let args = [&CHECK[..2], select, &[LIMIT, limit]].concat();
        let output = run_flow(TIMED, &args, "");
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), OVER, "{args:?}");
    }
}

#[test]
fn max_job_minutes_fails_before_check_plan_reads_stdin() {
    let select = ["--job", "test"];
    let refused = run_flow(
        TIMED,
        &[&CHECK, &select[..], &[LIMIT, "4"]].concat(),
        "secret",
    );
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(refused.stdout.is_empty(), "{refused:?}");
    assert_eq!(String::from_utf8_lossy(&refused.stderr), OVER);
    let build = r#"["build",[],["touch build"],5]"#;
    let input = format!(r#"["wsr:plan/sh@0.2.0",[{build},["test",["build"],["touch test"],3]]]"#);
    let accepted = run_flow(
        TIMED,
        &[&CHECK, &select[..], &[LIMIT, "5"]].concat(),
        &input,
    );
    assert_eq!(accepted.status.code(), Some(0), "{accepted:?}");
    let stdout = String::from_utf8(accepted.stdout).unwrap();
    assert!(stdout.contains("Plan check: ") && stdout.contains("Timeout policy: "));
}

#[test]
fn max_job_minutes_needs_a_positive_u32_literal_plan_and_dry_run() {
    let values = ["", "0", "-1", "1.5", "4294967296"].map(|n| format!("{LIMIT}={n}"));
    let mut cases: Vec<Vec<&str>> = vec![
        vec!["--dry-run", LIMIT, "5"],
        vec!["--literal-plan", LIMIT, "5"],
        vec![LIMIT, "5"],
    ];
    cases.extend(values.iter().map(|value| vec![value.as_str()]));
    cases.extend([vec![LIMIT], vec![LIMIT, "5", LIMIT, "5"]]);
    for args in &mut cases[3..] {
        args.splice(0..0, CHECK[..2].iter().copied());
    }
    for args in &cases {
        let output = run_flow(TIMED, args, "");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("--max-job-minutes <N>"), "{stderr}");
    }
}

const PIN: &str = "--plan-sha256";
const PINNED: &str = "Plan pin: stdin bytes match the SHA-256 pin before decoding; exact bytes only, not proof of origin, review or trust\n";

fn sha256(input: &str) -> String {
    use sha2::{Digest as _, Sha256};
    Sha256::digest(input)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn plan_sha256_pins_exact_bytes_and_still_compares_the_plan() {
    let input = plan(&[BUILD, LINT, TEST]);
    let pin = sha256(&input);
    let pinned = run(&[&CHECK, &SELECT[..], &[PIN, &pin]].concat(), &input);
    assert_eq!(pinned.status.code(), Some(0), "{pinned:?}");
    assert!(pinned.stderr.is_empty(), "{pinned:?}");
    let stdout = String::from_utf8(pinned.stdout).unwrap();
    assert_eq!(stdout.matches(PINNED).count(), 1, "{stdout}");
    // Otherwise identical to the unpinned check.
    let unpinned = run(&[&CHECK, &SELECT[..]].concat(), &input);
    assert_eq!(stdout.replace(PINNED, "").as_bytes(), unpinned.stdout);
    let refused = "SHA-256 of stdin does not match --plan-sha256";
    // A semantically equal plan with other bytes, then invalid JSON, both fail on the digest.
    assert_refused(
        &[&SELECT[..], &[PIN, &pin]].concat(),
        &format!("{input} "),
        refused,
    );
    assert_refused(&[&SELECT[..], &[PIN, &pin]].concat(), "secret", refused);
    // The size bound precedes hashing; a matching digest still needs semantic equality.
    let large = input.clone() + &" ".repeat(1024 * 1024);
    let pin_large = [PIN, &sha256(&large)];
    assert_refused(
        &[&SELECT[..], &pin_large].concat(),
        &large,
        "input exceeds 1048576 bytes",
    );
    let other = plan(&[BUILD, TEST]);
    let pin_other = [PIN, &sha256(&other)];
    assert_refused(&[&SELECT[..], &pin_other].concat(), &other, MISMATCH);
}

#[test]
fn plan_sha256_combines_with_the_source_pin() {
    let input = plan(&[BUILD, LINT, TEST]);
    let pin = sha256(&input);
    let args = [&CHECK, &SELECT[..], &[PIN, &pin]].concat();
    let source = sha256(FLOW);
    let both = run(&[&args[..], &["--source-sha256", &source]].concat(), &input);
    assert_eq!(both.status.code(), Some(0), "{both:?}");
    let stdout = String::from_utf8(both.stdout).unwrap();
    assert!(
        stdout.contains(PINNED) && stdout.contains("Source pin: "),
        "{stdout}"
    );
    // A wrong source pin fails first, before stdin is read.
    let wrong = run(
        &[&args[..], &["--source-sha256", &"0".repeat(64)]].concat(),
        &input,
    );
    assert_eq!(wrong.status.code(), Some(1), "{wrong:?}");
    let stderr = String::from_utf8_lossy(&wrong.stderr);
    assert!(
        stderr.contains("does not match --source-sha256"),
        "{stderr}"
    );
}

#[test]
fn plan_sha256_must_be_lowercase_hex_and_needs_check_plan() {
    let input = plan(&[BUILD, LINT, TEST]);
    let upper = sha256(&input).to_uppercase();
    for pin in [
        upper.as_str(),
        &"a".repeat(63),
        &"a".repeat(65),
        &"g".repeat(64),
        "",
    ] {
        let output = run(&[&CHECK, &SELECT[..], &[PIN, pin]].concat(), &input);
        assert_eq!(output.status.code(), Some(1), "{pin}: {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let expected =
            "error: wsr run: --plan-sha256 must be 64 lowercase hexadecimal characters\n";
        assert_eq!(String::from_utf8_lossy(&output.stderr), expected, "{pin}");
    }
    let pin = sha256(&input);
    for args in [&CHECK[..2], &CHECK[..1], &[][..]] {
        let output = run(&[args, &[PIN, &pin]].concat(), &input);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("required arguments were not provided"),
            "{stderr}"
        );
    }
}

#[test]
fn check_plan_refuses_an_arm64_literal_plan_before_reading_stdin() {
    let flow = FLOW.replace("ubuntu-24.04", "ubuntu-24.04-arm");
    let arm64 = ["--check-linux", "--linux-arch", "arm64"];
    let output = run_flow(&flow, &[&CHECK[..], &arm64[..]].concat(), "secret");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: wsr run: --check-plan cannot verify --linux-arch arm64 because plan schemas record no target architecture\n"
    );
}

const PRINT: [&str; 3] = ["--dry-run", "--literal-plan", "--print-script"];
// Only the first script ends in a newline; the quoted one decodes to a raw ESC byte.
const SCRIPTS: &str = r#"
on: push
defaults: {run: {shell: sh}}
jobs:
  build:
    runs-on: ubuntu-24.04
    timeout-minutes: 5
    steps:
      - run: |
          touch "a b"

            printf '%s\n' "$HOME" 'é'
      - run: |-
          touch two
          touch three
  test:
    runs-on: ubuntu-24.04
    needs: build
    timeout-minutes: 9
    steps: [{run: "touch \e[0m"}]
"#;

/// Refusals never write a byte to stdout; the exact message proves nothing is echoed.
fn assert_not_printed(flow: &str, args: &[&str], input: &str, message: &str) {
    let output = run_flow(flow, &[&PRINT, args].concat(), input);
    assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
    assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
    let expected = format!("error: wsr run: flow.yml: {message}\n");
    assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
}

#[test]
fn print_script_writes_only_the_exact_bytes_of_the_selected_step() {
    let arm64 = SCRIPTS.replace("ubuntu-24.04", "ubuntu-24.04-arm");
    let arm64_flags: &[&str] = &["--check-linux", "--linux-arch", "arm64"];
    let x64_flags: &[&str] = &["--check-linux", "--check-shells", "--max-job-minutes", "9"];
    let scripts = [
        (
            "build:1",
            "touch \"a b\"\n\n  printf '%s\\n' \"$HOME\" 'é'\n",
        ),
        ("build:2", "touch two\ntouch three"),
        ("test:1", "touch \u{1b}[0m"),
    ];
    for (selector, script) in scripts {
        for (flow, flags) in [
            (SCRIPTS, &[][..]),
            (SCRIPTS, x64_flags),
            (&arm64, arm64_flags),
        ] {
            let output = run_flow(flow, &[&PRINT[..], &[selector], flags].concat(), "");
            assert_eq!(output.status.code(), Some(0), "{selector}: {output:?}");
            assert_eq!(output.stdout, script.as_bytes(), "{selector}: {output:?}");
            assert!(output.stderr.is_empty(), "{output:?}");
        }
    }
}

#[test]
fn print_script_refuses_absent_jobs_and_steps() {
    for selector in ["deploy:1", "Build:1", " build:1"] {
        let message = "--print-script names a job that is not in the literal plan";
        assert_not_printed(SCRIPTS, &[selector], "", message);
    }
    for selector in ["build:3", "test:2", "build:4294967295"] {
        let message = "--print-script names a step beyond the job's last step";
        assert_not_printed(SCRIPTS, &[selector], "", message);
    }
}

#[test]
fn print_script_writes_nothing_when_the_plan_or_a_requested_check_fails() {
    // An unsupported field in another job still rejects the whole file.
    let outside = SCRIPTS.replace("needs: build", "needs: build\n    env: {A: b}");
    let output = run_flow(&outside, &[&PRINT, &["build:1"][..]].concat(), "");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let rule = "error: wsr run: flow.yml: --literal-plan accepts only ";
    assert!(stderr.starts_with(rule), "{stderr}");
    assert!(!stderr.contains("touch"), "{stderr}");

    // Checks cover every job, not only the printed one.
    let timeout = "every selected job must declare a timeout within --max-job-minutes";
    assert_not_printed(SCRIPTS, &["build:1", LIMIT, "8"], "", timeout);
    let zeros = "0".repeat(64);
    let pin = "SHA-256 of the workflow file does not match --source-sha256";
    assert_not_printed(SCRIPTS, &["build:1", "--source-sha256", &zeros], "", pin);
    let mismatch = format!("--check-plan: {MISMATCH}");
    let args = ["build:1", "--check-plan"];
    let one = r#"["wsr:plan/sh@0.2.0",[["build",[],["touch two"],5]]]"#;
    assert_not_printed(SCRIPTS, &args, one, &mismatch);
}

#[test]
fn print_script_composes_with_an_equal_check_plan() {
    let args = [&PRINT[..], &["test:2", "--check-plan"]].concat();
    let input = plan(&[BUILD, LINT, TEST]);
    let flow = FLOW.split("  slow:").next().unwrap();
    let output = run_flow(flow, &args, &input);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"touch two");
}

#[test]
fn print_script_usage_errors_write_nothing_to_stdout() {
    let selectors = [
        "",
        "build",
        ":1",
        "build:",
        "build:0",
        "build:+1",
        "build:-1",
        "build: 1",
        "build:0x1",
        "build:1:1",
        "build:4294967296",
    ];
    let mut cases: Vec<Vec<&str>> = selectors.map(|s| [&PRINT[..], &[s]].concat()).to_vec();
    cases.push(vec!["--dry-run", "--print-script", "build:1"]);
    cases.push(vec!["--literal-plan", "--print-script", "build:1"]);
    let shaping: [&[&str]; 7] = [
        &["--job", "build"],
        &["--layers"],
        &["--max-parallel", "1"],
        &["--steps"],
        &["--timeouts"],
        &["--longest-chain"],
        &["--print-script", "build:2"],
    ];
    cases.extend(shaping.map(|flags| [&PRINT[..], &["build:1"], flags].concat()));
    for args in cases {
        let output = run_flow(SCRIPTS, &args, "");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("--print-script"), "{args:?}: {stderr}");
        assert!(!stderr.contains("unexpected"), "{args:?}: {stderr}");
    }
}
