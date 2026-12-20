//! Loading a guest asset from disk only if it matches its SHA-256 pin.

use sha2::{Digest as _, Sha256};
use std::{fmt, fs, io, io::Read, path::Path};

/// A fixed refusal from [`read_pinned_file`]; it never contains the file's contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinnedFileError {
    /// The pin is not 64 lowercase hexadecimal characters; the file was not touched.
    InvalidPin,
    /// Nothing exists at the path.
    Missing,
    /// The path could not be opened or read.
    Unreadable,
    /// The path's final component is not a regular file; links are refused too.
    NotRegularFile,
    /// The file is larger than `max_bytes`.
    TooLarge,
    /// The file's SHA-256 is not the pin.
    DigestMismatch,
}

impl fmt::Display for PinnedFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPin => "the pin must be 64 lowercase hexadecimal characters",
            Self::Missing => "the file does not exist",
            Self::Unreadable => "the file could not be read",
            Self::NotRegularFile => "the path is not a regular file",
            Self::TooLarge => "the file is larger than the allowed size",
            Self::DigestMismatch => "the file does not match its pin",
        })
    }
}

impl std::error::Error for PinnedFileError {}

/// Reads the file at `path` only if its SHA-256 is `sha256`, 64 lowercase hexadecimal characters,
/// and it has at most `max_bytes` bytes. The bytes returned are exactly the bytes hashed, so a later
/// change to the file does not matter. Any failure returns no bytes.
///
/// The final component must be a regular file: a symbolic link, FIFO, directory or device is
/// refused. That is checked without following links before opening, since opening a FIFO could
/// block, and again on the opened file. On Unix the open also uses `O_NOFOLLOW` and `O_NONBLOCK`.
/// Parent directories may be links. On other platforms nothing stops the final component from
/// being swapped for a link between the check and the open. It reads at most `max_bytes + 1` bytes
/// and never sizes a buffer from file metadata. It does not download anything, and a match shows
/// only that the bytes equal the pinned ones, not their origin, safety or isolation.
pub fn read_pinned_file(
    path: &Path,
    sha256: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, PinnedFileError> {
    use PinnedFileError::*;
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(InvalidPin);
    }
    let unopened = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => Missing,
        _ => Unreadable,
    };
    if !fs::symlink_metadata(path).map_err(unopened)?.is_file() {
        return Err(NotRegularFile);
    }
    let mut options = fs::File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.read(true).open(path).map_err(unopened)?;
    if !file.metadata().map_err(|_| Unreadable)?.is_file() {
        return Err(NotRegularFile);
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| Unreadable)?;
    if bytes.len() as u64 > max_bytes {
        return Err(TooLarge);
    }
    if sha256_hex(&bytes) != sha256 {
        return Err(DigestMismatch);
    }
    Ok(bytes)
}

/// The SHA-256 of `bytes` in lowercase hexadecimal.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// A temporary directory holding one file with `bytes`.
    fn file(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("asset");
        fs::write(&path, bytes).unwrap();
        (dir, path)
    }

    #[test]
    fn a_matching_file_returns_its_exact_bytes() {
        let (_dir, path) = file(b"guest asset");
        let read = read_pinned_file(&path, &hex(b"guest asset"), 1024);
        assert_eq!(read, Ok(b"guest asset".to_vec()));
        let (_dir, empty) = file(b"");
        let known = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(read_pinned_file(&empty, known, 0), Ok(Vec::new()));
    }

    #[test]
    fn a_changed_or_truncated_file_is_a_digest_mismatch() {
        let pin = hex(b"guest asset");
        for bytes in [&b"guest asseT"[..], b"guest asse"] {
            let (_dir, path) = file(bytes);
            assert_eq!(
                read_pinned_file(&path, &pin, 1024),
                Err(PinnedFileError::DigestMismatch)
            );
        }
    }

    #[test]
    fn the_size_limit_is_inclusive_and_u64_max_does_not_overflow() {
        let bytes = [7u8; 16];
        let (_dir, path) = file(&bytes);
        let pin = hex(&bytes);
        assert_eq!(read_pinned_file(&path, &pin, 16), Ok(bytes.to_vec()));
        assert_eq!(
            read_pinned_file(&path, &pin, 15),
            Err(PinnedFileError::TooLarge)
        );
        assert_eq!(read_pinned_file(&path, &pin, u64::MAX), Ok(bytes.to_vec()));
    }

    #[test]
    fn a_missing_path_an_unreadable_path_and_a_directory_are_refused() {
        let (dir, path) = file(b"x");
        let pin = hex(b"x");
        let missing = read_pinned_file(&dir.path().join("missing"), &pin, 1024);
        assert_eq!(missing, Err(PinnedFileError::Missing));
        // The parent is a file, so Unix cannot even look the path up.
        let unreadable = read_pinned_file(&path.join("x"), &pin, 1024);
        assert!(!cfg!(unix) || unreadable == Err(PinnedFileError::Unreadable));
        let directory = read_pinned_file(dir.path(), &pin, 1024);
        assert_eq!(directory, Err(PinnedFileError::NotRegularFile));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_a_valid_file_is_refused() {
        let (dir, path) = file(b"x");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        let read = read_pinned_file(&link, &hex(b"x"), 1024);
        assert_eq!(read, Err(PinnedFileError::NotRegularFile));
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_is_refused_without_blocking() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("fifo");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let pin = hex(b"");
        // A blocked read leaves this thread behind; the bounded wait still fails the test.
        std::thread::spawn(move || tx.send(read_pinned_file(&fifo, &pin, 1)));
        let result = rx.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(result, Ok(Err(PinnedFileError::NotRegularFile)));
    }

    #[test]
    fn an_invalid_pin_is_refused_even_when_the_file_does_not_exist() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        let good = hex(b"x");
        let pins = [good.to_uppercase(), good[..63].into(), format!("{good}0")];
        for pin in pins
            .iter()
            .map(String::as_str)
            .chain(["z".repeat(64).as_str(), ""])
        {
            let read = read_pinned_file(&missing, pin, 1024);
            assert_eq!(read, Err(PinnedFileError::InvalidPin), "{pin:?}");
        }
    }
}
