//! Command-line interface definitions for wsr.
//!
//! Typed arguments, help, and version reporting are implemented. Inspection supports a static subset;
//! `init`, `daemon`, `cache` and `hook` are stubs.
//!
//! This crate owns the clap schema: the top-level [`Cli`] struct, every
//! subcommand enum, and all argument types. It is a library — it contains no
//! `main` function and no side effects.
//!
//! The application entrypoint in `wsr` parses OS-string arguments using this schema,
//! then hands the structured result to its command dispatch.
//!
//! # Why separate from the binary?
//!
//! Keeping clap definitions in a standalone library lets other tools (shell
//! completion generators, man-page renderers, test harnesses) import the CLI
//! schema without pulling in the full binary dependency graph.

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueHint};

mod cache;
mod daemon;
mod hook;
mod run;

pub use cache::CacheCmd;
pub use daemon::DaemonArgs;
pub use hook::HookCmd;
pub use run::{LinuxArch, OutputFormat, RunArgs};

/// Top-level CLI entry point.
#[derive(Parser, Debug)]
#[command(
    name = "wsr",
    about = "A pre-alpha local CI CLI scaffold",
    after_help = "Inspect summarizes workflows. Run --dry-run previews static dependencies. Run FILE --job ID prepares the guest and runs the job in a VM on Apple silicon (experimental). Other operational commands are not implemented yet.",
    version,
    arg_required_else_help = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Cmd,
}

/// All wsr subcommands.
#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// Set up a repository (not implemented yet)
    Init,

    /// Preview dependencies with --dry-run or run one selected ARM64 job of literal `sh` or Bash scripts in a VM on Apple silicon (experimental)
    Run(RunArgs),

    /// Manage workflow watching (not implemented yet)
    Daemon(DaemonArgs),

    /// List workflow files directly in .github/workflows without reading them
    List,

    /// Inspect a static workflow file without executing it
    Inspect {
        /// Path to the workflow file
        #[arg(value_hint = ValueHint::FilePath)]
        file: PathBuf,
    },

    /// Manage the cache (not implemented yet)
    #[command(arg_required_else_help = true)]
    Cache {
        #[command(subcommand)]
        action: CacheCmd,
    },

    /// Manage git hooks (not implemented yet)
    #[command(arg_required_else_help = true)]
    Hook {
        #[command(subcommand)]
        action: HookCmd,
    },

    /// Count .github/workflows candidates and check wsr.toml presence without reading them
    Status,

    /// Decode one captured guest step result on stdin and report its exit code and log sizes
    #[command(
        after_help = "Reads one experimental binary guest step result frame from stdin: WSR, version 1, the exit code, big-endian u32 stdout and stderr lengths, the raw logs, then end of stream. Stdin is read until end of stream with no deadline, so pass a finite file or pipe. Combined logs over 1 MiB, unknown formats, truncated frames and trailing bytes fail with a fixed message that never echoes input. A valid frame exits 0 whatever exit code it declares unless --expect-exit CODE is given; then a valid frame declaring a different code exits 1 with a fixed message and no report, after the whole frame is validated. --expect-exit checks the declaration only; it does not run or authenticate anything. Only the exit code and the stdout and stderr byte counts are printed; logs are never shown. The frame is untrusted and unauthenticated: nothing is executed, no guest is launched and the sender is not checked. The format is experimental and may change."
    )]
    VerifyGuestResult {
        /// Fail unless the valid frame declares exactly this exit code (0 to 255); nothing is executed
        #[arg(long, value_name = "CODE")]
        expect_exit: Option<u8>,
    },

    /// Check the structure of an experimental compiler plan on stdin without executing it
    #[command(
        after_help = "Accepts up to 1 MiB of JSON such as [\"wsr:plan/sh@0.1.0\", [[\"build\", [], [\"echo ok\"]]]], where each job is its ID, its prerequisites and its ordered sh scripts. In wsr:plan/sh@0.2.0 each job also needs a fourth value: null or its timeout in whole minutes from 1 to 4294967295, which is never enforced. Reports job and step counts and validation limits. With --max-job-minutes N, a valid plan is rejected unless every job declares a timeout of at most N minutes, so null and every wsr:plan/sh@0.1.0 plan are rejected; this checks the declarations and does not enforce any timeout. With --layers, a valid plan also reports how many jobs are in each numbered dependency layer, without job IDs; layers do not describe runtime concurrency. Scripts are never executed, no permission is granted and no provider is loaded. The plan's origin, script syntax and safety are not checked. The format is experimental and may change."
    )]
    VerifyPlan {
        /// Require every job to declare a timeout of at most N minutes (positive 32-bit integer); nothing enforces it
        #[arg(long, value_name = "N")]
        max_job_minutes: Option<std::num::NonZeroU32>,
        /// Also count jobs per dependency layer: layer 1 has no prerequisites, others follow their deepest one
        #[arg(long)]
        layers: bool,
    },

    /// Check a provider artifact on stdin against a SHA-256 pin and optionally validate its Component binary
    #[command(
        after_help = "Streams stdin and compares its SHA-256 digest with the pin. The artifact is never loaded or executed, and nothing is downloaded. By default this checks the digest only, not authenticity, identity, protocol or Component validity. With --component, the bounded bytes are also validated as a WebAssembly Component binary after the digest matches; WIT interfaces and trust are still not checked. With --no-imports, a valid Component that declares any top-level import is rejected; nested modules and components are not inspected separately. With --require-interface NAME, the valid Component must export a top-level Component instance whose name exactly matches NAME, case-sensitively and including any version; the instance's WIT signatures are not checked. With --require-function NAME, that same instance must directly export a function whose name exactly matches NAME; its signature is not checked by default. With --byte-signature, that function must also be synchronous and have exactly one list<u8> parameter, with any label, and a list<u8> result; this does not check the meaning or schema of those bytes, the provider protocol or trust. --compiler-abi is a preset for --component --no-imports --byte-signature with interface wsr:provider/compiler@0.1.0 and function compile, and cannot be combined with those flags; that shape is experimental and may change, not a stable provider contract."
    )]
    VerifyProvider {
        /// Expected digest: 64 lowercase hexadecimal characters
        #[arg(long, value_name = "HEX", required_unless_present = "compiler_pin")]
        sha256: Option<String>,
        /// Reject stdin larger than N bytes (positive integer, unlimited by default)
        #[arg(long, value_name = "N")]
        max_bytes: Option<std::num::NonZeroU64>,
        /// After the digest matches, validate the bytes as a WebAssembly Component (needs --max-bytes)
        #[arg(long, requires = "max_bytes")]
        component: bool,
        /// After Component validation, reject any top-level import (needs --component)
        #[arg(long, requires = "component")]
        no_imports: bool,
        /// After Component validation, require a top-level instance export with exactly this name (needs --component)
        #[arg(long, value_name = "NAME", requires = "component")]
        require_interface: Option<String>,
        /// Require that instance to directly export a function with exactly this name (needs --require-interface)
        #[arg(long, value_name = "NAME", requires = "require_interface")]
        require_function: Option<String>,
        /// Require that function to be synchronous with one byte list argument and a byte list result (needs --require-function)
        #[arg(long, requires = "require_function")]
        byte_signature: bool,
        /// Check the experimental compiler shape instead of passing the Component flags (needs --max-bytes)
        #[arg(
            long,
            requires = "max_bytes",
            conflicts_with_all = ["component", "no_imports", "require_interface", "require_function", "byte_signature"]
        )]
        compiler_abi: bool,
        /// Read an experimental JSON pin instead of --sha256 (needs --compiler-abi). Provider and version are unauthenticated declarations
        // Clap waives `requires` when the required flag conflicts with a present one, so every
        // manual flag is listed here too.
        #[arg(
            long,
            value_name = "FILE",
            requires = "compiler_abi",
            conflicts_with_all = ["sha256", "component", "no_imports", "require_interface", "require_function", "byte_signature"]
        )]
        compiler_pin: Option<PathBuf>,
    },
}
