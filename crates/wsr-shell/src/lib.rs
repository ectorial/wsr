//! System command execution scaffold with an experimental guest result encoder and decoder.
//!
//! Current status: no command is launched and no isolation is implemented. This crate only
//! encodes and decodes one step result, or one job's back-to-back results, in the byte format a
//! Linux guest (D-035) sends.
//! Decoding establishes neither trust in its sender nor runtime, VM or security guarantees.
//! Accepted design and open choices are recorded in the repository PLAN.md.

use std::fmt;
use std::io::{self, Read, Write};
use std::num::NonZeroUsize;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::time::{Duration, Instant};

/// Largest combined stdout and stderr size accepted from one step result: 1 MiB.
pub const MAX_GUEST_LOG_BYTES: u64 = 1 << 20;

/// Largest stdout, and separately stderr, accepted from one step by [`read_guest_job_results`].
/// It mirrors `LOG_MAX` in the guest's `init.c`; change both together.
pub const MAX_STEP_STREAM_BYTES: u32 = 65_536;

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

/// One job's decoded, untrusted guest results.
pub struct GuestJobResults {
    /// The results of the steps that sent a frame, in order.
    pub results: Vec<GuestStepResult>,
    /// Why the next step stopped without logs, if any. All preceding steps then exited 0.
    pub interruption: Option<GuestStepInterruption>,
}

/// A terminal job record without a step exit code or logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestStepInterruption {
    /// A stream exceeded [`MAX_STEP_STREAM_BYTES`], even if the limit killed the child.
    Overflow,
    /// The child was killed by a signal after earlier steps finished.
    Signal,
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
    TimedOut,
    Write,
}

impl fmt::Display for GuestResultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Read => "guest result could not be read",
            Self::Malformed => "guest result has an unknown format",
            Self::Truncated => "guest result is truncated",
            Self::TooLarge => "guest result logs exceed the size limit",
            Self::TrailingBytes => "guest result has trailing bytes",
            Self::TimedOut => "guest result was not complete by the deadline",
            Self::Write => "guest result could not be written",
        })
    }
}

impl std::error::Error for GuestResultError {}

/// Encodes one guest step result in the format [`read_guest_step_result`] decodes.
///
/// Logs over [`MAX_GUEST_LOG_BYTES`] combined are refused with [`GuestResultError::TooLarge`]
/// before anything is written. The header and both logs are written straight from their slices,
/// retrying short and interrupted writes, then the writer is flushed. Any write or flush failure
/// is [`GuestResultError::Write`], which never echoes the logs; a partial frame may already have
/// been sent, and the reader must discard it. The caller closes the dedicated stream afterwards so
/// the reader sees end of stream, and owns any deadline; this function has none. On Unix,
/// `write_guest_step_result_until` writes a socket with one.
pub fn write_guest_step_result<W: Write>(
    mut writer: W,
    exit_code: u8,
    stdout: &[u8],
    stderr: &[u8],
) -> Result<(), GuestResultError> {
    let total = stdout.len() as u64 + stderr.len() as u64;
    if total > MAX_GUEST_LOG_BYTES {
        return Err(GuestResultError::TooLarge);
    }
    // Both lengths fit in `u32` because their sum is within the 1 MiB bound.
    let mut header = [0u8; 13];
    header[..4].copy_from_slice(b"WSR\x01");
    header[4] = exit_code;
    header[5..9].copy_from_slice(&(stdout.len() as u32).to_be_bytes());
    header[9..].copy_from_slice(&(stderr.len() as u32).to_be_bytes());
    // `write_all` retries short and interrupted writes and refuses a zero-length write.
    let mut send = || {
        writer.write_all(&header)?;
        writer.write_all(stdout)?;
        writer.write_all(stderr)?;
        writer.flush()
    };
    send().map_err(|_| GuestResultError::Write)
}

/// Encodes one guest step result like [`write_guest_step_result`] into an owned Unix socket,
/// refusing with [`GuestResultError::TimedOut`] unless the whole frame is sent and the write side
/// shut down by the absolute `deadline`.
///
/// Oversized logs are refused with [`GuestResultError::TooLarge`] before anything is written. The
/// stream is dedicated to one result and switched to blocking mode. Before every write, including
/// retries after short writes, the remaining time is recomputed from [`Instant::now`] and set as
/// the send timeout, capped at one minute and rechecked, so a stalled receiver cannot hold the
/// sender past the deadline and a distant deadline neither overflows nor panics. An expired
/// deadline is refused before any byte is written. On success the write side is shut down, so the
/// reader sees end of stream even if the socket was cloned. Success observed after the deadline is
/// still refused. Other failures, such as a closed peer, are [`GuestResultError::Write`].
///
/// Limits: on any error, part or all of the frame may already have reached the peer, which must
/// discard it. Refusal can lag the deadline by OS timer granularity, and [`Instant`] may not
/// advance while the host is suspended. A closed peer is an error rather than a signal only while
/// `SIGPIPE` is ignored, as Rust executables do by default. This bounds only the wait to send; it
/// does not authenticate the peer, launch a guest, prove a VM or enforce isolation.
#[cfg(unix)]
pub fn write_guest_step_result_until(
    stream: UnixStream,
    deadline: Instant,
    exit_code: u8,
    stdout: &[u8],
    stderr: &[u8],
) -> Result<(), GuestResultError> {
    stream
        .set_nonblocking(false)
        .map_err(|_| GuestResultError::Write)?;
    let mut writer = DeadlineWriter {
        stream,
        deadline,
        timed_out: false,
    };
    let result = write_guest_step_result(&mut writer, exit_code, stdout, stderr).and_then(|()| {
        let shutdown = writer.stream.shutdown(std::net::Shutdown::Write);
        shutdown.map_err(|_| GuestResultError::Write)
    });
    match result {
        Err(GuestResultError::Write) if writer.timed_out => Err(GuestResultError::TimedOut),
        result => accept_by(result, deadline),
    }
}

#[cfg(unix)]
struct DeadlineWriter {
    stream: UnixStream,
    deadline: Instant,
    timed_out: bool,
}

#[cfg(unix)]
impl Write for DeadlineWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        loop {
            let remaining = self.deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.timed_out = true;
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream
                .set_write_timeout(Some(remaining.min(MAX_WAIT)))?;
            match self.stream.write(buf) {
                // A timed-out wait reports `WouldBlock` on Unix; recheck the deadline.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                result => return result,
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Decodes exactly one guest step result from a dedicated, finite stream.
///
/// Format: `WSR`, version byte `1`, exit code `u8`, stdout and stderr lengths as big-endian
/// `u32`, the raw stdout and stderr bytes, then end of stream. The combined length is checked
/// against [`MAX_GUEST_LOG_BYTES`] before allocation. One extra byte is probed to refuse
/// trailing data; nothing beyond it is read.
///
/// Reads block. The caller's transport must impose a deadline; this function has none. On Unix,
/// `read_guest_step_result_until` reads a socket with one.
pub fn read_guest_step_result<R: Read>(mut reader: R) -> Result<GuestStepResult, GuestResultError> {
    let mut header = [0; 13];
    read_exact(&mut reader, &mut header)?;
    let result = read_frame(&mut reader, header, |out, err| {
        u64::from(out) + u64::from(err) <= MAX_GUEST_LOG_BYTES
    })?;
    if at_eof(&mut reader)? {
        Ok(result)
    } else {
        Err(GuestResultError::TrailingBytes)
    }
}

/// Decodes one job's step results from a dedicated, finite stream of back-to-back frames.
///
/// Each frame has the [`read_guest_step_result`] layout. The stream holds exactly `steps` frames,
/// or fewer ending with the first nonzero exit (a valid result), then end of stream. Stdout and
/// stderr are each limited to [`MAX_STEP_STREAM_BYTES`], checked before any payload is read or
/// allocated. An oversized header (overflow) or, after a successful step, `WSR-SIGNAL-v1` (signal)
/// replaces the interrupted step's frame and ends the job. Any byte after a failure or beyond `steps` is
/// refused after reading one byte past the end. Any error returns no results.
///
/// Not guaranteed: frames carry no index, so order and authenticity are unproven; a step controls
/// its own logs and exit code; a valid stream can accompany a timed-out VM helper, so the caller
/// must separately require that the helper exited successfully; and reads block with no deadline.
/// `wsr run` calls this only after the VM helper exits 0. It is not isolation evidence.
pub fn read_guest_job_results<R: Read>(
    mut reader: R,
    steps: NonZeroUsize,
) -> Result<GuestJobResults, GuestResultError> {
    let mut results = Vec::new();
    let interruption = loop {
        let mut header = [0; 13];
        read_exact(&mut reader, &mut header)?;
        if !results.is_empty() && &header == b"WSR-SIGNAL-v1" {
            break Some(GuestStepInterruption::Signal);
        }
        let result = match read_frame(&mut reader, header, |out, err| {
            out <= MAX_STEP_STREAM_BYTES && err <= MAX_STEP_STREAM_BYTES
        }) {
            // The guest marks an overflowing step with an oversized header and nothing after it.
            Err(GuestResultError::TooLarge) => break Some(GuestStepInterruption::Overflow),
            result => result?,
        };
        let last = result.exit_code != 0 || results.len() + 1 == steps.get();
        results.push(result);
        if last {
            break None;
        }
    };
    if at_eof(&mut reader)? {
        Ok(GuestJobResults {
            results,
            interruption,
        })
    } else {
        Err(GuestResultError::TrailingBytes)
    }
}

/// Checks the header and reads the payload only if both declared log lengths pass `fits`.
fn read_frame<R: Read>(
    reader: &mut R,
    header: [u8; 13],
    fits: fn(u32, u32) -> bool,
) -> Result<GuestStepResult, GuestResultError> {
    if header[..4] != *b"WSR\x01" {
        return Err(GuestResultError::Malformed);
    }
    let stdout_len = u32::from_be_bytes([header[5], header[6], header[7], header[8]]);
    let stderr_len = u32::from_be_bytes([header[9], header[10], header[11], header[12]]);
    if !fits(stdout_len, stderr_len) {
        return Err(GuestResultError::TooLarge);
    }
    let mut stdout = vec![0; stdout_len as usize];
    read_exact(reader, &mut stdout)?;
    let mut stderr = vec![0; stderr_len as usize];
    read_exact(reader, &mut stderr)?;
    Ok(GuestStepResult {
        exit_code: header[4],
        stdout,
        stderr,
    })
}

/// Probes one byte: `true` at end of stream, `false` if the stream continues.
fn at_eof<R: Read>(reader: &mut R) -> Result<bool, GuestResultError> {
    let mut probe = [0u8; 1];
    loop {
        match reader.read(&mut probe) {
            Ok(n) => return Ok(n == 0),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(map_io(&e)),
        }
    }
}

/// Decodes one guest step result like [`read_guest_step_result`], but refuses with
/// [`GuestResultError::TimedOut`] unless the whole result, including end of stream, arrives by
/// the absolute `deadline`.
///
/// The stream is owned, dedicated to one result and switched to blocking mode. Before every
/// read, including the end-of-stream probe, the remaining time is recomputed from
/// [`Instant::now`] and set as the socket read timeout, so a peer that stalls or drips bytes
/// slowly cannot extend the wait. An already expired deadline is refused before reading. Each
/// wait is capped at one minute and then rechecked, so a distant deadline neither overflows nor
/// panics. If the system refuses the timeout, as macOS does once the peer has closed, the read
/// does not wait and a read that would block is refused.
/// A result decoded after the deadline, such as end of stream seen by a late wake or by that
/// non-waiting read, is still refused.
///
/// Limits: the OS may wake a read late by its timer and scheduling granularity, so refusal can
/// come somewhat after the deadline. [`Instant`] follows the platform monotonic clock, which may
/// not advance while the host is suspended. This bounds only the wait for bytes; it does not
/// authenticate the peer, launch a guest or enforce isolation.
#[cfg(unix)]
pub fn read_guest_step_result_until(
    stream: UnixStream,
    deadline: Instant,
) -> Result<GuestStepResult, GuestResultError> {
    stream
        .set_nonblocking(false)
        .map_err(|_| GuestResultError::Read)?;
    accept_by(
        read_guest_step_result(Deadline { stream, deadline }),
        deadline,
    )
}

/// Refuses a result if the deadline passed while the last read or write was in flight.
#[cfg(unix)]
fn accept_by<T>(
    result: Result<T, GuestResultError>,
    deadline: Instant,
) -> Result<T, GuestResultError> {
    match result {
        Ok(_) if Instant::now() >= deadline => Err(GuestResultError::TimedOut),
        result => result,
    }
}

/// Longest single socket wait; longer deadlines are rechecked after each wait.
#[cfg(unix)]
const MAX_WAIT: Duration = Duration::from_secs(60);

#[cfg(unix)]
struct Deadline {
    stream: UnixStream,
    deadline: Instant,
}

#[cfg(unix)]
impl Read for Deadline {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let remaining = self.deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let wait = Some(remaining.min(MAX_WAIT));
            if self.stream.set_read_timeout(wait).is_err() {
                // Some systems (macOS) refuse a timeout once the peer has closed. Read without
                // waiting instead; a read that would still block is refused, never waited on.
                self.stream.set_nonblocking(true)?;
                return self.stream.read(buf);
            }
            match self.stream.read(buf) {
                // A timed-out wait reports `WouldBlock` on Unix; recheck the deadline.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                result => return result,
            }
        }
    }
}

fn read_exact<R: Read>(reader: &mut R, buf: &mut [u8]) -> Result<(), GuestResultError> {
    reader.read_exact(buf).map_err(|e| match e.kind() {
        io::ErrorKind::UnexpectedEof => GuestResultError::Truncated,
        _ => map_io(&e),
    })
}

fn map_io(e: &io::Error) -> GuestResultError {
    match e.kind() {
        io::ErrorKind::TimedOut => GuestResultError::TimedOut,
        _ => GuestResultError::Read,
    }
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

    fn frame(exit: u8, out: &[u8], err: &[u8]) -> Vec<u8> {
        let len = |log: &[u8]| u32::try_from(log.len()).unwrap();
        encode(exit, len(out), len(err), &[out, err].concat())
    }

    type Row = (u8, Vec<u8>, Vec<u8>);

    fn row(exit: u8, out: &[u8], err: &[u8]) -> Row {
        (exit, out.to_vec(), err.to_vec())
    }

    use GuestStepInterruption::{Overflow, Signal};

    fn job(
        reader: impl Read,
        steps: usize,
    ) -> Result<(Vec<Row>, Option<GuestStepInterruption>), GuestResultError> {
        let job = read_guest_job_results(reader, NonZeroUsize::new(steps).unwrap())?;
        let rows = job.results.into_iter();
        let rows = rows.map(|r| (r.exit_code, r.stdout, r.stderr)).collect();
        Ok((rows, job.interruption))
    }

    const PASS: &[u8] = b"WSR\x01\x00\x00\x00\x00\x02\x00\x00\x00\x03abxyz";
    const FAIL: &[u8] = b"WSR\x01\x1d\x00\x00\x00\x00\x00\x00\x00\x04boom";
    const NEXT: &[u8] = b"WSR\x01\x00\x00\x00\x00\x01\x00\x00\x00\x00c";

    #[test]
    fn job_stream_accepts_full_and_failure_ended_jobs() {
        let first = row(0, b"ab", b"xyz");
        let failed = row(29, b"", b"boom");
        for (bytes, steps, want) in [
            (
                [PASS, FAIL].concat(),
                3,
                vec![first.clone(), failed.clone()],
            ),
            (
                [PASS, NEXT].concat(),
                2,
                vec![first.clone(), row(0, b"c", b"")],
            ),
            ([PASS, FAIL].concat(), 2, vec![first, failed]),
        ] {
            assert_eq!(job(&bytes[..], steps), Ok((want, None)));
        }
    }

    #[test]
    fn job_stream_refuses_every_proper_prefix_as_truncated() {
        let valid = [PASS, NEXT].concat();
        for len in 0..valid.len() {
            assert_eq!(job(&valid[..len], 2), Err(GuestResultError::Truncated));
        }
    }

    #[test]
    fn job_stream_refuses_extra_frames_and_bytes_after_one_probe() {
        for (bytes, steps, end) in [
            ([PASS, FAIL, NEXT].concat(), 3, PASS.len() + FAIL.len()),
            ([PASS, NEXT, NEXT].concat(), 2, PASS.len() + NEXT.len()),
            ([PASS, NEXT, b"x"].concat(), 2, PASS.len() + NEXT.len()),
        ] {
            let mut reader = Counted(&bytes[..], 0);
            assert_eq!(
                job(&mut reader, steps),
                Err(GuestResultError::TrailingBytes)
            );
            assert_eq!(reader.1, end + 1);
        }
    }

    #[test]
    fn job_stream_limits_each_stream_before_reading_payload() {
        let max = 65_536;
        let full = frame(0, &vec![b'a'; max], &vec![b'b'; max]);
        let want = row(0, &vec![b'a'; max], &vec![b'b'; max]);
        assert_eq!(
            job(&[&full[..], &full].concat()[..], 2),
            Ok((vec![want.clone(), want], None))
        );
        for (out, err) in [(65_537, 0), (0, 65_537), (u32::MAX, u32::MAX)] {
            for before in [vec![], PASS.to_vec()] {
                let header = encode(0, out, err, b"");
                let stream = before
                    .as_slice()
                    .chain(header.as_slice())
                    .chain(io::repeat(0));
                let mut reader = Counted(stream, 0);
                assert_eq!(job(&mut reader, 2), Err(GuestResultError::TrailingBytes));
                assert_eq!(reader.1, before.len() + 14);
            }
        }
    }

    #[test]
    fn job_stream_maps_bad_headers_and_reader_failures() {
        let bad = [PASS, b"WSX\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00"].concat();
        assert_eq!(job(&bad[..], 2), Err(GuestResultError::Malformed));
        let valid = [PASS, NEXT].concat();
        for len in [0, 5, PASS.len(), PASS.len() + 5, valid.len()] {
            let error = job((&valid[..len]).chain(Broken), 2);
            assert_eq!(error, Err(GuestResultError::Read));
        }
    }

    #[test]
    fn job_stream_keeps_a_frame_inside_a_log_as_data() {
        let inner = [FAIL, PASS].concat();
        let bytes = [frame(0, &inner, b""), NEXT.to_vec()].concat();
        assert_eq!(
            job(&bytes[..], 2),
            Ok((vec![row(0, &inner, b""), row(0, b"c", b"")], None))
        );
    }

    #[test]
    fn job_stream_accepts_a_signal_only_after_finished_steps_at_the_end() {
        use GuestResultError::{Malformed, TrailingBytes, Truncated};
        let signal = &b"WSR-SIGNAL-v1"[..];
        let bytes = [PASS, NEXT, signal].concat();
        let rows = vec![row(0, b"ab", b"xyz"), row(0, b"c", b"")];
        assert_eq!(job(&bytes[..], 4), Ok((rows, Some(Signal))));
        assert_eq!(err(signal), Some(Malformed));
        for len in 0..signal.len() {
            assert_eq!(job(&[PASS, &signal[..len]].concat()[..], 2), Err(Truncated));
        }
        for (bytes, count, error) in [
            (signal.to_vec(), 1, Malformed),
            ([PASS, b"WSR-SIGNAL-v2"].concat(), 2, Malformed),
            ([PASS, signal, b"x"].concat(), 3, TrailingBytes),
            ([PASS, signal, NEXT].concat(), 3, TrailingBytes),
            ([FAIL, signal].concat(), 2, TrailingBytes),
            ([PASS, signal].concat(), 1, TrailingBytes),
        ] {
            assert_eq!(job(&bytes[..], count), Err(error));
        }
    }

    #[test]
    fn job_stream_keeps_finished_steps_only_before_an_overflow() {
        let rows = vec![row(0, b"ab", b"xyz"), row(0, b"c", b"")];
        for (out, err) in [(65_537, 0), (0, 65_537), (u32::MAX, u32::MAX)] {
            let over = encode(0, out, err, b"");
            assert_eq!(job(&over[..], 2), Ok((vec![], Some(Overflow))));
            let bytes = [PASS, NEXT, &over].concat();
            assert_eq!(job(&bytes[..], 3), Ok((rows.clone(), Some(Overflow))));
        }
        let over = encode(0, 65_537, 0, b"");
        // Truncated, after a failure, beyond the job or followed by a byte: no results.
        use GuestResultError::{TrailingBytes as Extra, Truncated};
        for (bytes, steps, error) in [
            ([PASS, &over[..12]].concat(), 3, Truncated),
            ([FAIL, &over].concat(), 3, Extra),
            ([PASS, NEXT, &over].concat(), 2, Extra),
            ([PASS, &over, b"x"].concat(), 3, Extra),
        ] {
            assert_eq!(job(&bytes[..], steps), Err(error));
        }
    }

    /// Fails the first read at end of stream with `Interrupted`.
    struct InterruptedAtEof<'a>(&'a [u8], bool);

    impl Read for InterruptedAtEof<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() && !std::mem::replace(&mut self.1, true) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.0.read(buf)
        }
    }

    #[test]
    fn job_stream_retries_an_interrupted_end_of_stream_probe() {
        let bytes = [PASS, NEXT].concat();
        assert_eq!(
            job(InterruptedAtEof(&bytes, false), 2),
            Ok((vec![row(0, b"ab", b"xyz"), row(0, b"c", b"")], None))
        );
    }

    /// Accepts at most `chunk` bytes per write after one interruption; can fail writes or flush.
    #[derive(Default)]
    struct Sink {
        out: Vec<u8>,
        chunk: usize,
        calls: usize,
        flushed: bool,
        fail_after: Option<usize>,
        fail_flush: bool,
    }

    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.calls += 1;
            if self.calls == 1 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if self.fail_after.is_some_and(|n| self.out.len() >= n) {
                return Err(io::Error::other("secret transport failure"));
            }
            let n = buf.len().min(self.chunk);
            self.out.extend_from_slice(&buf[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.fail_flush {
                return Err(io::Error::other("secret flush failure"));
            }
            self.flushed = true;
            Ok(())
        }
    }

    fn sink(chunk: usize) -> Sink {
        Sink {
            chunk,
            ..Sink::default()
        }
    }

    #[test]
    fn writes_known_bytes_through_short_and_interrupted_writes_then_flushes() {
        let mut out = sink(3);
        write_guest_step_result(&mut out, 137, b"out", b"\x00\xff").unwrap();
        assert_eq!(out.out, b"WSR\x01\x89\0\0\0\x03\0\0\0\x02out\x00\xff");
        assert!(out.flushed);
    }

    #[test]
    fn written_binary_results_round_trip_through_the_decoder() {
        let (stdout, stderr) = (b"\x00\xff\x1b[2J".as_slice(), b"\xc3\x28\n".as_slice());
        let mut out = sink(usize::MAX);
        write_guest_step_result(&mut out, 1, stdout, stderr).unwrap();
        assert_eq!(ok(&out.out), (1, stdout.to_vec(), stderr.to_vec()));
        out.out.clear();
        write_guest_step_result(&mut out, 0, b"", b"").unwrap();
        assert_eq!(ok(&out.out), (0, vec![], vec![]));
    }

    #[test]
    fn writes_the_exact_limit_and_refuses_more_before_any_write() {
        let limit = vec![b'x'; MAX_GUEST_LOG_BYTES as usize];
        let (out_half, err_half) = limit.split_at(limit.len() / 2);
        let mut out = sink(usize::MAX);
        write_guest_step_result(&mut out, 0, out_half, err_half).unwrap();
        assert_eq!(out.out.len(), 13 + limit.len());
        let over = vec![b'x'; limit.len() + 1];
        for (stdout, stderr) in [(&over[..], &b""[..]), (out_half, &over[out_half.len()..])] {
            let mut out = sink(usize::MAX);
            let error = write_guest_step_result(&mut out, 0, stdout, stderr).err();
            assert_eq!(error, Some(GuestResultError::TooLarge));
            assert_eq!((out.calls, out.flushed), (0, false));
        }
    }

    #[test]
    fn maps_write_and_flush_failures_to_a_fixed_error() {
        let failing = [
            Sink {
                fail_after: Some(0),
                ..sink(4)
            },
            Sink {
                fail_after: Some(13),
                ..sink(4)
            },
            Sink {
                fail_flush: true,
                ..sink(4)
            },
            sink(0),
        ];
        for mut out in failing {
            let error = write_guest_step_result(&mut out, 2, b"secret-out", b"secret-err");
            let error = error.err().unwrap();
            assert_eq!(error, GuestResultError::Write);
            assert!(!error.to_string().contains("secret"));
            assert!(!out.flushed);
        }
    }

    #[cfg(unix)]
    mod deadline {
        use super::*;
        use std::io::Write;
        use std::thread;

        const MS: Duration = Duration::from_millis(1);
        /// A peer that never finishes is closed after this, so a broken deadline fails, not hangs.
        const GUARD: Duration = Duration::from_secs(3);
        const CHUNK: usize = 4096;

        /// Writes `chunks` with `gap` before each, then keeps the socket open until `GUARD`.
        fn peer(chunks: Vec<Vec<u8>>, gap: Duration) -> UnixStream {
            let (ours, mut theirs) = UnixStream::pair().unwrap();
            thread::spawn(move || {
                let start = Instant::now();
                for chunk in chunks {
                    thread::sleep(gap);
                    if theirs.write_all(&chunk).is_err() {
                        return;
                    }
                }
                thread::sleep(GUARD.saturating_sub(start.elapsed()));
            });
            ours
        }

        fn timed(stream: UnixStream, wait: Duration) -> (Option<GuestResultError>, Duration) {
            let start = Instant::now();
            let result = read_guest_step_result_until(stream, start + wait);
            (result.err(), start.elapsed())
        }

        #[test]
        fn decodes_a_closed_stream_before_a_distant_deadline() {
            let (ours, mut theirs) = UnixStream::pair().unwrap();
            theirs.write_all(&encode(3, 2, 0, b"ok")).unwrap();
            drop(theirs);
            let far = Instant::now() + Duration::from_secs(u64::from(u32::MAX));
            let result = read_guest_step_result_until(ours, far).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!((result.exit_code(), result.stdout()), (3, &b"ok"[..]));
        }

        #[test]
        fn refuses_an_expired_deadline_without_waiting() {
            let (ours, mut theirs) = UnixStream::pair().unwrap();
            theirs.write_all(&encode(0, 0, 0, b"")).unwrap();
            drop(theirs);
            let past = Instant::now() - 10 * MS;
            let error = read_guest_step_result_until(ours, past).err();
            assert_eq!(error, Some(GuestResultError::TimedOut));
        }

        #[test]
        fn refuses_a_decoded_result_that_completed_after_the_deadline() {
            let late = read_guest_step_result(&encode(0, 0, 0, b"")[..]);
            let error = accept_by(late, Instant::now() - MS).err();
            assert_eq!(error, Some(GuestResultError::TimedOut));
            let late_write = accept_by(Ok(()), Instant::now() - MS);
            assert_eq!(late_write, Err(GuestResultError::TimedOut));
        }

        #[test]
        fn refuses_stalled_streams_including_a_missing_eof() {
            let complete = encode(0, 0, 0, b"");
            for sent in [vec![], complete[..6].to_vec(), complete] {
                let (error, elapsed) = timed(peer(vec![sent], MS), 100 * MS);
                assert_eq!(error, Some(GuestResultError::TimedOut));
                assert!(elapsed >= 100 * MS && elapsed < GUARD, "{elapsed:?}");
            }
        }

        #[test]
        fn refuses_a_slow_drip_that_overruns_the_whole_deadline() {
            let drip = encode(0, 4, 0, b"slow").into_iter().map(|b| vec![b]);
            let (error, elapsed) = timed(peer(drip.collect(), 20 * MS), 100 * MS);
            assert_eq!(error, Some(GuestResultError::TimedOut));
            assert!(elapsed < 17 * 20 * MS, "{elapsed:?}");
        }

        /// Writes with a deadline on a clone-held socket, so only a write shutdown gives EOF.
        fn write_until(
            deadline: Instant,
            stdout: &[u8],
        ) -> (Result<(), GuestResultError>, Vec<u8>) {
            let (ours, mut theirs) = UnixStream::pair().unwrap();
            let _clone = ours.try_clone().unwrap();
            let result = write_guest_step_result_until(ours, deadline, 0, stdout, b"");
            theirs.set_nonblocking(true).unwrap();
            let mut got = vec![];
            let _ = theirs.read_to_end(&mut got);
            (result, got)
        }

        #[test]
        fn writes_one_frame_that_the_deadline_reader_decodes_through_backpressure() {
            let (ours, theirs) = UnixStream::pair().unwrap();
            let _clone = ours.try_clone().unwrap();
            let logs = vec![b'x'; MAX_GUEST_LOG_BYTES as usize];
            let far = Instant::now() + Duration::from_secs(u64::from(u32::MAX));
            let writer = thread::spawn(move || {
                let (out, err) = logs.split_at(logs.len() / 2);
                write_guest_step_result_until(ours, far, 9, out, err)
            });
            let result = read_guest_step_result_until(theirs, Instant::now() + GUARD);
            let result = result.unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(writer.join().unwrap(), Ok(()));
            let lens = (result.stdout().len(), result.stderr().len());
            assert_eq!((result.exit_code(), lens), (9, (1 << 19, 1 << 19)));
        }

        #[test]
        fn refuses_expired_or_oversized_results_before_any_byte() {
            let past = Instant::now() - MS;
            let (result, got) = write_until(past, b"out");
            assert_eq!((result, got.len()), (Err(GuestResultError::TimedOut), 0));
            let over = vec![0; MAX_GUEST_LOG_BYTES as usize + 1];
            let (result, got) = write_until(Instant::now() + GUARD, &over);
            assert_eq!((result, got.len()), (Err(GuestResultError::TooLarge), 0));
        }

        /// Fills the unread socket's send buffer in nonblocking mode until a chunk would block.
        fn fill_send_buffer(stream: &mut UnixStream) {
            stream.set_nonblocking(true).unwrap();
            for _ in 0..(64 << 20) / CHUNK {
                match stream.write(&[0; CHUNK]) {
                    Ok(0) => panic!("socket accepted zero bytes while filling"),
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
                    Err(e) => panic!("filling the send buffer failed: {e}"),
                }
            }
            panic!("send buffer did not fill within 64 MiB");
        }

        #[test]
        fn refuses_a_stalled_receiver_by_the_deadline() {
            let (mut ours, theirs) = UnixStream::pair().unwrap();
            fill_send_buffer(&mut ours);
            let probe = ours.write(&[0; CHUNK]);
            assert_eq!(
                probe.map_err(|e| e.kind()).err(),
                Some(io::ErrorKind::WouldBlock)
            );
            // The peer never reads; it closes after GUARD so a missing deadline fails, not hangs.
            thread::spawn(move || {
                thread::sleep(GUARD);
                drop(theirs);
            });
            let logs = vec![0; MAX_GUEST_LOG_BYTES as usize];
            let start = Instant::now();
            let result = write_guest_step_result_until(ours, start + 100 * MS, 0, &logs, b"");
            let elapsed = start.elapsed();
            assert_eq!(result, Err(GuestResultError::TimedOut));
            assert!(elapsed >= 100 * MS && elapsed < GUARD, "{elapsed:?}");
        }

        #[test]
        fn maps_a_closed_receiver_to_a_fixed_write_error() {
            let (ours, theirs) = UnixStream::pair().unwrap();
            drop(theirs);
            let far = Instant::now() + GUARD;
            let result = write_guest_step_result_until(ours, far, 0, b"secret", b"");
            assert_eq!(result, Err(GuestResultError::Write));
        }
    }
}
