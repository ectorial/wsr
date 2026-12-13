use std::io::{ErrorKind, Read, Write as _};

use sha2::{Digest as _, Sha256};

/// Streams `reader` through SHA-256 with a fixed buffer and compares it with a 64-character
/// lowercase hex `pin`. Digest only: bytes are never interpreted, loaded or executed, and
/// errors never echo the pin or the input.
pub(crate) fn verify_sha256(mut reader: impl Read, pin: &str) -> anyhow::Result<()> {
    if pin.len() != 64 || !pin.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        anyhow::bail!("--sha256 must be 64 lowercase hexadecimal characters");
    }
    let mut hasher = Sha256::new();
    let read = std::io::copy(&mut reader, &mut hasher)
        .map_err(|error| anyhow::anyhow!("read: {error}"))?;
    anyhow::ensure!(read > 0, "input is empty; pipe the provider artifact");
    anyhow::ensure!(
        format!("{:x}", hasher.finalize()) == pin,
        "sha256 does not match the pin"
    );
    Ok(())
}

pub fn run(pin: &str) -> anyhow::Result<()> {
    verify_sha256(std::io::stdin().lock(), pin)
        .map_err(|error| anyhow::anyhow!("wsr verify-provider: {error}"))?;
    let report = "sha256: matches pin\nscope: byte digest only; the artifact was not loaded or \
                  executed, and its authenticity, identity, protocol and Component validity are not checked\n";
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(report.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result.map_err(|error| anyhow::anyhow!("wsr verify-provider: stdout: {error}")),
    }
}
