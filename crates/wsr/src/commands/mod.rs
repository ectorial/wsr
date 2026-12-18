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
