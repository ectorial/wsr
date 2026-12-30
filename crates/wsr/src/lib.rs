//! Binary library root for wsr.
//!
//! Argument parsing, help/version, dispatch, and static workflow inspection are implemented.
//! Only `wsr run FILE --job ID` executes: one job of literal `sh` or Bash scripts in a VM, experimentally.
//!
//! `crates/wsr` is the entry point to the wsr command-line interface.
//! The Rust API exposed here is not considered public — it exists solely to
//! support the binary targets in `src/bin/` and the integration tests in
//! `tests/`.
//!
//! # Structure
//!
//! ```text
//! crates/wsr/
//!   src/
//!     bin/
//!       wsr.rs        ← forward OS-string arguments to main()
//!     commands/
//!       mod.rs        ← dispatch table
//!       init.rs       ← wsr init
//!       run.rs        ← wsr run
//!       daemon.rs     ← wsr daemon
//!       list.rs       ← wsr list
//!       inspect.rs    ← wsr inspect
//!       cache.rs      ← wsr cache
//!       hook.rs       ← wsr hook
//!       status.rs     ← wsr status
//!     lib.rs          ← parsing, diagnostics, and process exit status
//! ```
//!
//! CLI argument types live in `wsr-cli`. Inspection and dependency previews read the explicit file; other
//! operational handlers remain placeholders, except that single-job run on Apple silicon.

use std::ffi::OsString;
use std::io::Write as _;
use std::process::ExitCode;

use clap::Parser;
use wsr_cli::Cli;

pub mod commands;

/// Internal process entrypoint for the binary; not a stable embedding API.
pub fn main(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            let _ = error.print();
            return ExitCode::from(error.exit_code() as u8);
        }
    };

    match commands::run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // A closed stderr must not turn the failure exit into a panic.
            let _ = writeln!(std::io::stderr(), "error: {error}");
            ExitCode::FAILURE
        }
    }
}
