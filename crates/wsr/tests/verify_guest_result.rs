use std::io::Write as _;
use std::process::{Command, Output, Stdio};

fn verify_with(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_wsr"))
        .arg("verify-guest-result")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input); // May be refused early.
    child.wait_with_output().unwrap()
}

fn frame(exit: u8, stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut bytes = b"WSR\x01".to_vec();
    bytes.push(exit);
    bytes.extend((stdout.len() as u32).to_be_bytes());
    bytes.extend((stderr.len() as u32).to_be_bytes());
    [bytes, stdout.to_vec(), stderr.to_vec()].concat()
}

fn expected(exit: u8, stdout: usize, stderr: usize) -> String {
    format!(
        "guest result: valid experimental frame\nexit code: {exit}\nstdout bytes: {stdout}\n\
         stderr bytes: {stderr}\nlimits: 1048576 combined log bytes; stdin is read to end of \
         stream without a deadline\nscope: decoded only; the result is untrusted and \
         unauthenticated, logs are not shown and nothing was executed\n"
    )
}

#[test]
fn valid_frames_report_counts_without_logs() {
    let secret_out = b"secret\x1b[31m\x00\xff";
    for (exit, out, err) in [(0, &b""[..], &b""[..]), (137, secret_out, b"\x07err\n")] {
        let output = verify_with(&[], &frame(exit, out, err));
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout, expected(exit, out.len(), err.len()));
    }
    // Exactly at the combined limit.
    let half = vec![b's'; 1 << 19];
    let output = verify_with(&[], &frame(1, &half, &half));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        expected(1, 1 << 19, 1 << 19)
    );
}

#[test]
fn invalid_frames_fail_with_fixed_messages_and_empty_stdout() {
    let valid = frame(0, b"secret", b"secret");
    let mut bad_version = valid.clone();
    bad_version[3] = 2;
    let mut oversized = frame(0, b"", b"");
    oversized[5..9].copy_from_slice(&(1u32 << 20).to_be_bytes());
    oversized[9..13].copy_from_slice(&1u32.to_be_bytes());
    let cases: [(&[u8], &str); 7] = [
        (b"", "guest result is truncated"),
        (b"secret secret", "guest result has an unknown format"),
        (&bad_version, "guest result has an unknown format"),
        (&valid[..valid.len() - 1], "guest result is truncated"),
        (
            &[valid.as_slice(), b"secret"].concat(),
            "guest result has trailing bytes",
        ),
        (&oversized, "guest result logs exceed the size limit"),
        (
            &[oversized.as_slice(), &[b's'; 64]].concat(),
            "guest result logs exceed the size limit",
        ),
    ];
    for (input, message) in cases {
        let output = verify_with(&[], input);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr,
            format!("error: wsr verify-guest-result: {message}\n")
        );
    }
}

#[test]
fn arguments_are_usage_errors() {
    for args in [&["secret"][..], &["--sha256", "00"]] {
        let output = verify_with(args, &frame(0, b"", b""));
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
    }
}

#[test]
fn expect_exit_matches_report_unchanged() {
    for exit in [0u8, 1, 37, 137, 255] {
        let code = exit.to_string();
        let output = verify_with(&["--expect-exit", &code], &frame(exit, b"out", b"e"));
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            expected(exit, 3, 1)
        );
    }
}

#[test]
fn expect_exit_mismatch_fails_without_echo() {
    for (declared, expect) in [(1u8, "0"), (0, "1"), (255, "254"), (37, "137")] {
        let output = verify_with(&["--expect-exit", expect], &frame(declared, b"secret", b""));
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            "error: wsr verify-guest-result: guest result exit code does not match the expected \
             code\n"
        );
    }
}

#[test]
fn expect_exit_validates_the_whole_frame_first() {
    let valid = frame(1, b"secret", b"");
    let cases: [(&[u8], &str); 3] = [
        (&valid[..valid.len() - 1], "guest result is truncated"),
        (
            &[valid.as_slice(), b"secret"].concat(),
            "guest result has trailing bytes",
        ),
        (b"secret secret", "guest result has an unknown format"),
    ];
    for (input, message) in cases {
        let output = verify_with(&["--expect-exit", "0"], input);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr,
            format!("error: wsr verify-guest-result: {message}\n")
        );
    }
}

#[test]
fn expect_exit_usage_errors() {
    let cases: [&[&str]; 7] = [
        &["--expect-exit"],
        &["--expect-exit", "256"],
        &["--expect-exit", "-1"],
        &["--expect-exit", "x"],
        &["--expect-exit", ""],
        &["--expect-exit", "1", "--expect-exit", "1"],
        &["--expect-exit", "1", "secret"],
    ];
    for args in cases {
        let output = verify_with(args, &frame(1, b"", b""));
        assert_eq!(output.status.code(), Some(2), "{args:?} {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
    }
}
