use std::io::{ErrorKind, Read, Write as _};

use std::num::NonZeroU64;

use sha2::{Digest as _, Sha256};

/// Streams `reader` through SHA-256 with a fixed buffer and compares it with a 64-character
/// lowercase hex `pin`. Digest only: bytes are never interpreted, loaded or executed, and
/// errors never echo the pin or the input.
pub(crate) fn verify_sha256(
    reader: impl Read,
    pin: &str,
    max_bytes: Option<NonZeroU64>,
) -> anyhow::Result<()> {
    if pin.len() != 64 || !pin.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        anyhow::bail!("--sha256 must be 64 lowercase hexadecimal characters");
    }
    let mut hasher = Sha256::new();
    let mut stream = reader.take(max_bytes.map_or(u64::MAX, NonZeroU64::get));
    let read = std::io::copy(&mut stream, &mut hasher)
        .map_err(|error| anyhow::anyhow!("read: {error}"))?;
    // Reaching the limit is not EOF. Probe once so a matching prefix cannot pass.
    if stream.limit() == 0 {
        let extra = std::io::copy(&mut stream.into_inner().take(1), &mut std::io::sink())
            .map_err(|error| anyhow::anyhow!("read: {error}"))?;
        anyhow::ensure!(extra == 0, "input exceeds --max-bytes");
    }
    anyhow::ensure!(read > 0, "input is empty; pipe the provider artifact");
    anyhow::ensure!(
        format!("{:x}", hasher.finalize()) == pin,
        "sha256 does not match the pin"
    );
    Ok(())
}

pub fn run(pin: &str, max_bytes: Option<NonZeroU64>) -> anyhow::Result<()> {
    verify_sha256(std::io::stdin().lock(), pin, max_bytes)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_reader_stops_after_one_extra_byte() {
        let mut input = std::io::Cursor::new([0; 4096]);
        let error = verify_sha256(&mut input, &"0".repeat(64), NonZeroU64::new(64)).unwrap_err();
        assert_eq!(error.to_string(), "input exceeds --max-bytes");
        assert_eq!(input.position(), 65);
    }
}
