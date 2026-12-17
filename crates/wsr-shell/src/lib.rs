//! System command execution scaffold with an experimental guest result decoder.
//!
//! Current status: no command is launched and no isolation is implemented. This crate only
//! decodes one step result from a byte stream that a future Linux guest (D-035) might send.
//! Decoding establishes neither trust in its sender nor runtime, VM or security guarantees.
//! Accepted design and open choices are recorded in the repository PLAN.md.

use std::fmt;
use std::io::{self, Read};

/// Largest combined stdout and stderr size accepted from one step result: 1 MiB.
pub const MAX_GUEST_LOG_BYTES: u64 = 1 << 20;

/// One decoded, untrusted guest step result.
///
/// Logs are raw bytes, kept separate and never rendered; they may be binary or contain control
/// characters. The type deliberately has no `Debug` so that logs cannot reach diagnostics.
pub struct GuestStepResult {
    exit_code: u8,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl GuestStepResult {
    /// The step's reported exit code; nonzero codes are valid results.
    pub fn exit_code(&self) -> u8 {
        self.exit_code
    }

    /// Raw stdout bytes.
    pub fn stdout(&self) -> &[u8] {
        &self.stdout
    }

    /// Raw stderr bytes.
    pub fn stderr(&self) -> &[u8] {
        &self.stderr
    }
}

/// A fixed refusal that never echoes received bytes; `Display` gives each variant's meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum GuestResultError {
    Read,
    Malformed,
    Truncated,
    TooLarge,
    TrailingBytes,
}

impl fmt::Display for GuestResultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Read => "guest result could not be read",
            Self::Malformed => "guest result has an unknown format",
            Self::Truncated => "guest result is truncated",
            Self::TooLarge => "guest result logs exceed the size limit",
            Self::TrailingBytes => "guest result has trailing bytes",
        })
    }
}

impl std::error::Error for GuestResultError {}

/// Decodes exactly one guest step result from a dedicated, finite stream.
///
/// Format: `WSR`, version byte `1`, exit code `u8`, stdout and stderr lengths as big-endian
/// `u32`, the raw stdout and stderr bytes, then end of stream. The combined length is checked
/// against [`MAX_GUEST_LOG_BYTES`] before allocation. One extra byte is probed to refuse
/// trailing data; nothing beyond it is read.
///
/// Reads block. The caller's transport must impose a deadline; this function has none.
pub fn read_guest_step_result<R: Read>(mut reader: R) -> Result<GuestStepResult, GuestResultError> {
    let mut header = [0u8; 13];
    read_exact(&mut reader, &mut header)?;
    if header[..4] != *b"WSR\x01" {
        return Err(GuestResultError::Malformed);
    }
    let stdout_len = u32::from_be_bytes([header[5], header[6], header[7], header[8]]);
    let stderr_len = u32::from_be_bytes([header[9], header[10], header[11], header[12]]);
    let total = u64::from(stdout_len) + u64::from(stderr_len);
    if total > MAX_GUEST_LOG_BYTES {
        return Err(GuestResultError::TooLarge);
    }
    let mut stdout = vec![0; stdout_len as usize];
    read_exact(&mut reader, &mut stdout)?;
    let mut stderr = vec![0; stderr_len as usize];
    read_exact(&mut reader, &mut stderr)?;
    let mut probe = [0u8; 1];
    loop {
        match reader.read(&mut probe) {
            Ok(0) => break,
            Ok(_) => return Err(GuestResultError::TrailingBytes),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return Err(GuestResultError::Read),
        }
    }
    let exit_code = header[4];
    Ok(GuestStepResult {
        exit_code,
        stdout,
        stderr,
    })
}

fn read_exact<R: Read>(reader: &mut R, buf: &mut [u8]) -> Result<(), GuestResultError> {
    reader.read_exact(buf).map_err(|e| match e.kind() {
        io::ErrorKind::UnexpectedEof => GuestResultError::Truncated,
        _ => GuestResultError::Read,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(exit: u8, stdout_len: u32, stderr_len: u32, logs: &[u8]) -> Vec<u8> {
        let mut bytes = vec![b'W', b'S', b'R', 1, exit];
        bytes.extend_from_slice(&stdout_len.to_be_bytes());
        bytes.extend_from_slice(&stderr_len.to_be_bytes());
        bytes.extend_from_slice(logs);
        bytes
    }

    fn ok(bytes: &[u8]) -> (u8, Vec<u8>, Vec<u8>) {
        let result = read_guest_step_result(bytes).unwrap_or_else(|e| panic!("{e}"));
        (result.exit_code, result.stdout, result.stderr)
    }

    fn err(reader: impl Read) -> Option<GuestResultError> {
        read_guest_step_result(reader).err()
    }

    /// Counts the bytes it hands out.
    struct Counted<R>(R, usize);

    impl<R: Read> Read for Counted<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.0.read(buf)?;
            self.1 += n;
            Ok(n)
        }
    }

    struct Broken;

    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("transport failed"))
        }
    }

    #[test]
    fn decodes_zero_nonzero_and_binary_results() {
        assert_eq!(ok(&encode(0, 0, 0, b"")), (0, vec![], vec![]));
        let (out, er) = (b"out\n".to_vec(), b"err\n".to_vec());
        assert_eq!(ok(&encode(137, 4, 4, b"out\nerr\n")), (137, out, er));
        let (out, er) = (b"\x00\xff\x1b[2J".to_vec(), b"\xc3\x28\n".to_vec());
        assert_eq!(
            ok(&encode(1, 6, 3, b"\x00\xff\x1b[2J\xc3\x28\n")),
            (1, out, er)
        );
    }

    #[test]
    fn refuses_malformed_and_truncated_streams() {
        let valid = encode(0, 3, 3, b"outerr");
        for bad_prefix in [&b"WSX\x01"[..], b"WSR\x02", b"wsr\x01"] {
            let mut bytes = valid.clone();
            bytes[..4].copy_from_slice(bad_prefix);
            assert_eq!(err(&bytes[..]), Some(GuestResultError::Malformed));
        }
        for len in 0..valid.len() {
            assert_eq!(err(&valid[..len]), Some(GuestResultError::Truncated));
        }
    }

    #[test]
    fn refuses_trailing_bytes_with_a_single_probe() {
        let mut bytes = encode(0, 3, 3, b"outerr");
        let expected = bytes.len() + 1;
        bytes.extend_from_slice(b"extra data");
        let mut reader = Counted(&bytes[..], 0);
        assert_eq!(err(&mut reader), Some(GuestResultError::TrailingBytes));
        assert_eq!(reader.1, expected);
    }

    #[test]
    fn enforces_the_combined_log_bound_without_overflow_or_reading_payload() {
        let half = u32::try_from(MAX_GUEST_LOG_BYTES / 2).unwrap();
        let at_limit = encode(0, half, half, &vec![b'x'; 2 * half as usize]);
        assert_eq!(ok(&at_limit).2.len(), half as usize);
        for (out, er) in [(1 << 20, 1), (u32::MAX, u32::MAX), (0, u32::MAX)] {
            let header = encode(0, out, er, b"");
            let mut reader = Counted(header.as_slice().chain(io::repeat(0)), 0);
            assert_eq!(err(&mut reader), Some(GuestResultError::TooLarge));
            assert_eq!(reader.1, 13);
        }
    }

    #[test]
    fn maps_reader_failures_to_a_fixed_error() {
        let valid = encode(2, 10, 10, b"secret-outsecret-err");
        for len in [0, 5, 15, 25, valid.len()] {
            let error = err((&valid[..len]).chain(Broken)).unwrap();
            assert_eq!(error, GuestResultError::Read);
            assert!(!error.to_string().contains("secret"));
        }
    }
}
