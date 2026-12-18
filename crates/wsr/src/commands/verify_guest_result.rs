use std::io::{ErrorKind, Write};

use wsr_shell::{MAX_GUEST_LOG_BYTES, read_guest_step_result};

/// Decodes one captured guest step result from stdin and reports only its declared exit code and
/// log sizes. The frame is untrusted; logs are never shown and nothing is executed.
pub fn run() -> anyhow::Result<()> {
    let result = read_guest_step_result(std::io::stdin().lock())
        .map_err(|error| anyhow::anyhow!("wsr verify-guest-result: {error}"))?;
    let report = format!(
        "guest result: valid experimental frame\nexit code: {}\nstdout bytes: {}\n\
         stderr bytes: {}\nlimits: {MAX_GUEST_LOG_BYTES} combined log bytes; stdin is read to \
         end of stream without a deadline\nscope: decoded only; the result is untrusted and \
         unauthenticated, logs are not shown and nothing was executed\n",
        result.exit_code(),
        result.stdout().len(),
        result.stderr().len(),
    );
    let mut stdout = std::io::stdout().lock();
    let written = stdout.write_all(report.as_bytes());
    match written.and_then(|()| stdout.flush()) {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => {
            result.map_err(|error| anyhow::anyhow!("wsr verify-guest-result: stdout: {error}"))
        }
    }
}
