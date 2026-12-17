use std::io::Write as _;
use std::process::{Command, Output, Stdio};

fn wsr(args: &[&str], stdin: Stdio) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wsr"));
    command.arg("verify-plan").args(args).stdin(stdin);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

fn verify(input: &[u8]) -> Output {
    verify_with(&[], input)
}

fn verify_with(args: &[&str], input: &[u8]) -> Output {
    let mut child = wsr(args, Stdio::piped()).spawn().unwrap();
    let _ = child.stdin.take().unwrap().write_all(input); // May be refused early.
    child.wait_with_output().unwrap()
}

fn plan(jobs: &str) -> String {
    format!(r#"["wsr:plan/sh@0.1.0",[{jobs}]]"#)
}

fn assert_valid(output: &Output, jobs: usize, steps: usize) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let expected = format!(
        "plan: valid experimental sh plan\njobs: {jobs}\nsteps: {steps}\n\
         scope: structure only; nothing was executed or granted, no provider was loaded, \
         and the plan's origin, script syntax and safety are not checked\n"
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

/// The exact message also proves that no input is echoed.
fn assert_error(input: impl AsRef<[u8]>, message: &str) {
    assert_error_with(&[], input, message);
}

fn assert_error_with(args: &[&str], input: impl AsRef<[u8]>, message: &str) {
    let output = verify_with(args, input.as_ref());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr, format!("error: wsr verify-plan: {message}\n"));
}

#[test]
fn valid_plans_report_only_counts_and_never_execute() {
    let ordered = r#" ["_b-1",[],["echo secret","echo $HOME ${x}"]], ["A",["_b-1"],["true"]],
        ["c",["A","_b-1"],["a\nb","c","d"]] "#;
    assert_valid(&verify(plan(ordered).as_bytes()), 3, 6);
    let directory = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let input = directory.path().join("plan.json");
    std::fs::write(&input, plan(r#"["build",[],["touch executed"]]"#)).unwrap();
    let mut command = wsr(&[], std::fs::File::open(&input).unwrap().into());
    assert_valid(&command.current_dir(&directory).output().unwrap(), 1, 1);
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
}

#[test]
fn malformed_shapes_fail_without_echo() {
    let malformed = "input is not a valid wsr:plan/sh@0.1.0 plan";
    // One input per line, starting with an empty one.
    let inputs = r#"
secret
[]
["wsr:plan/sh@0.1.0"]
["wsr:plan/sh@0.1.1",[["secret",[],["true"]]]]
[1,[["secret",[],["true"]]]]
["wsr:plan/sh@0.1.0",[["secret",[],["true"]]]] []
["wsr:plan/sh@0.1.0",[["secret",[],["true"]]]
["wsr:plan/sh@0.1.0",[["secret",[],["true"]]],null]
{"schema":"wsr:plan/sh@0.1.0","jobs":[["secret",[],["true"]]]}
["wsr:plan/sh@0.1.0",{"secret":[[],["true"]]}]"#;
    for input in inputs.lines() {
        assert_error(input, malformed);
    }
    let jobs = r#"null
{"id":"secret","needs":[],"scripts":["true"]}
["secret",[]]
["secret",[],["true"],null]
[1,[],["true"]]
["secret","a",["true"]]
["secret",[],"true"]
["secret",[],[["true"]]]"#;
    for job in jobs.lines() {
        assert_error(plan(job), malformed);
    }
    assert_error(
        b"[\"wsr:plan/sh@0.1.0\",[[\"a\",[],[\"\xff\"]]]]",
        malformed,
    );
}

#[test]
fn unsafe_ids_expressions_and_invalid_graphs_fail_without_echo() {
    for id in ["", "1a", "-a", "a b", "a.b", "é", r"a\n", r"a\u0000"] {
        let job = format!(r#"["{id}",[],["true"]]"#);
        assert_error(plan(&job), "a job ID is not a safe ASCII identifier");
    }
    // The second is the JSON-escaped spelling of the same text.
    for script in ["echo ${{ secrets.TOKEN }}", r"echo \u0024{{ secret }}"] {
        let input = plan(&format!(r#"["a",[],["true","{script}"]]"#));
        assert_error(input, "a script contains an expression");
    }
    // No jobs, scripts, repeated IDs, then self, unknown and later prerequisites.
    let plans = r#"
["a",[],[]]
["a",[],["true"," \n"]]
["a",[],["secret\u0000"]]
["a",[],["true"]],["a",[],["true"]]
["a",["a"],["true"]]
["a",["secret"],["true"]]
["b",["a"],["true"]],["a",[],["true"]]"#;
    let rule = "jobs need unique IDs, earlier prerequisites and nonblank scripts without NUL";
    for jobs in plans.lines() {
        assert_error(plan(jobs), rule);
    }
}

#[test]
fn size_limit_accepts_exactly_one_mebibyte() {
    let mut input = plan(r#"["a",[],["true"]]"#).into_bytes();
    input.resize(1024 * 1024, b' ');
    assert_valid(&verify(&input), 1, 1);
    input.push(b' ');
    assert_error(input, "input exceeds 1048576 bytes");
}

#[cfg(unix)]
#[test]
fn unreadable_input_fails_before_output() {
    let directory = std::fs::File::open(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let output = wsr(&[], directory.into()).output().unwrap();
    assert!(output.status.code() == Some(1) && output.stdout.is_empty());
    assert!(output.stderr.starts_with(b"error: wsr verify-plan: read: "));
}

#[test]
fn help_states_scope_and_arguments_are_usage_errors() {
    let output = wsr(&["--help"], Stdio::null()).output().unwrap();
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success() && help.contains("never executed"));
    for arg in ["plan.json", "--max-bytes"] {
        let usage = wsr(&[arg], Stdio::null()).status().unwrap();
        assert_eq!(usage.code(), Some(2), "{arg}");
    }
}

fn timed(jobs: &str) -> String {
    plan(jobs).replace("0.1.0", "0.2.0")
}

#[test]
fn timed_plans_accept_null_or_positive_u32_minutes() {
    let jobs =
        r#"["a",[],["true"],null],["b",["a"],["true","true"],1],["c",[],["true"],4294967295]"#;
    assert_valid(&verify(timed(jobs).as_bytes()), 3, 4);
    let mut input = timed(r#"["a",[],["true"],5]"#).into_bytes();
    input.resize(1024 * 1024, b' ');
    assert_valid(&verify(&input), 1, 1);
    input.push(b' ');
    assert_error(input, "input exceeds 1048576 bytes");
}

#[test]
fn timed_plans_require_exactly_four_strict_fields_and_a_known_version() {
    let malformed = "input is not a valid wsr:plan/sh@0.2.0 plan";
    let minutes = r#"0 -0 -1 1.5 5.0 5e0 4294967296 "5" "secret" true [5] {} null,null 5,"secret""#;
    for minutes in minutes.split(' ') {
        let job = format!(r#"["secret",[],["true"],{minutes}]"#);
        assert_error(timed(&job), malformed);
    }
    // Triples are only 0.1.0 jobs, quadruples only 0.2.0 ones, in any position.
    let [triple, quadruple] = [r#"["a",[],["true"]]"#, r#"["b",[],["true"],5]"#];
    assert_error(timed(triple), malformed);
    assert_error(timed(&format!("{quadruple},{triple}")), malformed);
    let old = "input is not a valid wsr:plan/sh@0.1.0 plan";
    assert_error(plan(quadruple), old);
    for version in ["0.2.1", "0.2", "0.3.0", "0.2.0 "] {
        assert_error(plan(quadruple).replace("0.1.0", version), old);
    }
}

#[test]
fn timed_plans_keep_id_expression_and_graph_rules() {
    let rule = "jobs need unique IDs, earlier prerequisites and nonblank scripts without NUL";
    let cases = [
        (
            r#"["a b",[],["true"],5]"#,
            "a job ID is not a safe ASCII identifier",
        ),
        (
            r#"["a",[],["${{ secret }}"],5]"#,
            "a script contains an expression",
        ),
        (r#"["a",["secret"],["true"],5]"#, rule),
        ("", rule),
    ];
    for (jobs, message) in cases {
        assert_error(timed(jobs), message);
    }
}

const OVER_LIMIT: &str = "every job must declare a timeout within --max-job-minutes";

#[test]
fn max_job_minutes_accepts_declared_timeouts_up_to_the_limit() {
    let policy = |limit: &str, jobs: &str, counts: &str| {
        let output = verify_with(&["--max-job-minutes", limit], timed(jobs).as_bytes());
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let expected = format!(
            "plan: valid experimental sh plan\n{counts}\n\
             timeout policy: every job declares at most {limit} minutes; not enforced\n\
             scope: structure only; nothing was executed or granted, no provider was loaded, \
             and the plan's origin, script syntax and safety are not checked\n"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    };
    let jobs = r#"["a",[],["true"],4],["b",["a"],["true","true"],5]"#;
    policy("5", jobs, "jobs: 2\nsteps: 3");
    policy("1", r#"["a",[],["true"],1]"#, "jobs: 1\nsteps: 1");
    let longest = r#"["a",[],["true"],4294967295]"#;
    policy("4294967295", longest, "jobs: 1\nsteps: 1");
}

#[test]
fn max_job_minutes_rejects_longer_or_undeclared_timeouts_in_any_job_without_echo() {
    let limit = ["--max-job-minutes", "5"];
    // Each plan is valid without the policy.
    let plans = [
        timed(r#"["secret",[],["true"],6]"#),
        timed(r#"["a",[],["true"],5],["secret",["a"],["true"],6]"#),
        timed(r#"["secret",[],["true"],6],["b",[],["true"],5]"#),
        timed(r#"["secret",[],["true"],4294967295]"#),
        timed(r#"["secret",[],["true"],null]"#),
        timed(r#"["a",[],["true"],5],["secret",[],["true"],null]"#),
        plan(r#"["secret",[],["true"]]"#),
    ];
    for input in plans {
        assert_eq!(verify(input.as_bytes()).status.code(), Some(0), "{input}");
        assert_error_with(&limit, input, OVER_LIMIT);
    }
    let undeclared = timed(r#"["secret",[],["true"],null]"#);
    let unlimited = ["--max-job-minutes", "4294967295"];
    assert_error_with(&unlimited, undeclared, OVER_LIMIT);
}

#[test]
fn max_job_minutes_applies_only_after_plan_validation() {
    let limit = ["--max-job-minutes", "5"];
    let cases = [
        (
            timed(r#"["a",[],["true"],6],["b",[],["true"],0]"#),
            "input is not a valid wsr:plan/sh@0.2.0 plan",
        ),
        (
            timed(r#"["a b",[],["true"],6]"#),
            "a job ID is not a safe ASCII identifier",
        ),
        (
            timed(r#"["a",[],["${{ secret }}"],null]"#),
            "a script contains an expression",
        ),
        (
            timed(r#"["a",["secret"],["true"],6]"#),
            "jobs need unique IDs, earlier prerequisites and nonblank scripts without NUL",
        ),
        (" ".repeat(1024 * 1024 + 1), "input exceeds 1048576 bytes"),
    ];
    for (input, message) in cases {
        assert_error_with(&limit, input, message);
    }
}

#[test]
fn max_job_minutes_needs_one_positive_u32() {
    let flag = "--max-job-minutes";
    let usage = |args: &[&str]| {
        let output = wsr(args, Stdio::null()).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("--max-job-minutes <N>"), "{stderr}");
    };
    usage(&[flag]);
    usage(&[flag, "5", flag, "5"]);
    for value in ["", "0", "-1", "1.5", "5m", "4294967296"] {
        usage(&[&format!("{flag}={value}")]);
    }
    let output = wsr(&["--help"], Stdio::null()).output().unwrap();
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("--max-job-minutes <N>") && help.contains("does not enforce"));
}

const SCOPE: &str = "scope: structure only; nothing was executed or granted, no provider was loaded, \
                     and the plan's origin, script syntax and safety are not checked\n";

/// Roots `a` and the later `c` share layer 1; `d` repeats a prerequisite and follows `b`.
const LAYERED: &str = r#"["a",[],["true"]],["b",["a"],["true"]],["c",[],["true"]],
    ["d",["b","a","a"],["true","true"]],["e",["c"],["true"]]"#;
const LAYER_COUNTS: &str = "layer 1 jobs: 2\nlayer 2 jobs: 2\nlayer 3 jobs: 1\n";

fn assert_layers(args: &[&str], input: &str, expected: &str) {
    let output = verify_with(args, input.as_bytes());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

#[test]
fn layers_count_jobs_by_earliest_dependency_layer_in_both_schemas() {
    let expected =
        format!("plan: valid experimental sh plan\njobs: 5\nsteps: 6\n{LAYER_COUNTS}{SCOPE}");
    assert_layers(&["--layers"], &plan(LAYERED), &expected);
    let timed_jobs = r#"["a",[],["true"],null],["b",["a"],["true"],5],["c",[],["true"],null],
        ["d",["b","a","a"],["true","true"],1],["e",["c"],["true"],null]"#;
    assert_layers(&["--layers"], &timed(timed_jobs), &expected);
    let single = "plan: valid experimental sh plan\njobs: 1\nsteps: 1\nlayer 1 jobs: 1\n";
    assert_layers(
        &["--layers"],
        &plan(r#"["secret",[],["true"]]"#),
        &format!("{single}{SCOPE}"),
    );
}

#[test]
fn layers_combine_with_max_job_minutes_after_the_timeout_check() {
    let jobs = r#"["a",[],["true"],5],["b",["a","a"],["true"],4],["c",[],["true"],1]"#;
    let expected = "plan: valid experimental sh plan\njobs: 3\nsteps: 3\n\
                    layer 1 jobs: 2\nlayer 2 jobs: 1\n\
                    timeout policy: every job declares at most 5 minutes; not enforced\n";
    let args = ["--layers", "--max-job-minutes", "5"];
    assert_layers(&args, &timed(jobs), &format!("{expected}{SCOPE}"));
    let over = timed(r#"["a",[],["true"],5],["secret",["a"],["true"],6]"#);
    assert_error_with(&args, over, OVER_LIMIT);
    assert_error_with(&args, plan(r#"["secret",[],["true"]]"#), OVER_LIMIT);
}

#[test]
fn layers_refuse_invalid_plans_without_partial_output_or_echo() {
    let rule = "jobs need unique IDs, earlier prerequisites and nonblank scripts without NUL";
    let cases = [
        (plan(r#"["b",["secret"],["true"]]"#), rule),
        (plan(r#"["b",["a"],["true"]],["a",[],["true"]]"#), rule),
        (plan(r#"["a",[],["true"]],["a",[],["true"]]"#), rule),
        (
            plan(r#"["a b",[],["true"]]"#),
            "a job ID is not a safe ASCII identifier",
        ),
        (
            plan(r#"["a",[],["${{ secret }}"]]"#),
            "a script contains an expression",
        ),
        (
            timed(r#"["secret",[],["true"],0]"#),
            "input is not a valid wsr:plan/sh@0.2.0 plan",
        ),
        (" ".repeat(1024 * 1024 + 1), "input exceeds 1048576 bytes"),
    ];
    for (input, message) in cases {
        assert_error_with(&["--layers"], input, message);
    }
    let output = wsr(&["--layers", "--layers"], Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let output = wsr(&["--help"], Stdio::null()).output().unwrap();
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("--layers")
    );
}
