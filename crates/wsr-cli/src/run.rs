use std::path::PathBuf;

use clap::{Args, ValueEnum, ValueHint};

/// Arguments for `wsr run`.
#[derive(Args, Debug)]
pub struct RunArgs {
    /// Workflow file to select
    #[arg(value_hint = ValueHint::FilePath)]
    pub file: Option<PathBuf>,

    /// Trigger event to select (e.g. push, pull_request)
    #[arg(long)]
    pub event: Option<String>,

    /// Preview static job dependencies for an explicit file without execution
    #[arg(long)]
    pub dry_run: bool,

    /// Select one job to run in a VM on Apple silicon (experimental), or repeat with --dry-run to preview jobs and prerequisites
    #[arg(long, value_name = "ID")]
    pub job: Vec<String>,

    /// Group the static preview by dependency depth, starting at layer 1
    #[arg(long, requires = "dry_run")]
    pub layers: bool,

    /// Pack layers into equal-duration rounds of at most N jobs in FIFO release order (no timing guarantee)
    #[arg(long, value_name = "N", requires_all = ["layers", "dry_run"])]
    pub max_parallel: Option<std::num::NonZeroUsize>,

    /// List step kinds in declaration order without printing scripts or action references
    #[arg(long, requires = "dry_run")]
    pub steps: bool,

    /// List declared job and step timeouts without inferring defaults or enforcing them
    #[arg(long, requires = "dry_run")]
    pub timeouts: bool,

    /// Show one longest dependency chain by job count, ignoring duration
    #[arg(long, requires = "dry_run")]
    pub longest_chain: bool,

    /// Fail unless every previewed job uses a recognized static Linux label (no execution)
    #[arg(long, requires = "dry_run")]
    pub check_linux: bool,

    /// With --check-linux, declare the target guest architecture and accept only its labels (not detected or emulated)
    #[arg(long, value_enum, value_name = "ARCH", requires_all = ["check_linux", "dry_run"])]
    pub linux_arch: Option<LinuxArch>,

    /// Fail unless remote step actions and workflow calls pin a 40-hex commit SHA (no fetching)
    #[arg(long, requires = "dry_run")]
    pub check_action_pins: bool,

    /// Fail unless direct docker:// steps pin an @sha256: digest (no pulling or verification)
    #[arg(long, requires = "dry_run")]
    pub check_docker_pins: bool,

    /// Fail unless every previewed step is a run step with a static sh or bash shell (no execution)
    #[arg(long, requires = "dry_run")]
    pub check_shells: bool,

    /// Fail if a previewed job has a job or step condition, matrix, dynamic strategy or reusable call (graph only)
    #[arg(long, requires = "dry_run")]
    pub check_static_graph: bool,

    /// Fail before parsing unless the workflow file's exact bytes match this SHA-256 (64 lowercase hex)
    #[arg(long, value_name = "HEX", requires = "dry_run")]
    pub source_sha256: Option<String>,

    /// Decode a private literal-step plan (unconfigured push and workflow_dispatch triggers as a scalar, list or mapping, ubuntu-24.04 jobs (exactly ubuntu-24.04-arm on every job with --check-linux --linux-arch arm64) of literal run steps with shell sh by step or exact defaults.run.shell, optional needs, integer job timeout-minutes, literal names and empty workflow or job permissions {}, which are ignored and grant nothing); nothing runs
    #[arg(long, requires = "dry_run")]
    pub literal_plan: bool,

    /// Fail unless an experimental compiler plan on stdin equals the previewed literal plan; job timeouts need wsr:plan/sh@0.2.0, --linux-arch arm64 is refused (schemas record no architecture) and nothing runs
    #[arg(long, requires_all = ["literal_plan", "dry_run"])]
    pub check_plan: bool,

    /// With --check-plan, fail before decoding unless stdin's exact bytes match this SHA-256 (64 lowercase hex)
    #[arg(long, value_name = "HEX", requires_all = ["check_plan", "literal_plan", "dry_run"])]
    pub plan_sha256: Option<String>,

    /// Fail unless every selected job declares timeout-minutes of at most N (1 to 4294967295); declarations only, nothing is enforced
    #[arg(long, value_name = "N", requires_all = ["literal_plan", "dry_run"])]
    pub max_job_minutes: Option<std::num::NonZeroU32>,

    /// Write only one step's script to stdout, exactly as decoded, once every check passes: exact job ID and 1-based step number; raw control bytes can reach a terminal and nothing runs
    // Clap waives `requires` when the required flag conflicts with a present one, so
    // `max_parallel` is listed beside `layers`.
    #[arg(
        long,
        value_name = "JOB:STEP",
        value_parser = job_step,
        requires_all = ["literal_plan", "dry_run"],
        conflicts_with_all = ["job", "layers", "max_parallel", "steps", "timeouts", "longest_chain"]
    )]
    pub print_script: Option<(String, std::num::NonZeroU32)>,

    /// Request detailed diagnostics (not implemented yet)
    #[arg(long)]
    pub verbose: bool,

    /// Skip prompts; does not grant access (not implemented yet)
    #[arg(long)]
    pub yes: bool,

    /// Only human output is supported for the static preview
    #[arg(long, value_enum, default_value = "human")]
    pub format: OutputFormat,
}

/// Splits `JOB:STEP` at the first colon; job IDs never contain one. Signs are refused.
fn job_step(text: &str) -> Result<(String, std::num::NonZeroU32), &'static str> {
    text.split_once(':')
        .filter(|(job, step)| !job.is_empty() && step.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|(job, step)| Some((job.to_owned(), step.parse().ok()?)))
        .ok_or("expected JOB:STEP with a step number from 1 to 4294967295")
}

/// Explicit target guest architecture for `--check-linux` (D-035); never detected from the host.
#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxArch {
    /// GitHub-hosted x64 Linux labels.
    X64,
    /// GitHub-hosted arm64 Linux labels.
    Arm64,
}

/// Requested presentation format; execution reporting is not implemented yet.
#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Human-readable output.
    Human,
    /// GitHub Actions annotations.
    Gha,
}
