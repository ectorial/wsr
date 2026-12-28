//! Strict in-memory tar parsing for pinned guest archives.

use flate2::bufread::GzDecoder;
use std::fmt;
use std::io::{self, Read, Write};

const BLOCK: u64 = 512;

/// A fixed refusal; it never contains archive contents or names.
///
/// Only `ustar` headers, POSIX or GNU, with plain member types (`0` to `6` and NUL) are accepted.
/// pax (`x`, `g`), GNU long name and link (`L`, `K`), sparse (`S`) and all other types, and a
/// nonempty name prefix, are refused, because ignoring them could select a wrong name or size.
/// So are base-256 sizes, links, directories or devices that claim data, and a regular file whose
/// name ends with `/`, which tar tools treat as a directory.
/// Only [`ubuntu_image_from_tar_gz`](crate::ubuntu_image_from_tar_gz) accepts pax `x` headers, and
/// only those that set nothing but times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TarError {
    /// The stream could not be read.
    Unreadable,
    /// The stream ended before the two zero blocks that end an archive.
    Truncated,
    /// A header has a bad checksum, no `ustar` magic or an unusable size, names a regular file with
    /// a trailing slash, or a single zero block is followed by other data; or an image conversion's
    /// pax records are missing, malformed, followed by nonzero padding or not directly followed by a
    /// member.
    InvalidHeader,
    /// The archive uses a member type, a name prefix or pax records that this reader does not
    /// interpret.
    Unsupported,
    /// A wanted name is a link, directory or device, or a hard link's target in an image conversion
    /// is a symbolic link or directory.
    NotRegularFile,
    /// A wanted name is not in the archive, or a hard link's target in an image conversion is not
    /// an earlier member.
    Missing,
    /// A wanted name, or any name in an image conversion, is in the archive twice.
    Duplicate,
    /// A wanted member is larger than `max_member`.
    MemberTooLarge,
    /// The archive needs more than `max_total` bytes to be read.
    TotalTooLarge,
    /// An image conversion found an unsafe or reserved name; see
    /// [`ubuntu_image_from_tar_gz`](crate::ubuntu_image_from_tar_gz).
    UnsafeName,
}

impl fmt::Display for TarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "the archive could not be read",
            Self::Truncated => "the archive is truncated",
            Self::InvalidHeader => "the archive has an invalid header",
            Self::Unsupported => "the archive uses an unsupported tar feature",
            Self::NotRegularFile => "a wanted member is not a regular file",
            Self::Missing => "a wanted member is missing",
            Self::Duplicate => "a wanted member appears twice",
            Self::MemberTooLarge => "a wanted member is larger than the allowed size",
            Self::TotalTooLarge => "the archive is larger than the allowed size",
            Self::UnsafeName => "a member name is unsafe or reserved",
        })
    }
}

impl std::error::Error for TarError {}

/// Returns the bytes of exactly the regular files `names` from an uncompressed tar stream, in the
/// order requested. Names match exactly, including a leading `./`, and are never used as paths.
/// Names must be distinct; a repeated one is reported as [`TarError::Missing`]. Any failure returns
/// no bytes.
///
/// Each wanted member may have `max_member` bytes. At most `max_total` bytes are read in all, so a
/// decompression bomb stops there. Memory grows with the bytes that arrive, not a claimed size.
///
/// Reading always continues to the end marker, two zero blocks, so later duplicates and truncation
/// are noticed. Anything after the marker is neither read nor checked.
///
/// [`TarError`] lists the tar features that are refused anywhere in the archive, and why.
pub fn read_tar_members<const N: usize>(
    mut reader: impl Read,
    names: [&str; N],
    max_member: u64,
    max_total: u64,
) -> Result<[Vec<u8>; N], TarError> {
    use TarError::*;
    let mut left = max_total;
    // Copies the next `len` bytes to `out`, never reading past the total limit.
    let mut copy = |len: u64, out: &mut dyn Write| {
        left = left.checked_sub(len).ok_or(TotalTooLarge)?;
        match io::copy(&mut (&mut reader).take(len), out) {
            Ok(copied) if copied == len => Ok(()),
            Ok(_) => Err(Truncated),
            Err(_) => Err(Unreadable),
        }
    };
    let mut found = [const { None }; N];
    loop {
        let mut block = [0; 512];
        copy(BLOCK, &mut &mut block[..])?;
        if block == [0; 512] {
            copy(BLOCK, &mut &mut block[..])?;
            if block != [0; 512] {
                return Err(InvalidHeader);
            }
            break;
        }
        let header = parse_header(&block, false)?;
        let padded = header.size.next_multiple_of(BLOCK);
        let Some(wanted) = names.iter().position(|n| n.as_bytes() == header.name) else {
            copy(padded, &mut io::sink())?;
            continue;
        };
        if !header.regular {
            return Err(NotRegularFile);
        }
        if found[wanted].is_some() {
            return Err(Duplicate);
        }
        if header.size > max_member {
            return Err(MemberTooLarge);
        }
        let mut data = Vec::new();
        copy(padded, &mut data)?;
        data.truncate(header.size as usize);
        found[wanted] = Some(data);
    }
    if found.iter().any(Option::is_none) {
        return Err(Missing);
    }
    Ok(found.map(Option::unwrap_or_default))
}

/// [`read_tar_members`] for a gzip-compressed archive held in memory.
///
/// `max_total` limits the uncompressed bytes, including any after the tar end marker. Before members
/// are returned the stream is read to its end, so a truncated trailer or a wrong checksum or length
/// is refused, as [`TarError::Unreadable`] unless another error is found first. Only the first gzip
/// member is read; bytes after it are ignored.
pub fn read_tar_gz_members<const N: usize>(
    gzip: &[u8],
    names: [&str; N],
    max_member: u64,
    max_total: u64,
) -> Result<[Vec<u8>; N], TarError> {
    // gzip's checksum is verified only at the stream's end.
    read_whole_tar(GzDecoder::new(gzip), names, max_member, max_total)
}

/// [`read_tar_members`], but also reads what follows the end marker, to the end of `reader`, within
/// `max_total`.
pub(crate) fn read_whole_tar<const N: usize>(
    reader: impl Read,
    names: [&str; N],
    max_member: u64,
    max_total: u64,
) -> Result<[Vec<u8>; N], TarError> {
    // One byte over the limit tells a longer stream from one that ends there.
    let mut tar = reader.take(max_total.saturating_add(1));
    let members = read_tar_members(&mut tar, names, max_member, max_total)?;
    io::copy(&mut tar, &mut io::sink()).map_err(|_| TarError::Unreadable)?;
    if tar.limit() == 0 {
        return Err(TarError::TotalTooLarge);
    }
    Ok(members)
}

/// What an accepted header says about its member.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Header<'a> {
    /// The name's exact bytes, up to the first NUL.
    pub(crate) name: &'a [u8],
    /// Whether this is a regular file, not a link, directory or device.
    regular: bool,
    /// The claimed data size, without padding; always 0 unless `regular` or a pax header.
    pub(crate) size: u64,
}

/// Parses one member header. A zero block, which ends an archive, is not a header. With `pax`, a
/// pax extended header (`x`) is accepted too; its data is left to the caller.
pub(crate) fn parse_header(block: &[u8; 512], pax: bool) -> Result<Header<'_>, TarError> {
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
    let pax = pax && kind == b'x';
    if !(pax || matches!(kind, 0 | b'0'..=b'6')) || block[345..500].iter().any(|&b| b != 0) {
        return Err(Unsupported);
    }
    let regular = matches!(kind, 0 | b'0');
    let size = octal(&block[124..136]).ok_or(InvalidHeader)?;
    let name = block[..100].split(|&b| b == 0).next().unwrap_or_default();
    // Tar tools treat a regular file named with a trailing slash as a directory.
    if (!regular && !pax && size != 0) || (regular && name.ends_with(b"/")) {
        return Err(InvalidHeader);
    }
    Ok(Header {
        name,
        regular,
        size,
    })
}

/// Parses octal digits after optional spaces, ended by NULs or spaces or by the field's end.
pub(crate) fn octal(field: &[u8]) -> Option<u64> {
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
pub(crate) mod tests {
    use super::{TarError::*, *};
    use flate2::{Compression, write::GzEncoder};

    /// Sets a header's checksum to match its other bytes.
    fn seal(mut entry: Vec<u8>) -> Vec<u8> {
        entry[148..156].fill(b' ');
        let sum: u32 = entry[..512].iter().map(|&b| u32::from(b)).sum();
        entry[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        entry
    }

    /// One member: a GNU-style header as in Alpine's archive, then the data and its padding.
    pub(crate) fn entry(name: &str, kind: u8, data: &[u8]) -> Vec<u8> {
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
    pub(crate) fn patched(mut entry: Vec<u8>, at: usize, bytes: &[u8]) -> Vec<u8> {
        entry[at..at + bytes.len()].copy_from_slice(bytes);
        seal(entry)
    }

    pub(crate) fn archive(entries: &[Vec<u8>]) -> Vec<u8> {
        [entries.concat(), vec![0; 1024]].concat()
    }

    fn read<const N: usize>(tar: &[u8], names: [&str; N]) -> Result<[Vec<u8>; N], TarError> {
        read_tar_members(tar, names, 4096, 1 << 20)
    }

    pub(crate) fn gzip(tar: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(tar).unwrap();
        encoder.finish().unwrap()
    }

    fn read_gz(gzip: &[u8]) -> Result<[Vec<u8>; 1], TarError> {
        read_tar_gz_members(gzip, ["a"], 4096, 1 << 20)
    }

    /// Returns one byte per read.
    struct OneByte<'a>(&'a [u8]);

    impl Read for OneByte<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let len = buf.len().min(1);
            self.0.read(&mut buf[..len])
        }
    }

    fn parse(entry: &[u8]) -> Result<Header<'_>, TarError> {
        parse_header(entry.first_chunk().unwrap(), false)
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
        // The prefix span is checked from its first byte to its last.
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

    #[test]
    fn members_come_back_exactly_in_the_requested_order() {
        let tar = archive(&[
            entry("./", b'5', b""),
            entry("./other", b'0', &[b'o'; 700]),
            entry("./lib/b", b'0', b"b\0\xff"),
            entry("./bin/sh", b'2', b""),
            entry("./bin/a", 0, b"a\n"),
            entry("bin/a", b'0', b"not this one"),
        ]);
        let want = Ok([b"a\n".to_vec(), b"b\0\xff".to_vec()]);
        let names = ["./bin/a", "./lib/b"];
        assert_eq!(read(&tar, names), want);
        let short = read_tar_members(OneByte(&tar), names, 4096, 1 << 20);
        assert_eq!(short, want);
    }

    #[test]
    fn sizes_around_block_padding_keep_the_next_member_aligned() {
        for size in [0, 1, 511, 512, 513] {
            let data = vec![7; size];
            let tar = archive(&[entry("a", b'0', &data), entry("b", b'0', b"next")]);
            assert_eq!(read(&tar, ["a", "b"]), Ok([data, b"next".to_vec()]));
            assert_eq!(read(&tar, ["b"]), Ok([b"next".to_vec()]), "skipped {size}");
        }
    }

    #[test]
    fn a_wanted_member_must_be_one_regular_file() {
        for kind in b'1'..=b'6' {
            let tar = archive(&[entry("a", kind, b"")]);
            assert_eq!(read(&tar, ["a"]), Err(NotRegularFile), "{kind}");
        }
        let a = entry("a", b'0', b"1");
        assert_eq!(
            read(&archive(std::slice::from_ref(&a)), ["a", "b"]),
            Err(Missing)
        );
        assert_eq!(read(&archive(&[a.clone(), a]), ["a"]), Err(Duplicate));
    }

    #[test]
    fn every_truncated_prefix_is_refused() {
        let tar = archive(&[entry("a", b'0', b"1"), entry("b", b'0', b"2")]);
        for len in 0..tar.len() {
            assert_eq!(read(&tar[..len], ["a"]), Err(Truncated), "{len} bytes");
        }
        assert_eq!(read(&tar, ["a"]), Ok([b"1".to_vec()]));
    }

    #[test]
    fn refused_headers_stop_the_reader_even_outside_wanted_members() {
        let mut bad = invalid();
        bad.push([vec![0; 512], entry("a", b'0', b"1")].concat()); // A lone zero block is not the end.
        for (cases, error) in [(bad, InvalidHeader), (unsupported(), Unsupported)] {
            for (i, case) in cases.into_iter().enumerate() {
                let tar = archive(&[entry("b", b'0', b""), case]);
                assert_eq!(read(&tar, ["b"]), Err(error), "case {i}");
            }
        }
    }

    #[test]
    fn both_limits_are_inclusive_and_bound_what_is_read() {
        let tar = archive(&[entry("skip", b'0', &[1; 600]), entry("a", b'0', &[2; 5])]);
        let total = tar.len() as u64;
        let want = Ok([vec![2; 5]]);
        assert_eq!(read_tar_members(&tar[..], ["a"], 5, total), want);
        let over = read_tar_members(&tar[..], ["a"], 4, total);
        assert_eq!(over, Err(MemberTooLarge));
        for limit in 0..total {
            let mut rest = &tar[..];
            let over = read_tar_members(&mut rest, ["a"], 5, limit);
            assert_eq!(over, Err(TotalTooLarge), "limit {limit}");
            assert!((tar.len() - rest.len()) as u64 <= limit, "limit {limit}");
        }
        // The largest octal size is neither trusted nor able to overflow.
        let huge = archive(&[patched(entry("a", b'0', b""), 124, &[b'7'; 12])]);
        assert_eq!(read(&huge, ["a"]), Err(MemberTooLarge));
        assert_eq!(read(&huge, ["b"]), Err(TotalTooLarge));
        let unlimited = read_tar_members(&huge[..], ["a"], u64::MAX, u64::MAX);
        assert_eq!(unlimited, Err(Truncated));
    }

    #[test]
    fn a_truncated_or_corrupted_gzip_stream_is_refused() {
        let whole = gzip(&archive(&[entry("a", b'0', b"1")]));
        assert_eq!(read_gz(&whole), Ok([b"1".to_vec()]));
        for len in 0..whole.len() {
            assert_eq!(read_gz(&whole[..len]), Err(Unreadable), "{len} bytes");
        }
        // The magic, the first block's type (changed), then the checksum and length at the end.
        let trailer = (whole.len() - 8..whole.len()).map(|at| (at, 1));
        for (at, bits) in [(0, 1), (10, 6)].into_iter().chain(trailer) {
            let mut bad = whole.clone();
            bad[at] ^= bits;
            assert_eq!(read_gz(&bad), Err(Unreadable), "byte {at}");
        }
    }

    #[test]
    fn bytes_after_the_first_gzip_member_are_ignored() {
        let tar = archive(&[entry("a", b'0', b"1")]);
        let mut stream = gzip(&tar);
        stream.extend(gzip(&[0; 1]));
        let result = read_tar_gz_members(&stream, ["a"], 1, tar.len() as u64);
        assert_eq!(result, Ok([b"1".to_vec()]));
    }

    #[test]
    fn gzip_limits_are_inclusive_and_cover_bytes_after_the_end_marker() {
        let mut tar = archive(&[entry("a", b'0', b"12345")]);
        tar.extend([0; 700]);
        let (gz, total) = (gzip(&tar), tar.len() as u64);
        let want = Ok([b"12345".to_vec()]);
        for limit in [total, u64::MAX] {
            assert_eq!(read_tar_gz_members(&gz, ["a"], 5, limit), want);
        }
        for limit in 0..total {
            let over = read_tar_gz_members(&gz, ["a"], 5, limit);
            assert_eq!(over, Err(TotalTooLarge), "limit {limit}");
        }
        let over = read_tar_gz_members(&gz, ["a"], 4, total);
        assert_eq!(over, Err(MemberTooLarge));
        let missing = read_tar_gz_members(&gz, ["b"], 5, total);
        assert_eq!(missing, Err(Missing));
    }

    #[test]
    fn a_read_error_is_refused() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("broken"))
            }
        }
        let tar = entry("a", b'0', &[1; 600]);
        for len in [0, 100, 512, 700] {
            let reader = tar[..len].chain(Broken);
            let result = read_tar_members(reader, ["a"], 4096, 1 << 20);
            assert_eq!(result, Err(Unreadable), "after {len} bytes");
        }
    }
}
