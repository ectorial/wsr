//! Converting the Ubuntu Base root archive into a `newc` image.

use crate::append_newc;
use crate::tar::{TarError, octal, parse_header};
use flate2::bufread::GzDecoder;
use std::collections::HashMap;
use std::io::Read;

/// Converts a gzip-compressed tar archive into one uncompressed cpio `newc` archive, to which
/// [`crate::append_job_scripts`] can append a job. This is the first part of converting Ubuntu
/// Base 24.04.5's ARM64 root (D-038), which it still refuses: that archive has pax extended headers
/// and hard links, which are refused like every other extension listed in [`TarError`].
///
/// The image holds a root-owned `.` directory with mode 0755, every member in archive order, then a
/// padded `TRAILER!!!`. Names lose a leading `./` and, for directories, a trailing `/`. Members keep
/// their numeric owner, group and mode, setuid, setgid and sticky bits included; timestamps are zero
/// and each has its own nonzero inode number and one link. Symbolic link targets are copied
/// verbatim, never resolved. The same input always gives the same bytes.
///
/// `max_total` limits the uncompressed bytes, as for [`crate::read_tar_gz_members`], whose gzip and
/// header checks apply too; memory grows linearly with `max_total`. Also refused: names that are
/// empty, absolute, `TRAILER!!!`, have an empty, `.` or `..` component, or start with the component
/// `init` or `script.` and digits, which staging adds; names whose parent is not an earlier directory
/// member, such as a symbolic link; repeated names; empty link targets; and devices and FIFOs. Any
/// failure returns no bytes.
///
/// It downloads, extracts to disk and executes nothing, and proves no isolation.
pub fn ubuntu_image_from_tar_gz(gzip: &[u8], max_total: u64) -> Result<Vec<u8>, TarError> {
    use TarError::*;
    let mut tar = Vec::new();
    let mut gzip = GzDecoder::new(gzip).take(max_total.saturating_add(1));
    gzip.read_to_end(&mut tar).map_err(|_| Unreadable)?;
    if tar.len() as u64 > max_total {
        return Err(TotalTooLarge);
    }
    let mut rest = &tar[..];
    let mut next = |len: u64| -> Result<&[u8], TarError> {
        let len = usize::try_from(len).map_err(|_| Truncated)?;
        let (taken, after) = rest.split_at_checked(len).ok_or(Truncated)?;
        rest = after;
        Ok(taken)
    };
    let mut image = Vec::new();
    append_newc(&mut image, b".", [1, 0o040_755, 0, 0, 1], b"");
    let mut names = HashMap::new(); // Whether each name is a directory.
    loop {
        let block = next(512)?.first_chunk().ok_or(Truncated)?;
        if *block == [0; 512] {
            if next(512)? != [0; 512] {
                return Err(InvalidHeader);
            }
            break;
        }
        let header = parse_header(block)?;
        let data = &next(header.size.next_multiple_of(512))?[..header.size as usize];
        let number = |at: usize| octal(&block[at..at + 8]).map(|n| n as u32); // At most 8 digits.
        let mode = number(100)
            .filter(|&mode| mode <= 0o7777)
            .ok_or(InvalidHeader)?;
        let (uid, gid) = number(108).zip(number(116)).ok_or(InvalidHeader)?;
        let link = block[157..257]
            .split(|&b| b == 0)
            .next()
            .unwrap_or_default();
        let name = safe_name(header.name, block[156] == b'5')?;
        let (kind, data) = match block[156] {
            0 | b'0' if data.len() > u32::MAX as usize => return Err(MemberTooLarge),
            0 | b'0' => (0o100_000, data),
            b'2' if link.is_empty() => return Err(InvalidHeader),
            b'2' => (0o120_000, link),
            b'5' => (0o040_000, &[][..]),
            _ => return Err(Unsupported),
        };
        let parent = name.iter().rposition(|&b| b == b'/').map(|at| &name[..at]);
        if name == b"TRAILER!!!" || parent.is_some_and(|p| names.get(p) != Some(&true)) {
            return Err(UnsafeName);
        }
        if names.insert(name, kind == 0o040_000).is_some() {
            return Err(Duplicate);
        }
        let ino = u32::try_from(names.len() + 1).map_err(|_| TotalTooLarge)?;
        append_newc(&mut image, name, [ino, kind | mode, uid, gid, 1], data);
    }
    append_newc(&mut image, b"TRAILER!!!", [0; 5], b"");
    Ok(image)
}

/// `name` without a leading `./` or, for a directory, a trailing `/`, unless unsafe or reserved.
fn safe_name(name: &[u8], directory: bool) -> Result<&[u8], TarError> {
    let name = name.strip_prefix(b"./").unwrap_or(name);
    let name = name
        .strip_suffix(b"/")
        .filter(|_| directory)
        .unwrap_or(name);
    let parts = || name.split(|&b| b == b'/');
    let first = parts().next().unwrap_or_default();
    let script = first.strip_prefix(b"script.");
    let script = script.is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit));
    if first == b"init" || script || parts().any(|p| matches!(p, b"" | b"." | b"..")) {
        return Err(TarError::UnsafeName);
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tar::tests::{archive, entry, gzip, patched};
    use TarError::*;

    /// A member with mode, owner and group `ids` and link target `link`.
    fn member(name: &str, kind: u8, ids: [u32; 3], data: &[u8], link: &str) -> Vec<u8> {
        let fields = format!("{:07o}\0{:07o}\0{:07o}\0", ids[0], ids[1], ids[2]);
        let member = patched(entry(name, kind, data), 100, fields.as_bytes());
        patched(member, 157, link.as_bytes())
    }

    fn file(name: &str) -> Vec<u8> {
        member(name, b'0', [0o644, 0, 0], b"x", "")
    }

    fn convert(entries: &[Vec<u8>]) -> Result<Vec<u8>, TarError> {
        ubuntu_image_from_tar_gz(&gzip(&archive(entries)), 1 << 20)
    }

    /// Independent `newc` reader: each entry's name, `[ino, mode, uid, gid, nlink]` and data before
    /// the trailer, which must end the image. Every other field must be zero.
    fn decode(image: &[u8]) -> Vec<(String, [u32; 5], Vec<u8>)> {
        let hex = |at: usize| {
            u32::from_str_radix(std::str::from_utf8(&image[at..at + 8]).unwrap(), 16).unwrap()
        };
        let (mut at, mut entries) = (0, Vec::new());
        loop {
            assert_eq!(&image[at..at + 6], b"070701", "magic at {at}");
            let field = |n: usize| hex(at + 6 + 8 * n);
            for n in [5, 7, 8, 9, 10, 12] {
                assert_eq!(field(n), 0, "field {n} at {at}");
            }
            let (size, namesize) = (field(6) as usize, field(11) as usize);
            let name = &image[at + 110..at + 109 + namesize];
            assert_eq!(image[at + 109 + namesize], 0);
            let data_at = (at + 110 + namesize).next_multiple_of(4);
            let data = image[data_at..data_at + size].to_vec();
            let ids = [0, 1, 2, 3, 4].map(field);
            at = (data_at + size).next_multiple_of(4);
            if name == b"TRAILER!!!" {
                assert_eq!(at, image.len());
                return entries;
            }
            entries.push((String::from_utf8(name.to_vec()).unwrap(), ids, data));
        }
    }

    #[test]
    fn members_keep_names_owners_modes_and_link_targets() {
        let tar = [
            member("usr/", b'5', [0o2755, 0, 0], b"", ""),
            member("./usr/su", b'0', [0o4755, 0, 0], b"su", ""),
            member("usr/f", b'0', [0o640, 1000, 1001], b"abc", ""),
            member("usr/abs", b'2', [0o777, 0, 0], b"", "/etc/x"),
            member("./usr/up", b'2', [0o777, 5, 6], b"", "../../x"),
            member("./tmp/", b'5', [0o1777, 0, 0], b"", ""),
            file("script.x"),
            file("usr/init"),
        ];
        let image = convert(&tar).unwrap();
        assert!(image == convert(&tar).unwrap(), "not repeatable");
        let (dir, reg, sym) = (0o040_000, 0o100_000, 0o120_000);
        let want: [(&str, [u32; 4], &[u8]); 9] = [
            (".", [dir | 0o755, 0, 0, 1], b""),
            ("usr", [dir | 0o2755, 0, 0, 1], b""),
            ("usr/su", [reg | 0o4755, 0, 0, 1], b"su"),
            ("usr/f", [reg | 0o640, 1000, 1001, 1], b"abc"),
            ("usr/abs", [sym | 0o777, 0, 0, 1], b"/etc/x"),
            ("usr/up", [sym | 0o777, 5, 6, 1], b"../../x"),
            ("tmp", [dir | 0o1777, 0, 0, 1], b""),
            ("script.x", [reg | 0o644, 0, 0, 1], b"x"),
            ("usr/init", [reg | 0o644, 0, 0, 1], b"x"),
        ];
        let entries = decode(&image);
        let got: Vec<_> = entries
            .iter()
            .map(|(n, i, d)| (&n[..], [i[1], i[2], i[3], i[4]], &d[..]))
            .collect();
        assert_eq!(got, want);
        // One distinct nonzero inode number per member.
        let inos: std::collections::HashSet<_> = entries.iter().map(|e| e.1[0]).collect();
        assert!(!inos.contains(&0));
        assert_eq!(inos.len(), want.len());
    }

    #[test]
    fn unsafe_or_repeated_names_and_bad_modes_are_refused() {
        let names = [
            "/a", "a/../b", "..", "", "a//b", "a/./b", "./init", "init/x", "script.1",
        ];
        let mut cases: Vec<_> = names.map(|n| (vec![file(n)], UnsafeName)).into();
        let dir = |name| member(name, b'5', [0o755, 0, 0], b"", "");
        let link = |name, target| member(name, b'2', [0o777, 0, 0], b"", target);
        cases.extend([
            (vec![dir("./")], UnsafeName),
            (vec![link("a/", "b")], UnsafeName),
            (vec![file("TRAILER!!!")], UnsafeName),
            (vec![dir("./TRAILER!!!/")], UnsafeName),
            (vec![link("a", "."), dir("a/init/")], UnsafeName),
            (vec![file("x"), link("a", "."), file("a/x")], UnsafeName),
            (vec![file("a/x"), dir("a/")], UnsafeName),
            (vec![file("a"), file("a/x")], UnsafeName),
            (vec![link("a", "")], InvalidHeader),
            (vec![file("a"), file("./a")], Duplicate),
            (vec![dir("a/"), dir("a")], Duplicate),
            (
                vec![member("a", b'0', [0o10000, 0, 0], b"", "")],
                InvalidHeader,
            ),
        ]);
        for (i, (tar, error)) in cases.iter().enumerate() {
            assert_eq!(convert(tar), Err(*error), "case {i}");
        }
    }

    #[test]
    fn devices_fifos_hard_links_and_extensions_are_refused() {
        // Hard links, devices, FIFOs, pax, GNU long names and links, sparse and contiguous files.
        for kind in *b"1346xgLKS7" {
            let tar = [file("a"), member("b", kind, [0o644, 0, 0], b"", "a")];
            assert_eq!(convert(&tar), Err(Unsupported), "{kind}");
        }
    }

    #[test]
    fn truncation_corruption_and_limits_are_refused() {
        let tar = archive(&[file("a"), file("b")]);
        for len in 0..tar.len() {
            let result = ubuntu_image_from_tar_gz(&gzip(&tar[..len]), 1 << 20);
            assert_eq!(result, Err(Truncated), "{len} bytes");
        }
        let gz = gzip(&tar);
        for len in 0..gz.len() {
            let result = ubuntu_image_from_tar_gz(&gz[..len], 1 << 20);
            assert_eq!(result, Err(Unreadable), "{len} bytes");
        }
        let mut bad = gz.clone();
        *bad.last_mut().unwrap() ^= 1; // The length in the gzip trailer.
        assert_eq!(ubuntu_image_from_tar_gz(&bad, 1 << 20), Err(Unreadable));
        let total = tar.len() as u64;
        assert!(ubuntu_image_from_tar_gz(&gz, total).is_ok());
        assert_eq!(ubuntu_image_from_tar_gz(&gz, total - 1), Err(TotalTooLarge));
        let bomb = gzip(&vec![0; 8 << 20]);
        assert_eq!(ubuntu_image_from_tar_gz(&bomb, 1 << 20), Err(TotalTooLarge));
    }
}
