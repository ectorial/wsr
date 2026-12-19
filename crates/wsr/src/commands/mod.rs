use wsr_cli::{Cli, Cmd};

pub mod cache;
pub mod daemon;
pub mod hook;
pub mod init;
pub mod inspect;
pub mod list;
pub mod run;
pub mod status;
mod verify_guest_result;
mod verify_plan;
mod verify_provider;

/// Lowercase two-digit hex of digest bytes; digest outputs no longer implement `LowerHex`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

fn not_implemented(command: &str) -> anyhow::Result<()> {
    anyhow::bail!("wsr {command}: not implemented yet")
}

pub fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Cmd::Init => init::run(),
        Cmd::Run(args) => run::run(args),
        Cmd::Daemon(args) => daemon::run(args),
        Cmd::List => list::run(),
        Cmd::Inspect { file } => inspect::run(&file),
        Cmd::Cache { action } => cache::run(action),
        Cmd::Hook { action } => hook::run(action),
        Cmd::Status => status::run(),
        Cmd::VerifyGuestResult { expect_exit } => verify_guest_result::run(expect_exit),
        Cmd::VerifyPlan {
            max_job_minutes,
            layers,
        } => verify_plan::run(max_job_minutes, layers),
        Cmd::VerifyProvider {
            sha256,
            max_bytes,
            component,
            no_imports,
            require_interface,
            require_function,
            byte_signature,
            compiler_abi,
            compiler_pin,
        } => verify_provider::run(
            // Clap requires exactly one of the two.
            match &compiler_pin {
                Some(file) => verify_provider::Pin::CompilerFile(file),
                None => verify_provider::Pin::Digest(sha256.as_deref().unwrap_or_default()),
            },
            max_bytes,
            component || compiler_abi,
            no_imports || compiler_abi,
            // Experimental shape, not a stable contract. Clap rejects mixing it with manual flags.
            if compiler_abi {
                Some("wsr:provider/compiler@0.1.0")
            } else {
                require_interface.as_deref()
            },
            if compiler_abi {
                Some("compile")
            } else {
                require_function.as_deref()
            },
            byte_signature || compiler_abi,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::hex;

    #[test]
    fn hex_is_lowercase_two_digit_without_separators() {
        assert_eq!(hex(&[]), "");
        assert_eq!(hex(&[0x00, 0x01, 0x0a, 0x10, 0xab, 0xff]), "00010a10abff");
    }

    #[test]
    fn hex_matches_the_known_sha256_of_abc() {
        use sha2::{Digest as _, Sha256};
        assert_eq!(
            hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
