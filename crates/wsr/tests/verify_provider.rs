use std::io::Write as _;
use std::process::{Command, Output, Stdio};

// FIPS 180-2 vectors, plus binary vectors computed independently with `shasum -a 256`.
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const MILLION_A: &str = "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0";
const WASM_HEADER: &str = "93a44bbb96c751218e4c00d479e4c14358122a389acca16205b1e4d0dc5f9476";
const ALL_BYTES_X300: &str = "f8b0585eb91f58c007a5634362c9f90d8543822c113f702523bc7b73408a9392";

fn wsr(args: &[&str], stdin: Stdio) -> std::process::Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wsr"));
    command.args(args).stdin(stdin).stdout(Stdio::piped());
    command.stderr(Stdio::piped()).spawn().expect("spawn wsr")
}

fn verify(pin: &str, input: &[u8]) -> Output {
    let mut child = wsr(&["verify-provider", "--sha256", pin], Stdio::piped());
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().expect("wait wsr")
}

fn assert_error(output: &Output, message: &str) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr, format!("error: wsr verify-provider: {message}"));
    assert!(
        !stderr.contains(&ABC[..16]) && !stderr.contains("abd"),
        "{stderr}"
    );
}

#[test]
fn matching_digests_succeed_with_explicit_digest_only_scope() {
    let all_bytes: Vec<u8> = (0..=255u8).cycle().take(256 * 300).collect();
    for (pin, input) in [
        (ABC, b"abc".to_vec()),
        (MILLION_A, vec![b'a'; 1_000_000]),
        (WASM_HEADER, b"\0asm\x01\0\0\0".to_vec()),
        (ALL_BYTES_X300, all_bytes),
    ] {
        let output = verify(pin, &input);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            "sha256: matches pin\nscope: byte digest only; the artifact was not loaded or \
             executed, and its authenticity, identity, protocol and Component validity are not checked\n"
        );
    }
}

#[test]
fn mismatch_empty_and_malformed_input_fail_without_echo() {
    assert_error(&verify(ABC, b"abd"), "sha256 does not match the pin\n");
    let empty = "input is empty; pipe the provider artifact\n";
    assert_error(&verify(ABC, b""), empty);
    let upper = ABC.to_uppercase();
    let prefixed = format!("sha256:{}", &ABC[7..]);
    for pin in [
        "",
        &ABC[..63],
        &format!("{ABC}0"),
        &upper,
        &prefixed,
        "g".repeat(64).as_str(),
    ] {
        let malformed = "--sha256 must be 64 lowercase hexadecimal characters\n";
        assert_error(&verify(pin, b"abc"), malformed);
    }
}

#[cfg(unix)]
#[test]
fn directory_input_fails_before_output() {
    let directory = tempfile::tempdir().unwrap();
    let stdin = std::fs::File::open(directory.path()).unwrap();
    let unreadable = wsr(&["verify-provider", "--sha256", ABC], stdin.into());
    let output = unreadable.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(
        output
            .stderr
            .starts_with(b"error: wsr verify-provider: read: ")
    );
}

#[test]
fn help_states_scope_and_missing_pin_is_a_usage_error() {
    let help = wsr(&["verify-provider", "--help"], Stdio::null());
    let help = help.wait_with_output().unwrap();
    assert_eq!(help.status.code(), Some(0));
    let text = String::from_utf8(help.stdout).unwrap();
    for needle in [
        "--sha256",
        "stdin",
        "digest only",
        "never loaded or executed",
    ] {
        assert!(text.contains(needle), "missing {needle}: {text}");
    }
    let missing = wsr(&["verify-provider"], Stdio::null()).wait_with_output();
    let missing = missing.unwrap();
    assert_eq!(missing.status.code(), Some(2), "{missing:?}");
    assert!(missing.stdout.is_empty());
}

fn bounded(limit: &str, input: &[u8]) -> Output {
    let mut child = wsr(
        &["verify-provider", "--sha256", ABC, "--max-bytes", limit],
        Stdio::piped(),
    );
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

#[test]
fn byte_limit_accepts_exact_and_larger_bounds_without_changing_digest_checks() {
    let expected = verify(ABC, b"abc");
    for limit in ["3", "4", "18446744073709551615"] {
        let output = bounded(limit, b"abc");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, expected.stdout);
        assert!(output.stderr.is_empty());
    }
    assert_error(&bounded("3", b"abd"), "sha256 does not match the pin\n");
    assert_error(
        &bounded("3", b""),
        "input is empty; pipe the provider artifact\n",
    );
}

#[test]
fn byte_limit_rejects_a_matching_prefix_and_invalid_limits() {
    for input in [b"abcPrivate".as_slice(), b"abcd", b"abcdifferent"] {
        assert_error(&bounded("3", input), "input exceeds --max-bytes\n");
    }
    for limit in ["0", "-1", "18446744073709551616", "many"] {
        let output = bounded(limit, b"abc");
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
    }
}

// Computed independently with `shasum -a 256`.
const EMPTY_COMPONENT: &[u8] = b"\0asm\x0d\0\x01\0";
const EMPTY_COMPONENT_SHA: &str =
    "24eaf3439a60c96764c4f2c92a0a81b52bd4fe5d5b91f090184a0f6486b1bf29";
const TRUNCATED_COMPONENT: &[u8] = b"\0asm\x0d\0\x01\0\0\x05";
const TRUNCATED_COMPONENT_SHA: &str =
    "d580a1e9c513d3fde7c5f6726006759cf199d8edeedc32c5970ca496ffc19abf";

fn component(pin: &str, limit: &str, input: &[u8]) -> Output {
    let args = [
        "verify-provider",
        "--component",
        "--sha256",
        pin,
        "--max-bytes",
        limit,
    ];
    let mut child = wsr(&args, Stdio::piped());
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

#[test]
fn component_mode_accepts_an_empty_component_after_the_digest_matches() {
    for limit in ["8", "1024"] {
        let output = component(EMPTY_COMPONENT_SHA, limit, EMPTY_COMPONENT);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            "sha256: matches pin\ncomponent: binary validates as a WebAssembly Component\n\
             scope: the artifact was not loaded or executed, and its authenticity, identity, \
             protocol and WIT interfaces are not checked\n"
        );
    }
}

#[test]
fn component_mode_rejects_core_modules_and_malformed_bodies_without_detail() {
    let core = component(WASM_HEADER, "8", b"\0asm\x01\0\0\0");
    assert_error(&core, "input is not a WebAssembly Component\n");
    let malformed = component(TRUNCATED_COMPONENT_SHA, "64", TRUNCATED_COMPONENT);
    assert_error(&malformed, "WebAssembly Component validation failed\n");
}

#[test]
fn component_mode_checks_digest_and_bounds_before_validation() {
    let mismatch = component(EMPTY_COMPONENT_SHA, "64", b"\0asm\x01\0\0\0");
    assert_error(&mismatch, "sha256 does not match the pin\n");
    let oversized = component(EMPTY_COMPONENT_SHA, "7", EMPTY_COMPONENT);
    assert_error(&oversized, "input exceeds --max-bytes\n");
    let empty = component(EMPTY_COMPONENT_SHA, "8", b"");
    assert_error(&empty, "input is empty; pipe the provider artifact\n");
    let args = [
        "verify-provider",
        "--component",
        "--sha256",
        EMPTY_COMPONENT_SHA,
    ];
    let unbounded = wsr(&args, Stdio::null()).wait_with_output().unwrap();
    assert_eq!(unbounded.status.code(), Some(2), "{unbounded:?}");
    assert!(unbounded.stdout.is_empty());
}

// One imported `func()` named `secret-name`; digest computed independently with `shasum -a 256`.
const IMPORTING_COMPONENT: &[u8] =
    b"\0asm\x0d\0\x01\0\x07\x05\x01\x40\x00\x01\x00\x0a\x10\x01\x00\x0bsecret-name\x01\x00";
const IMPORTING_COMPONENT_SHA: &str =
    "3ac83f35e8e91b8447a17672d5cef83b6129fe92212094fdb80f5225d85bbc54";

fn no_imports(pin: &str, input: &[u8]) -> Output {
    let args = ["verify-provider", "--component", "--no-imports"];
    let mut child = wsr(
        &[&args[..], &["--sha256", pin, "--max-bytes", "64"]].concat(),
        Stdio::piped(),
    );
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

#[test]
fn no_imports_rejects_an_imported_function_only_when_requested() {
    let allowed = component(IMPORTING_COMPONENT_SHA, "64", IMPORTING_COMPONENT);
    assert_eq!(allowed.status.code(), Some(0), "{allowed:?}");
    let rejected = no_imports(IMPORTING_COMPONENT_SHA, IMPORTING_COMPONENT);
    assert_error(&rejected, "Component has top-level imports\n");
    assert!(!String::from_utf8_lossy(&rejected.stderr).contains("secret"));
}

#[test]
fn no_imports_accepts_an_import_free_component_with_precise_scope() {
    let output = no_imports(EMPTY_COMPONENT_SHA, EMPTY_COMPONENT);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "sha256: matches pin\ncomponent: binary validates as a WebAssembly Component\n\
         imports: none declared at the Component's top level\n\
         scope: the artifact was not loaded or executed, and its authenticity, identity, \
         protocol and WIT interfaces are not checked\n"
    );
}

#[test]
fn no_imports_keeps_digest_and_validation_precedence() {
    let mismatch = no_imports(EMPTY_COMPONENT_SHA, IMPORTING_COMPONENT);
    assert_error(&mismatch, "sha256 does not match the pin\n");
    let malformed = no_imports(TRUNCATED_COMPONENT_SHA, TRUNCATED_COMPONENT);
    assert_error(&malformed, "WebAssembly Component validation failed\n");
    let core = no_imports(WASM_HEADER, b"\0asm\x01\0\0\0");
    assert_error(&core, "input is not a WebAssembly Component\n");
}

#[test]
fn no_imports_requires_component_mode() {
    let args = ["verify-provider", "--no-imports", "--sha256", ABC];
    for extra in [&[][..], &["--max-bytes", "3"]] {
        let usage = wsr(&[&args[..], extra].concat(), Stdio::null());
        let usage = usage.wait_with_output().unwrap();
        assert_eq!(usage.status.code(), Some(2), "{usage:?}");
        assert!(usage.stdout.is_empty());
    }
}

// An empty instance (section 5, from no exports) exported as `wsr:test/provider@0.1.0`, and a
// `func()` type exported as `provider`; digests computed independently with `shasum -a 256`.
const INSTANCE_COMPONENT: &[u8] = b"\0asm\x0d\0\x01\0\x05\x03\x01\x01\x00\x0b\x1d\x01\x00\x17\
    wsr:test/provider@0.1.0\x05\x00\x00";
const INSTANCE_COMPONENT_SHA: &str =
    "55249f9bb1b63d840277a08ab6de49f906684c26d10b824a6a155bbe0b19b94c";
const TYPE_EXPORT_COMPONENT: &[u8] =
    b"\0asm\x0d\0\x01\0\x07\x05\x01\x40\x00\x01\x00\x0b\x0e\x01\x00\x08provider\x03\x00\x00";
const TYPE_EXPORT_COMPONENT_SHA: &str =
    "a2b9f2df04aa8cc6a7b4b3a1d35682004b3ac52d99862edb8a431522d0cd74d1";
const INTERFACE_LINE: &str =
    "interface: the required name is a top-level Component instance export\n";

fn require(name: &str, extra: &[&str], pin: &str, input: &[u8]) -> Output {
    let args = [
        "verify-provider",
        "--component",
        "--require-interface",
        name,
    ];
    let tail = ["--sha256", pin, "--max-bytes", "256"];
    let mut child = wsr(&[&args[..], extra, &tail].concat(), Stdio::piped());
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

#[test]
fn require_interface_accepts_an_exact_instance_export_name() {
    let name = "wsr:test/provider@0.1.0";
    let output = require(name, &[], INSTANCE_COMPONENT_SHA, INSTANCE_COMPONENT);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "sha256: matches pin\ncomponent: binary validates as a WebAssembly Component\n\
             {INTERFACE_LINE}scope: the artifact was not loaded or executed, and its \
             authenticity, identity, protocol and WIT interfaces are not checked\n"
        )
    );
}

#[test]
fn require_interface_rejects_missing_mismatched_and_wrong_kind_exports_without_echo() {
    let missing = "Component does not export the required interface instance\n";
    for name in [
        "wsr:test/provider",
        "wsr:test/provider@0.1.1",
        "wsr:test/Provider@0.1.0",
        "wsr:test/other@0.1.0",
    ] {
        let output = require(name, &[], INSTANCE_COMPONENT_SHA, INSTANCE_COMPONENT);
        assert_error(&output, missing);
        assert!(!String::from_utf8_lossy(&output.stderr).contains("wsr:test"));
    }
    assert_error(
        &require("provider", &[], EMPTY_COMPONENT_SHA, EMPTY_COMPONENT),
        missing,
    );
    let wrong_kind = require(
        "provider",
        &[],
        TYPE_EXPORT_COMPONENT_SHA,
        TYPE_EXPORT_COMPONENT,
    );
    assert_error(&wrong_kind, missing);
}

#[test]
fn require_interface_combines_with_no_imports_after_earlier_checks() {
    let name = "wsr:test/provider@0.1.0";
    let both = require(
        name,
        &["--no-imports"],
        INSTANCE_COMPONENT_SHA,
        INSTANCE_COMPONENT,
    );
    assert_eq!(both.status.code(), Some(0), "{both:?}");
    let stdout = String::from_utf8(both.stdout).unwrap();
    assert!(
        stdout.contains(&format!("top level\n{INTERFACE_LINE}scope: ")),
        "{stdout}"
    );
    let imports = require(
        name,
        &["--no-imports"],
        IMPORTING_COMPONENT_SHA,
        IMPORTING_COMPONENT,
    );
    assert_error(&imports, "Component has top-level imports\n");
    let mismatch = require(name, &[], EMPTY_COMPONENT_SHA, INSTANCE_COMPONENT);
    assert_error(&mismatch, "sha256 does not match the pin\n");
    let malformed = require(name, &[], TRUNCATED_COMPONENT_SHA, TRUNCATED_COMPONENT);
    assert_error(&malformed, "WebAssembly Component validation failed\n");
}

#[test]
fn require_interface_requires_component_mode_and_a_name() {
    let base = ["verify-provider", "--sha256", ABC, "--max-bytes", "3"];
    for extra in [
        &["--require-interface", "x:y/z"][..],
        &["--component", "--require-interface"],
    ] {
        let usage = wsr(&[&base[..], extra].concat(), Stdio::null());
        let usage = usage.wait_with_output().unwrap();
        assert_eq!(usage.status.code(), Some(2), "{usage:?}");
        assert!(usage.stdout.is_empty());
    }
}

// Imports `secret-name: func()`, then builds two instances from exports: `provider` exports that
// function as `run` and its type as `kind`; `other` only nests the first instance as `nested`.
// Digest computed independently with `shasum -a 256`.
const FUNCTION_COMPONENT: &[u8] = b"\0asm\x0d\0\x01\0\x07\x05\x01\x40\x00\x01\x00\
    \x0a\x10\x01\x00\x0bsecret-name\x01\x00\
    \x05\x1e\x02\x01\x02\x00\x03run\x01\x00\x00\x04kind\x03\x00\x01\x01\x00\x06nested\x05\x00\
    \x0b\x18\x02\x00\x08provider\x05\x00\x00\x00\x05other\x05\x01\x00";
const FUNCTION_COMPONENT_SHA: &str =
    "d19d89f1757a6bc558756921eae8d4f538c58784ca9f5af338dff60e9ac9becf";
const MISSING_FUNCTION: &str =
    "required interface instance does not export the required function\n";

fn require_function(interface: &str, function: &str, pin: &str, input: &[u8]) -> Output {
    require(interface, &["--require-function", function], pin, input)
}

#[test]
fn require_function_accepts_an_exact_direct_function_export() {
    let (pin, input) = (FUNCTION_COMPONENT_SHA, FUNCTION_COMPONENT);
    let output = require_function("provider", "run", pin, input);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "sha256: matches pin\ncomponent: binary validates as a WebAssembly Component\n\
             {INTERFACE_LINE}function: the required name is a direct function export of that \
             instance; its signature is not checked\n\
             scope: the artifact was not loaded or executed, and its \
             authenticity, identity, protocol and WIT interfaces are not checked\n"
        )
    );
    let without = require("provider", &[], pin, input);
    assert_eq!(without.status.code(), Some(0), "{without:?}");
    assert!(!String::from_utf8_lossy(&without.stdout).contains("function:"));
}

#[test]
fn require_function_rejects_missing_wrong_kind_and_indirect_exports_without_echo() {
    for (interface, function) in [
        ("provider", "absent"),
        ("provider", "Run"),
        ("provider", "ru"),
        ("provider", ""),
        ("provider", "secret-name"),
        ("provider", "kind"),
        ("other", "run"),
        ("other", "nested"),
    ] {
        let (pin, input) = (FUNCTION_COMPONENT_SHA, FUNCTION_COMPONENT);
        // `assert_error` compares all of stderr, so no requested or artifact name can be echoed.
        assert_error(
            &require_function(interface, function, pin, input),
            MISSING_FUNCTION,
        );
    }
    let name = "wsr:test/provider@0.1.0";
    let empty = require_function(name, "run", INSTANCE_COMPONENT_SHA, INSTANCE_COMPONENT);
    assert_error(&empty, MISSING_FUNCTION);
}

#[test]
fn require_function_keeps_earlier_check_precedence() {
    let (pin, input) = (FUNCTION_COMPONENT_SHA, FUNCTION_COMPONENT);
    let interface = require_function("absent", "absent", pin, input);
    let missing_interface = "Component does not export the required interface instance\n";
    assert_error(&interface, missing_interface);
    let extra = ["--no-imports", "--require-function", "absent"];
    let imports = require("absent", &extra, pin, input);
    assert_error(&imports, "Component has top-level imports\n");
    let mismatch = require_function("provider", "absent", EMPTY_COMPONENT_SHA, input);
    assert_error(&mismatch, "sha256 does not match the pin\n");
    let (pin, input) = (TRUNCATED_COMPONENT_SHA, TRUNCATED_COMPONENT);
    let malformed = require_function("provider", "run", pin, input);
    assert_error(&malformed, "WebAssembly Component validation failed\n");
}

#[test]
fn require_function_requires_an_interface_and_a_name() {
    let base = ["verify-provider", "--sha256", ABC, "--max-bytes", "3"];
    for (extra, needle) in [
        (
            &["--component", "--require-function", "run"][..],
            "--require-interface <NAME>",
        ),
        (
            &[
                "--component",
                "--require-interface",
                "x",
                "--require-function",
            ],
            "a value is required for '--require-function <NAME>'",
        ),
    ] {
        let usage = wsr(&[&base[..], extra].concat(), Stdio::null());
        let usage = usage.wait_with_output().unwrap();
        assert_eq!(usage.status.code(), Some(2), "{usage:?}");
        assert!(usage.stdout.is_empty());
        let stderr = String::from_utf8(usage.stderr).unwrap();
        assert!(stderr.contains(needle), "{stderr}");
    }
}

// Imports nine functions and re-exports them from one `provider` instance. `run` is
// `func(in: list<u8>) -> list<u8>`; `alias` is the same with label `x` and `u8` behind a type
// index. The others differ: `arg` takes and `ret` returns `list<s8>`, `text` takes `string`,
// `none` and `two` change the arity, `unit` has no result, and `async` is an async function.
// Digest computed independently with `shasum -a 256`.
const SIGNATURE_COMPONENT: &[u8] = b"\0asm\x0d\0\x01\0\
    \x07\x4d\x0dp\x7dp\x7e\x7dp\x02\x40\x01\x02in\x00\x00\x00\x40\x01\x01x\x03\x00\x03\x40\x01\
    \x02in\x01\x00\x00\x40\x01\x02ins\x00\x00\x40\x01\x02in\x00\x00\x01\x40\x00\x00\x00\x40\
    \x02\x01a\x00\x01b\x00\x00\x00\x40\x01\x02in\x00\x01\x00\x43\x01\x02in\x00\x00\x00\
    \x0a\x47\x09\x00\x03run\x01\x04\x00\x05alias\x01\x05\x00\x03arg\x01\x06\x00\x04text\x01\
    \x07\x00\x03ret\x01\x08\x00\x04none\x01\x09\x00\x03two\x01\x0a\x00\x04unit\x01\x0b\x00\x05\
    async\x01\x0c\
    \x05\x49\x01\x01\x09\x00\x03run\x01\x00\x00\x05alias\x01\x01\x00\x03arg\x01\x02\x00\x04tex\
    t\x01\x03\x00\x03ret\x01\x04\x00\x04none\x01\x05\x00\x03two\x01\x06\x00\x04unit\x01\x07\
    \x00\x05async\x01\x08\
    \x0b\x0e\x01\x00\x08provider\x05\x00\x00";
const SIGNATURE_COMPONENT_SHA: &str =
    "aefc7464fa360528b050a4b3d88d7669e2c5c1619662bde35be87e540701ed13";
const WRONG_SIGNATURE: &str =
    "required function is not a synchronous function from one list<u8> to list<u8>\n";

fn byte_signature(interface: &str, function: &str, pin: &str, input: &[u8]) -> Output {
    let extra = ["--require-function", function, "--byte-signature"];
    require(interface, &extra, pin, input)
}

#[test]
fn byte_signature_accepts_one_byte_list_to_byte_list_with_any_label() {
    let (pin, input) = (SIGNATURE_COMPONENT_SHA, SIGNATURE_COMPONENT);
    for function in ["run", "alias"] {
        let output = byte_signature("provider", function, pin, input);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!(
                "sha256: matches pin\ncomponent: binary validates as a WebAssembly Component\n\
                 {INTERFACE_LINE}function: the required name is a direct function export of that \
                 instance\n\
                 signature: synchronous, exactly one list<u8> parameter (any label), list<u8> \
                 result\n\
                 scope: the artifact was not loaded or executed, and its authenticity, identity, \
                 trust, protocol, byte payload schema and other WIT types are not checked\n"
            )
        );
    }
}

#[test]
fn byte_signature_rejects_other_signatures_only_when_requested() {
    let (pin, input) = (SIGNATURE_COMPONENT_SHA, SIGNATURE_COMPONENT);
    for function in ["arg", "text", "ret", "none", "two", "unit", "async"] {
        let allowed = require_function("provider", function, pin, input);
        assert_eq!(allowed.status.code(), Some(0), "{function}: {allowed:?}");
        let stdout = String::from_utf8(allowed.stdout).unwrap();
        assert!(stdout.contains("its signature is not checked\n"));
        // `assert_error` compares all of stderr, so no name or type from the artifact is echoed.
        let rejected = byte_signature("provider", function, pin, input);
        assert_error(&rejected, WRONG_SIGNATURE);
    }
}

#[test]
fn byte_signature_keeps_earlier_check_precedence() {
    let (pin, input) = (SIGNATURE_COMPONENT_SHA, SIGNATURE_COMPONENT);
    let missing = byte_signature("provider", "absent", pin, input);
    assert_error(&missing, MISSING_FUNCTION);
    let mismatch = byte_signature("provider", "arg", EMPTY_COMPONENT_SHA, input);
    assert_error(&mismatch, "sha256 does not match the pin\n");
}

#[test]
fn byte_signature_requires_a_function_name() {
    let args = ["--byte-signature"];
    let usage = require("provider", &args, EMPTY_COMPONENT_SHA, EMPTY_COMPONENT);
    assert_eq!(usage.status.code(), Some(2), "{usage:?}");
    assert!(usage.stdout.is_empty());
    let stderr = String::from_utf8(usage.stderr).unwrap();
    assert!(stderr.contains("--require-function <NAME>"), "{stderr}");
}

// An import-free Component exporting the instance `wsr:provider/compiler@0.1.0`, whose `compile`
// is `func(in: list<u8>) -> list<u8>`. It is lifted from a nested core module that exports memory
// `m`, core function `c` and realloc `r`; both bodies are `unreachable` and are never run.
// Digests here and below computed independently with `shasum -a 256`.
const COMPILER_COMPONENT: &[u8] = b"\0asm\x0d\0\x01\0\
    \x01\x3d\0asm\x01\0\0\0\
    \x01\x0f\x02\x60\x02\x7f\x7f\x01\x7f\x60\x04\x7f\x7f\x7f\x7f\x01\x7f\
    \x03\x03\x02\x00\x01\x05\x03\x01\x00\x01\
    \x07\x0d\x03\x01m\x02\x00\x01c\x00\x00\x01r\x00\x01\
    \x0a\x09\x02\x03\x00\x00\x0b\x03\x00\x00\x0b\
    \x02\x04\x01\x00\x00\x00\
    \x06\x13\x03\x00\x02\x01\x00\x01m\x00\x00\x01\x00\x01c\x00\x00\x01\x00\x01r\
    \x07\x0b\x02\x70\x7d\x40\x01\x02in\x00\x00\x00\
    \x08\x0a\x01\x00\x00\x00\x02\x03\x00\x04\x01\x01\
    \x05\x0e\x01\x01\x01\x00\x07compile\x01\x00\
    \x0b\x21\x01\x00\x1bwsr:provider/compiler@0.1.0\x05\x00\x00";
const COMPILER_COMPONENT_SHA: &str =
    "ef0da8303d5199c944819ce10c11a8955dc723d279db2d1bca69ed0fd44604ab";

fn compiler_abi(pin: &str, limit: &str, input: &[u8]) -> Output {
    let args = ["verify-provider", "--compiler-abi", "--sha256", pin];
    let mut child = wsr(
        &[&args[..], &["--max-bytes", limit]].concat(),
        Stdio::piped(),
    );
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

/// Replaces the only occurrence of `from` in the compiler fixture with equally long bytes.
fn compiler_variant(from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut bytes = COMPILER_COMPONENT.to_vec();
    let mut matches = (0..bytes.len()).filter(|&at| bytes[at..].starts_with(from));
    let at = matches.next().unwrap();
    assert!(matches.next().is_none() && from.len() == to.len());
    bytes[at..at + to.len()].copy_from_slice(to);
    bytes
}

#[test]
fn compiler_abi_accepts_the_experimental_shape_like_the_manual_flags() {
    let (pin, input) = (COMPILER_COMPONENT_SHA, COMPILER_COMPONENT);
    let output = compiler_abi(pin, "256", input);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let extra = [
        "--no-imports",
        "--require-function",
        "compile",
        "--byte-signature",
    ];
    let manual = require("wsr:provider/compiler@0.1.0", &extra, pin, input);
    assert_eq!(manual.status.code(), Some(0), "{manual:?}");
    assert_eq!(output.stdout, manual.stdout);
    let stdout = String::from_utf8(output.stdout).unwrap();
    for line in ["component: ", "imports: none", "interface: ", "signature: "] {
        assert!(stdout.contains(line), "missing {line}: {stdout}");
    }
    assert!(stdout.contains("trust, protocol, byte payload schema"));
}

#[test]
fn compiler_abi_rejects_each_deviation_without_echo() {
    let mut importing = COMPILER_COMPONENT.to_vec();
    importing.extend_from_slice(b"\x0a\x0b\x01\x00\x06secret\x01\x01");
    for (pin, input, message) in [
        (
            "e4b2fc072f6aa876f82c2dcf9268cf55bf08bf9e81b652b26adec7de050bf1d3",
            compiler_variant(b"@0.1.0", b"@0.1.1"),
            "Component does not export the required interface instance\n",
        ),
        (
            "75c73ff37074fe29f48be23e9503bbfa3ff498e5a267d6f824d27a86eb778d6d",
            compiler_variant(b"compile\x01", b"compose\x01"),
            MISSING_FUNCTION,
        ),
        (
            "adc025d559fe5c3bd5a85ad01b986a6028a3b38c1d569182e94c7dbc983e22ef",
            compiler_variant(b"\x70\x7d", b"\x70\x7e"),
            WRONG_SIGNATURE,
        ),
        (
            "37ca47e95d4db76c95bb59051e98fe90fbbdc80df7c501a59a532734461cfeda",
            importing,
            "Component has top-level imports\n",
        ),
    ] {
        let valid = component(pin, "256", &input);
        assert_eq!(valid.status.code(), Some(0), "{valid:?}");
        assert_error(&compiler_abi(pin, "256", &input), message);
    }
}

#[test]
fn compiler_abi_keeps_digest_bound_and_component_checks() {
    let input = COMPILER_COMPONENT;
    let mismatch = compiler_abi(EMPTY_COMPONENT_SHA, "256", input);
    assert_error(&mismatch, "sha256 does not match the pin\n");
    let oversized = compiler_abi(COMPILER_COMPONENT_SHA, "64", input);
    assert_error(&oversized, "input exceeds --max-bytes\n");
    let core = compiler_abi(WASM_HEADER, "8", b"\0asm\x01\0\0\0");
    assert_error(&core, "input is not a WebAssembly Component\n");
}

#[test]
fn compiler_abi_requires_pin_and_bound_and_conflicts_with_manual_flags() {
    let (pin, bound) = (["--sha256", ABC], ["--max-bytes", "3"]);
    let both = [pin, bound].concat();
    let conflict = "cannot be used with";
    for (args, extra, needle) in [
        (&pin[..], &[][..], "--max-bytes <N>"),
        (&bound, &[], "--sha256 <HEX>"),
        (&both, &["--component"], conflict),
        (&both, &["--no-imports"], conflict),
        (&both, &["--require-interface", "x"], conflict),
        (&both, &["--require-function", "x"], conflict),
        (&both, &["--byte-signature"], conflict),
    ] {
        let base = ["verify-provider", "--compiler-abi"];
        let usage = wsr(&[&base[..], args, extra].concat(), Stdio::null());
        let usage = usage.wait_with_output().unwrap();
        assert_eq!(usage.status.code(), Some(2), "{usage:?}");
        assert!(usage.stdout.is_empty());
        let stderr = String::from_utf8(usage.stderr).unwrap();
        assert!(stderr.contains(needle), "{extra:?}: {stderr}");
    }
}

fn pin_json(version: &str, sha256: &str) -> String {
    format!(
        r#"{{"provider":"wsr-gha","version":"{version}","protocol":"wsr:provider/compiler@0.1.0","sha256":"{sha256}"}}"#
    )
}

fn compiler_pin(file: &std::path::Path, input: &[u8]) -> Output {
    let args = ["verify-provider", "--compiler-abi", "--max-bytes", "256"];
    let pin = ["--compiler-pin", file.to_str().unwrap()];
    let mut child = wsr(&[&args[..], &pin].concat(), Stdio::piped());
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

#[test]
fn compiler_pin_verifies_the_exact_artifact_and_states_declarations() {
    let directory = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let file = directory.path().join("pin.json");
    let (sha, input) = (COMPILER_COMPONENT_SHA, COMPILER_COMPONENT);
    for version in ["0.0.3", "4294967295.0.10"] {
        // Exactly 4096 bytes is still accepted.
        std::fs::write(&file, format!("{:<4096}", pin_json(version, sha))).unwrap();
        let output = compiler_pin(&file, input);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        let (pin, rest) = stdout.split_once('\n').unwrap();
        assert!(pin.starts_with("pin: ") && pin.contains("declarations only"));
        assert_eq!(rest.as_bytes(), compiler_abi(sha, "256", input).stdout);
    }
    let mismatch = compiler_pin(&file, &compiler_variant(b"@0.1.0", b"@0.1.1"));
    assert_error(&mismatch, "sha256 does not match the pin\n");
    std::fs::write(&file, pin_json("0.0.3", EMPTY_COMPONENT_SHA)).unwrap();
    let shape = "Component does not export the required interface instance\n";
    assert_error(&compiler_pin(&file, EMPTY_COMPONENT), shape);
}

#[test]
fn compiler_pin_rejects_invalid_declarations_without_echo() {
    let directory = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let file = directory.path().join("pin.json");
    let sha = COMPILER_COMPONENT_SHA;
    let valid = pin_json("0.0.3", sha);
    let mut cases = vec![
        String::new(),
        format!("{valid} {{}}"),
        format!(r#"["wsr-gha","0.0.3","wsr:provider/compiler@0.1.0","{sha}"]"#),
        valid.replacen('{', r#"{"secret":1,"#, 1),
        valid.replacen('{', r#"{"version":"0.0.3","#, 1),
        valid.replace(r#""version":"0.0.3","#, ""),
        valid.replace("wsr-gha", "WSR-GHA"),
        valid.replace("@0.1.0", "@0.1.1"),
        pin_json("0.0.3", &sha.to_uppercase()),
        pin_json("0.0.3", &sha[1..]),
    ];
    let versions = "1.2 1.2.3.4 01.2.3 1.2.+3 1.2.3-rc 1..3 4294967296.0.0";
    cases.extend(versions.split(' ').map(|version| pin_json(version, sha)));
    for json in cases {
        std::fs::write(&file, &json).unwrap();
        let output = compiler_pin(&file, COMPILER_COMPONENT);
        assert_error(&output, "--compiler-pin is not a valid compiler pin\n");
    }
}

#[test]
fn compiler_pin_rejects_missing_oversized_and_nonregular_files() {
    let directory = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let path = |name: &str| directory.path().join(name);
    let json = pin_json("0.0.3", COMPILER_COMPONENT_SHA);
    std::fs::write(path("valid"), &json).unwrap();
    std::fs::write(path("oversized"), format!("{json:<4097}")).unwrap();
    let mut files = vec![path("missing"), path("oversized"), path("")];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(path("valid"), path("link")).unwrap();
        let fifo = Command::new("mkfifo").arg(path("fifo")).status().unwrap();
        assert!(fifo.success());
        files.extend([path("link"), path("fifo")]);
    }
    let message = "--compiler-pin must be a readable regular file of at most 4096 bytes\n";
    for file in files {
        assert_error(&compiler_pin(&file, COMPILER_COMPONENT), message);
    }
}

#[test]
fn compiler_pin_requires_the_preset_and_excludes_other_pins_and_manual_flags() {
    let conflict = "cannot be used with";
    for (args, needle) in [
        ("--max-bytes 3", "--compiler-abi"),
        ("--compiler-abi", "--max-bytes <N>"),
        ("--compiler-abi --max-bytes 3 --sha256 x", conflict),
        // Without --compiler-abi, a manual flag must not excuse the missing preset.
        ("--max-bytes 3 --component", conflict),
        ("--no-imports", conflict),
        ("--require-interface x", conflict),
        ("--require-function x", conflict),
        ("--byte-signature", conflict),
    ] {
        let mut all = vec!["verify-provider", "--compiler-pin", "missing"];
        all.extend(args.split(' '));
        let usage = wsr(&all, Stdio::null()).wait_with_output().unwrap();
        assert_eq!(usage.status.code(), Some(2), "{usage:?}");
        let stderr = String::from_utf8(usage.stderr).unwrap();
        assert!(stderr.contains(needle), "{args}: {stderr}");
    }
}
