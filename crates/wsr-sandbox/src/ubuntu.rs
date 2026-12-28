//! Converting the Ubuntu Base root archive into a `newc` image.

use crate::append_newc;
use crate::tar::{TarError, octal, parse_header};
use flate2::bufread::GzDecoder;
use std::collections::HashMap;
use std::io::Read;

/// Converts a gzip-compressed tar archive, such as Ubuntu Base 24.04.5's ARM64 root (D-038), into
/// one uncompressed cpio `newc` archive, to which [`crate::append_job_scripts`] can append a job.
///
/// The image holds a root-owned `.` directory with mode 0755, every member in archive order, then a
/// padded `TRAILER!!!`. Names lose a leading `./` and, for directories, a trailing `/`. Members keep
/// their numeric owner, group and mode, setuid, setgid and sticky bits included; timestamps are zero
/// and each has its own nonzero inode number and one link. Symbolic link targets are copied
/// verbatim, never resolved. A hard link instead takes its target's inode number, mode, owner and
/// group; each name of the group carries its link count, and only the first carries the contents,
/// as Linux links later names to the first without truncating it. The same input always gives the
/// same bytes.
///
/// `max_total` limits the uncompressed bytes, as for [`crate::read_tar_gz_members`], whose gzip and
/// header checks apply too; memory grows linearly with `max_total`. A pax extended header (`x`) is
/// accepted directly before a member if its records are well formed, total at most 512 bytes and set
/// only `atime`, `ctime` or `mtime`; their values are ignored. A pax header with no records or with
/// nonzero padding after its records is refused, as readers could disagree about what the padding
/// holds. The other extensions listed in [`TarError`] are refused. Also refused: names that are
/// empty, absolute, `TRAILER!!!`, have an empty, `.` or `..` component, or start with the component
/// `init` or `script.` and digits, which staging adds; names whose parent is not an earlier
/// directory member, such as a symbolic link; repeated names; empty link targets; devices and FIFOs;
/// and hard links whose target is such a name, is not an earlier member or is not a regular file.
/// Any failure returns no bytes.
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
    // Each entry's name, `[ino, mode, uid, gid, nlink]` and data; `nlink` is set at the end.
    let mut entries: Vec<(&[u8], [u32; 5], &[u8])> = vec![(b".", [1, 0o040_755, 0, 0, 0], b"")];
    let mut index = HashMap::<&[u8], usize>::new();
    let mut pax = false; // Whether the previous header was pax, which must precede a member.
    loop {
        let block = next(512)?.first_chunk().ok_or(Truncated)?;
        if *block == [0; 512] {
            if pax || next(512)? != [0; 512] {
                return Err(InvalidHeader);
            }
            break;
        }
        let header = parse_header(block, true)?;
        let (data, padding) =
            next(header.size.next_multiple_of(512))?.split_at(header.size as usize);
        if block[156] == b'x' {
            if pax || padding.iter().any(|&b| b != 0) {
                return Err(InvalidHeader);
            }
            check_pax(data)?;
            pax = true;
            continue;
        }
        pax = false;
        let number = |at: usize| octal(&block[at..at + 8]).map(|n| n as u32); // At most 8 digits.
        let mode = number(100)
            .filter(|&mode| mode <= 0o7777)
            .ok_or(InvalidHeader)?;
        let (uid, gid) = number(108).zip(number(116)).ok_or(InvalidHeader)?;
        let ino = u32::try_from(entries.len() + 1).map_err(|_| TotalTooLarge)?;
        let ids = |kind| [ino, kind | mode, uid, gid, 0];
        let link = block[157..257]
            .split(|&b| b == 0)
            .next()
            .unwrap_or_default();
        let name = safe_name(header.name, block[156] == b'5')?;
        let entry = match block[156] {
            0 | b'0' if data.len() > u32::MAX as usize => return Err(MemberTooLarge),
            0 | b'0' => (name, ids(0o100_000), data),
            b'2' if link.is_empty() => return Err(InvalidHeader),
            b'2' => (name, ids(0o120_000), link),
            b'5' => (name, ids(0o040_000), &[][..]),
            b'1' => match entries[*index.get(safe_name(link, false)?).ok_or(Missing)?] {
                (_, ids, _) if ids[1] & 0o170_000 == 0o100_000 => (name, ids, &[][..]),
                _ => return Err(NotRegularFile),
            },
            _ => return Err(Unsupported),
        };
        let parent = name.iter().rposition(|&b| b == b'/').map(|at| &name[..at]);
        let directory = |p| {
            index
                .get(p)
                .is_some_and(|&i| entries[i].1[1] & 0o170_000 == 0o040_000)
        };
        if name == b"TRAILER!!!" || parent.is_some_and(|p| !directory(p)) {
            return Err(UnsafeName);
        }
        if index.insert(name, entries.len()).is_some() {
            return Err(Duplicate);
        }
        entries.push(entry);
    }
    let mut links = vec![0; entries.len() + 1];
    for (_, [ino, ..], _) in &entries {
        links[*ino as usize] += 1;
    }
    let mut image = Vec::new();
    for (name, [ino, mode, uid, gid, _], data) in entries {
        let nlink = links[ino as usize];
        append_newc(&mut image, name, [ino, mode, uid, gid, nlink], data);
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

/// Checks pax records, each `LENGTH KEY=VALUE` and a newline, where `LENGTH` counts the record's
/// bytes in decimal. There must be at least one, as POSIX requires.
fn check_pax(records: &[u8]) -> Result<(), TarError> {
    use TarError::*;
    if records.len() > 512 {
        return Err(Unsupported);
    }
    if records.is_empty() {
        return Err(InvalidHeader);
    }
    let mut text = std::str::from_utf8(records).map_err(|_| InvalidHeader)?;
    while !text.is_empty() {
        // Plain decimal digits; `parse` alone would also take a leading `+`.
        let len = text.split_once(' ').map(|(len, _)| len);
        let len = len.filter(|l| l.bytes().all(|b| b.is_ascii_digit()));
        let len = len.and_then(|len| len.parse().ok());
        let (record, rest) = len
            .and_then(|len| text.split_at_checked(len))
            .ok_or(InvalidHeader)?;
        let record = record.strip_suffix('\n').and_then(|r| r.split_once(' '));
        let (key, _) = record
            .and_then(|(_, r)| r.split_once('='))
            .ok_or(InvalidHeader)?;
        if !matches!(key, "atime" | "ctime" | "mtime") {
            return Err(Unsupported);
        }
        text = rest;
    }
    Ok(())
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

    fn hard_link(name: &str, target: &str) -> Vec<u8> {
        member(name, b'1', [0o777, 5, 6], b"", target)
    }

    fn pax(records: &str) -> Vec<u8> {
        entry("PaxHeaders/a", b'x', records.as_bytes())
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
    fn members_keep_names_owners_modes_link_targets_and_hard_links() {
        let tar = [
            member("usr/", b'5', [0o2755, 0, 0], b"", ""),
            pax("30 atime=1788826552.516239391\n20 ctime=1788826943\n11 mtime=1\n"),
            member("./usr/su", b'0', [0o4755, 0, 0], b"su", ""),
            member("usr/f", b'0', [0o640, 1000, 1001], b"abc", ""),
            member("usr/abs", b'2', [0o777, 0, 0], b"", "/etc/x"),
            member("./usr/up", b'2', [0o777, 5, 6], b"", "../../x"),
            member("./tmp/", b'5', [0o1777, 0, 0], b"", ""),
            file("script.x"),
            file("usr/init"),
            hard_link("usr/h", "usr/f"),
            hard_link("tmp/h", "./usr/f"),
        ];
        let image = convert(&tar).unwrap();
        assert!(image == convert(&tar).unwrap(), "not repeatable");
        let (dir, reg, sym) = (0o040_000, 0o100_000, 0o120_000);
        let want: [(&str, [u32; 4], &[u8]); 11] = [
            (".", [dir | 0o755, 0, 0, 1], b""),
            ("usr", [dir | 0o2755, 0, 0, 1], b""),
            ("usr/su", [reg | 0o4755, 0, 0, 1], b"su"),
            ("usr/f", [reg | 0o640, 1000, 1001, 3], b"abc"),
            ("usr/abs", [sym | 0o777, 0, 0, 1], b"/etc/x"),
            ("usr/up", [sym | 0o777, 5, 6, 1], b"../../x"),
            ("tmp", [dir | 0o1777, 0, 0, 1], b""),
            ("script.x", [reg | 0o644, 0, 0, 1], b"x"),
            ("usr/init", [reg | 0o644, 0, 0, 1], b"x"),
            ("usr/h", [reg | 0o640, 1000, 1001, 3], b""),
            ("tmp/h", [reg | 0o640, 1000, 1001, 3], b""),
        ];
        let entries = decode(&image);
        let got: Vec<_> = entries
            .iter()
            .map(|(n, i, d)| (&n[..], [i[1], i[2], i[3], i[4]], &d[..]))
            .collect();
        assert_eq!(got, want);
        // One distinct nonzero inode number per member, shared only by the hard-link group.
        let ino = |name: &str| entries.iter().find(|e| e.0 == name).unwrap().1[0];
        assert!(ino("usr/h") == ino("usr/f") && ino("tmp/h") == ino("usr/f"));
        let inos: std::collections::HashSet<_> = entries.iter().map(|e| e.1[0]).collect();
        assert!(!inos.contains(&0));
        assert_eq!(inos.len(), want.len() - 2);
        let fit = format!("512 mtime={}\n", "1".repeat(501));
        assert_eq!(convert(&[pax(&fit), file("a")]), convert(&[file("a")]));
        // Only a pax header's padding is checked, not an ordinary member's.
        let padded = patched(file("a"), 513, b"z");
        assert_eq!(convert(&[padded]), convert(&[file("a")]));
    }

    #[test]
    fn a_hard_link_to_a_hard_link_joins_the_same_inode() {
        let entries =
            decode(&convert(&[file("a"), hard_link("b", "a"), hard_link("c", "b")]).unwrap());
        let ino = entries[1].1[0];
        let want = [("a", &b"x"[..]), ("b", b""), ("c", b"")];
        for ((name, ids, data), (want_name, want_data)) in entries[1..].iter().zip(want) {
            assert_eq!((&name[..], &data[..]), (want_name, want_data));
            assert_eq!(*ids, [ino, 0o100_644, 0, 0, 3], "{name}");
        }
        assert_eq!(entries.len(), 4);
    }

    #[test]
    fn many_hard_links_carry_the_contents_once() {
        let big = vec![7; 64 << 10];
        let mut tar = vec![member("f", b'0', [0o600, 0, 0], &big, "")];
        tar.extend((0..100).map(|i| hard_link(&format!("h{i}"), "f")));
        let tar = archive(&tar);
        let image = ubuntu_image_from_tar_gz(&gzip(&tar), tar.len() as u64).unwrap();
        // Each `newc` header is smaller than the tar header it replaces.
        assert!(image.len() < tar.len(), "{} bytes", image.len());
        let entries = decode(&image);
        assert_eq!((entries.len(), &entries[1].2), (102, &big));
        for (name, ids, data) in &entries[1..] {
            assert_eq!(*ids, [entries[1].1[0], 0o100_600, 0, 0, 101], "{name}");
            assert!(name == "f" || data.is_empty(), "{name}");
        }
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
            (vec![dir("a/"), file("a")], Duplicate),
            (vec![file("f"), dir("a/"), hard_link("a", "f")], Duplicate),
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
    fn devices_fifos_and_extensions_are_refused() {
        // Devices, FIFOs, pax global headers, GNU long names and links, sparse and contiguous files.
        for kind in *b"346gLKS7" {
            let tar = [file("a"), member("b", kind, [0o644, 0, 0], b"", "a")];
            assert_eq!(convert(&tar), Err(Unsupported), "{kind}");
        }
    }

    #[test]
    fn bad_hard_links_and_pax_headers_are_refused() {
        let dir = member("d/", b'5', [0o755, 0, 0], b"", "");
        let symlink = member("s", b'2', [0o777, 0, 0], b"", "a");
        let mut cases = vec![
            (vec![hard_link("h", "a"), file("a")], Missing),
            (vec![file("a"), hard_link("h", "b")], Missing),
            (vec![dir, hard_link("h", "d")], NotRegularFile),
            (
                vec![file("a"), symlink, hard_link("h", "s")],
                NotRegularFile,
            ),
            (vec![file("a"), hard_link("a/h", "a")], UnsafeName),
            (vec![file("a"), hard_link("init", "a")], UnsafeName),
        ];
        for target in ["/a", "d/../a", "", "init", "script.1"] {
            cases.push((vec![file("a"), hard_link("h", target)], UnsafeName));
        }
        let big = format!("513 mtime={}\n", "1".repeat(502));
        #[rustfmt::skip]
        let unsupported = [
            "15 path=/etc/x\n", "16 linkpath=/xy\n", "12 size=100\n", "8 uid=0\n",
            "25 SCHILY.xattr.user.a=b\n", "11 mtime=1\n8 uid=0\n", &big,
        ];
        let malformed = [
            "13 mtime=1\n",
            "10 mtime=1",
            "8 mtime\n",
            "0 \n",
            "x mtime=1\n",
            "",
        ];
        let records = unsupported.map(|r| (r, Unsupported)).into_iter();
        for (records, error) in records.chain(malformed.map(|r| (r, InvalidHeader))) {
            cases.push((vec![pax(records), file("a")], error));
        }
        let time = || pax("11 mtime=1\n");
        // Python's `tarfile` reads a record hidden in the padding after the declared data.
        let hidden = |at, bytes: &[u8]| patched(time(), at, bytes);
        cases.extend([
            (
                vec![hidden(512 + 11, b"14 linkpath=b\n"), file("a")],
                InvalidHeader,
            ),
            (vec![hidden(1023, b"\x01"), file("a")], InvalidHeader),
            (vec![pax("+12 mtime=1\n"), file("a")], InvalidHeader),
            (vec![file("a"), time()], InvalidHeader),
            (vec![time(), time(), file("a")], InvalidHeader),
        ]);
        for (i, (tar, error)) in cases.iter().enumerate() {
            assert_eq!(convert(tar), Err(*error), "case {i}");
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

    /// Python's `tarfile` listing of an archive, read in memory without extracting: per member its
    /// type, mode, owner, group, name, and its contents' SHA-256 or its link target.
    const LIST_TAR: &str = "import hashlib, sys, tarfile
t = tarfile.open(sys.argv[1])
for m in t:
    v = m.linkname
    if m.isfile():
        v = hashlib.sha256(t.extractfile(m).read()).hexdigest()
    print(m.type.decode(), m.mode, m.uid, m.gid, m.name, v, sep='\\t')
";

    #[test]
    #[ignore = "needs WSR_UBUNTU_BASE_ARCHIVE naming the pinned archive, and python3"]
    fn real_ubuntu_base_archive_converts_member_for_member() {
        let sha = crate::pinned_file::sha256_hex;
        let path = std::env::var("WSR_UBUNTU_BASE_ARCHIVE").unwrap();
        let gz = std::fs::read(&path).unwrap();
        assert_eq!(gz.len(), 29_936_675);
        let pin = "a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2";
        assert_eq!(sha(&gz), pin);
        let started = std::time::Instant::now();
        let image = ubuntu_image_from_tar_gz(&gz, 106_741_760).unwrap();
        let elapsed = started.elapsed();
        let digest = "09434e87590424f98cab8177e69e5ea0e4692507e590a448dff1430831531561";
        assert_eq!((image.len(), sha(&image).as_str()), (101_299_064, digest));
        let python = std::process::Command::new("python3")
            .args(["-I", "-c", LIST_TAR, &path])
            .output()
            .unwrap();
        assert!(python.status.success(), "{python:?}");
        let listing = String::from_utf8(python.stdout).unwrap();
        let lines: Vec<Vec<&str>> = listing.lines().map(|l| l.split('\t').collect()).collect();
        let entries = decode(&image);
        let decoded: HashMap<&str, _> = entries
            .iter()
            .map(|(n, i, d)| (n.as_str(), (i, d)))
            .collect();
        assert_eq!(decoded.len(), entries.len(), "repeated names");
        assert_eq!((lines.len(), decoded.len()), (3_413, 3_414), "member count");
        let (root, _) = decoded["."];
        assert_eq!(root[1..], [0o040_755, 0, 0, 1]);
        // A hard link's group is named by its target; any other member's by its own name.
        fn group<'a>(l: &[&'a str]) -> &'a str {
            if l[0] == "1" { l[5] } else { l[4] }
        }
        let mut sizes = HashMap::new();
        for l in &lines {
            *sizes.entry(group(l)).or_insert(0) += 1;
        }
        let (mut inos, mut groups) = (HashMap::new(), HashMap::from([(root[0], ".")]));
        for l in &lines {
            let (name, number) = (l[4], |i: usize| l[i].parse::<u32>().unwrap());
            let (ids, data) = decoded[name];
            // A group's contents come once, with its first name.
            let kind = match l[0] {
                "0" if sha(data) == l[5] => 0o100_000,
                "1" if data.is_empty() => 0o100_000,
                "2" if data == l[5].as_bytes() => 0o120_000,
                "5" if data.is_empty() => 0o040_000,
                other => panic!("{name} has type {other} or wrong data"),
            };
            assert_eq!(
                ids[1..],
                [kind | number(1), number(2), number(3), sizes[group(l)]]
            );
            assert_eq!(*inos.entry(group(l)).or_insert(ids[0]), ids[0], "{name}");
            assert_eq!(
                *groups.entry(ids[0]).or_insert(group(l)),
                group(l),
                "{name}"
            );
        }
        let links = lines.iter().filter(|l| l[0] == "1").count();
        let inodes = groups.len();
        eprintln!(
            "{} members, {links} hard links, {inodes} inodes",
            lines.len()
        );
        eprintln!("{} bytes, SHA-256 {digest}, in {elapsed:?}", image.len());
    }
}
