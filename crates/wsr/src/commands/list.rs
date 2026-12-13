use std::fmt::Write as _;
use std::io::{ErrorKind, Write as _};
use std::path::Path;

const WORKFLOWS: &str = ".github/workflows";

pub fn run() -> anyhow::Result<()> {
    let mut report = String::new();
    for name in workflow_names()? {
        writeln!(
            report,
            "{WORKFLOWS}/{}",
            super::inspect::escape_unprintable(&name)
        )?;
    }
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(report.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result.map_err(|error| anyhow::anyhow!("wsr list: stdout: {error}")),
    }
}

/// Direct regular `.yml`/`.yaml` files, sorted; nothing is followed through a symbolic link.
fn workflow_names() -> anyhow::Result<Vec<String>> {
    for path in [".github", WORKFLOWS] {
        match Path::new(path).symlink_metadata() {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => anyhow::bail!("wsr list: {path}: {error}"),
            Ok(meta) if meta.is_symlink() => {
                anyhow::bail!("wsr list: {path}: symbolic link not followed")
            }
            Ok(meta) if !meta.is_dir() => anyhow::bail!("wsr list: {path}: not a directory"),
            Ok(_) => {}
        }
    }
    let io = |error: std::io::Error| anyhow::anyhow!("wsr list: {WORKFLOWS}: {error}");
    let mut names = Vec::new();
    for entry in std::fs::read_dir(WORKFLOWS).map_err(io)? {
        let entry = entry.map_err(io)?;
        let name = entry.file_name();
        let extension = Path::new(&name).extension();
        if !matches!(extension.and_then(|e| e.to_str()), Some("yml" | "yaml"))
            || !entry.file_type().map_err(io)?.is_file()
        {
            continue;
        }
        let Some(name) = name.to_str() else {
            anyhow::bail!("wsr list: {WORKFLOWS}: file name is not valid UTF-8: {name:?}");
        };
        names.push(name.to_owned());
    }
    names.sort_unstable();
    Ok(names)
}
