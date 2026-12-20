//! Strict in-memory tar parsing for pinned guest archives.

use std::fmt;

/// A fixed refusal; it never contains archive contents or names.
///
/// Only `ustar` headers, POSIX or GNU, with plain member types (`0` to `6` and NUL) are accepted.
/// pax (`x`, `g`), GNU long name and link (`L`, `K`), sparse (`S`) and all other types, and a
/// nonempty name prefix, are refused, because ignoring them could select a wrong name or size.
/// So are base-256 sizes and links, directories or devices that claim data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TarError {
    /// A header has a bad checksum, no `ustar` magic or an unusable size.
    InvalidHeader,
    /// The archive uses a member type or a name prefix that this reader does not interpret.
    Unsupported,
}

impl fmt::Display for TarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidHeader => "the archive has an invalid header",
            Self::Unsupported => "the archive uses an unsupported tar feature",
        })
    }
}

impl std::error::Error for TarError {}

/// What an accepted header says about its member.
#[derive(Debug, PartialEq, Eq)]
struct Header<'a> {
    /// The name's exact bytes, up to the first NUL.
    name: &'a [u8],
    /// Whether this is a regular file, not a link, directory or device.
    regular: bool,
    /// The claimed data size, without padding; always 0 unless `regular`.
    size: u64,
}

/// Parses one member header. A zero block, which ends an archive, is not a header.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the follow-up `read_tar_members` will call it")
)]
fn parse_header(block: &[u8; 512]) -> Result<Header<'_>, TarError> {
    use TarError::*;
    // The checksum counts its own field as eight spaces.
    let sum: u64 = block.iter().map(|&b| u64::from(b)).sum();
    let field: u64 = block[148..156].iter().map(|&b| u64::from(b)).sum();
    if octal(&block[148..156]) != Some(sum - field + 8 * u64::from(b' '))
        || block[257..262] != *b"ustar"
    {
        return Err(InvalidHeader);
    }
    let kind = block[156];
    if !matches!(kind, 0 | b'0'..=b'6') || block[345..500].iter().any(|&b| b != 0) {
        return Err(Unsupported);
    }
    let regular = matches!(kind, 0 | b'0');
    let size = octal(&block[124..136]).ok_or(InvalidHeader)?;
    let name = block[..100].split(|&b| b == 0).next().unwrap_or_default();
    // Tar tools treat a regular file named with a trailing slash as a directory.
    if (!regular && size != 0) || (regular && name.ends_with(b"/")) {
        return Err(InvalidHeader);
    }
    Ok(Header {
        name,
        regular,
        size,
    })
}

/// Parses octal digits after optional spaces, ended by NULs or spaces or by the field's end.
fn octal(field: &[u8]) -> Option<u64> {
    let digits = field.trim_ascii_start();
    let len = digits.iter().take_while(|b| matches!(b, b'0'..=b'7'));
    let (digits, end) = digits.split_at(len.count());
    if digits.is_empty() || end.iter().any(|b| !matches!(b, 0 | b' ')) {
        return None;
    }
    // Header fields have at most 12 digits, so this cannot overflow.
    Some(digits.iter().fold(0, |n, b| n * 8 + u64::from(b - b'0')))
}

#[cfg(test)]
mod tests {
    use super::{TarError::*, *};

    /// Sets a header's checksum to match its other bytes.
    fn seal(mut entry: Vec<u8>) -> Vec<u8> {
        entry[148..156].fill(b' ');
        let sum: u32 = entry[..512].iter().map(|&b| u32::from(b)).sum();
        entry[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        entry
    }

    /// One member: a GNU-style header as in Alpine's archive, then the data and its padding.
    fn entry(name: &str, kind: u8, data: &[u8]) -> Vec<u8> {
        let mut out = vec![0; 512];
        out[..name.len()].copy_from_slice(name.as_bytes());
        out[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        out[156] = kind;
        out[257..265].copy_from_slice(b"ustar  \0");
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(512), 0);
        seal(out)
    }

    /// `entry` with the header bytes at `at` replaced and a valid checksum.
    fn patched(mut entry: Vec<u8>, at: usize, bytes: &[u8]) -> Vec<u8> {
        entry[at..at + bytes.len()].copy_from_slice(bytes);
        seal(entry)
    }

    fn parse(entry: &[u8]) -> Result<Header<'_>, TarError> {
        parse_header(entry.first_chunk().unwrap())
    }

    /// Members whose headers are invalid.
    fn invalid() -> Vec<Vec<u8>> {
        let a = || entry("a", b'0', b"1");
        let mut changed = a();
        changed[0] = b'b'; // The checksum still describes "a".
        let mut cases = vec![changed, patched(a(), 257, b"\0\0\0\0\0")];
        // Non-octal, signed, blank, data after the terminator and GNU base-256 sizes.
        let base256 = b"\x80\0\0\0\0\0\0\0\0\0\0\x01";
        for size in [
            b"00000000008\0",
            b"-0000000001\0",
            b"            ",
            b"1\x0000000000\0\0",
            base256,
        ] {
            cases.push(patched(a(), 124, size));
        }
        cases.push(entry("dir", b'5', b"a directory has no data"));
        // Tar tools treat a regular file named with a trailing slash as a directory.
        cases.extend([b'0', 0].map(|kind| entry("dir/", kind, b"1")));
        cases
    }

    /// Members that use extensions.
    fn unsupported() -> Vec<Vec<u8>> {
        let mut cases: Vec<_> = b"xgLKS7".iter().map(|&k| entry("x", k, b"1")).collect();
        let a = || entry("a", b'0', b"1");
        cases.push(patched(a(), 345, b"prefix"));
        // The reserved span is checked from its first byte to its last.
        cases.extend([345, 499].map(|at| patched(a(), at, b"\x01")));
        cases
    }

    #[test]
    fn plain_headers_give_the_exact_name_kind_and_size() {
        for kind in [0, b'0', b'1', b'2', b'3', b'4', b'5', b'6'] {
            let regular = matches!(kind, 0 | b'0');
            let data: &[u8] = if regular { &[7; 513] } else { b"" };
            let want = Header {
                name: b"./bin/a",
                regular,
                size: data.len() as u64,
            };
            assert_eq!(parse(&entry("./bin/a", kind, data)), Ok(want), "{kind}");
        }
        // The largest octal size cannot overflow.
        let huge = patched(entry("a", b'0', b""), 124, &[b'7'; 12]);
        assert_eq!(parse(&huge).map(|h| h.size), Ok((1 << 36) - 1));
    }

    #[test]
    fn a_full_width_name_is_read_whole() {
        let name = "a".repeat(100);
        let full = patched(entry(&name, b'0', b"1"), 100, b"0000644\0");
        assert_eq!(parse(&full).map(|h| h.name), Ok(name.as_bytes()));
    }

    #[test]
    fn posix_magic_and_padded_sizes_are_accepted() {
        let posix = patched(entry("a", b'0', b"1"), 257, b"ustar\x0000");
        assert_eq!(parse(&posix).map(|h| h.size), Ok(1));
        let padded = patched(entry("a", b'0', b"abc"), 124, b"          3 ");
        assert_eq!(parse(&padded).map(|h| h.size), Ok(3));
    }

    #[test]
    fn invalid_headers_are_refused() {
        for (i, case) in invalid().iter().enumerate() {
            assert_eq!(parse(case), Err(InvalidHeader), "case {i}");
        }
    }

    #[test]
    fn extensions_are_refused() {
        for (i, case) in unsupported().iter().enumerate() {
            assert_eq!(parse(case), Err(Unsupported), "case {i}");
        }
    }
}
