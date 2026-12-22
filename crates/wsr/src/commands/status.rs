use std::io::{ErrorKind, Write as _};
use std::path::Path;

use super::list::{WORKFLOWS, workflow_names};

const CONFIG: &str = "wsr.toml";

/// Reports workflow candidates and config presence; reads neither file's contents.
pub fn run() -> anyhow::Result<()> {
    let count = workflow_names("status")?.len();
    let config = match Path::new(CONFIG).symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => "missing",
        Err(error) => anyhow::bail!("wsr status: {CONFIG}: {error}"),
        Ok(meta) if meta.is_symlink() => {
            anyhow::bail!("wsr status: {CONFIG}: symbolic link not followed")
        }
        Ok(meta) if !meta.is_file() => anyhow::bail!("wsr status: {CONFIG}: not a regular file"),
        Ok(_) => "present",
    };
    // Reads only this build's embedded helper: no guest cache, no network.
    let execution = if cfg!(all(target_os = "macos", target_arch = "aarch64"))
        && wsr_sandbox::vm_helper().is_some()
    {
        "experimental; wsr run FILE --job ID runs one job in a VM"
    } else {
        "unavailable; needs an Apple silicon macOS build with the VM helper"
    };
    let report = format!(
        "workflow candidates: {count} in {WORKFLOWS}\n{CONFIG}: {config}\n\
         validation: none; workflow and config contents are not read, nothing is bootstrapped\n\
         execution: {execution}\n"
    );
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(report.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result.map_err(|error| anyhow::anyhow!("wsr status: stdout: {error}")),
    }
}
