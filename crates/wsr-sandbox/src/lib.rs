//! Component execution placeholder, plus two pure pieces of the planned guest image.
//!
//! Current status: nothing here executes anything, and nothing calls [`append_job_scripts`] or
//! [`guest_init`] yet. `wsr run` still does not execute jobs, and neither is isolation evidence.
//! Accepted design and open choices are recorded in the repository PLAN.md.
//! This placeholder does not establish runtime support or security/compatibility guarantees.

use std::fmt;

/// Most scripts one job may carry (D-036).
pub const MAX_JOB_SCRIPTS: usize = 8;

/// Most script bytes one job may carry in total, excluding the base image: 1 MiB.
pub const MAX_JOB_SCRIPT_BYTES: usize = 1 << 20;

/// SHA-256 of [`guest_init`], in lowercase hexadecimal.
///
/// The file is `tools/guest-smoke/init.c` built with zig 0.17.1. To rebuild it, run this from the
/// repository root, then update this pin and `init_sha` in `tools/guest-smoke/run.sh`:
///
/// ```text
/// zig cc -target aarch64-linux-musl -static -Os -s \
///     -o crates/wsr-sandbox/guest/init-aarch64 tools/guest-smoke/init.c
/// ```
///
/// `tools/guest-smoke/test.sh` repeats that build in two directories with separate caches and
/// compares the bytes. This has been checked on one ARM64 Mac only, not on other hosts.
pub const GUEST_INIT_SHA256: &str =
    "977f1e1d2040b14136185a83923bdf882a9753f49a0a40317c9d66e64c5e3eb6";

/// The planned guest's prebuilt PID 1: a stripped static ARM64 Linux executable.
///
/// It statically links musl and Zig runtime code, whose notices are in `guest/COPYRIGHT-musl` and
/// `guest/COPYRIGHT-zig`. This only returns bytes; a caller that reads the file from elsewhere must
/// check [`GUEST_INIT_SHA256`] itself.
pub fn guest_init() -> &'static [u8] {
    include_bytes!("../guest/init-aarch64")
}

/// A fixed refusal from [`append_job_scripts`]; `Display` gives each variant's meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobScriptsError {
    /// The job has no scripts.
    NoScripts,
    /// The job has more than [`MAX_JOB_SCRIPTS`] scripts.
    TooManyScripts,
    /// The scripts total more than [`MAX_JOB_SCRIPT_BYTES`] bytes.
    TooLarge,
}

impl fmt::Display for JobScriptsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoScripts => "a job needs at least one script",
            Self::TooManyScripts => "a job may have at most 8 scripts",
            Self::TooLarge => "job scripts exceed 1 MiB in total",
        })
    }
}

impl std::error::Error for JobScriptsError {}

/// Appends a cpio `newc` archive holding `scripts` to a prepared initramfs.
///
/// The base is zero-padded to a multiple of 4 bytes and otherwise kept, so Linux unpacks the
/// appended archive after it. Entries `script.1`, `script.2` and so on follow in order as
/// root-owned regular files with mode 0444, one link and zero timestamps, then a padded
/// `TRAILER!!!`. Zero scripts, more than [`MAX_JOB_SCRIPTS`] or more than
/// [`MAX_JOB_SCRIPT_BYTES`] of script text are refused before the image is touched.
///
/// The base must already be a valid initramfs, uncompressed or in a compression the kernel
/// supports; this function does not check that. Calling it twice on one buffer can leave
/// higher-numbered scripts from the first call. It only builds bytes: it executes nothing and
/// proves no isolation.
pub fn append_job_scripts(
    initramfs: &mut Vec<u8>,
    scripts: &[impl AsRef<str>],
) -> Result<(), JobScriptsError> {
    if scripts.is_empty() {
        return Err(JobScriptsError::NoScripts);
    }
    if scripts.len() > MAX_JOB_SCRIPTS {
        return Err(JobScriptsError::TooManyScripts);
    }
    if scripts.iter().map(|s| s.as_ref().len()).sum::<usize>() > MAX_JOB_SCRIPT_BYTES {
        return Err(JobScriptsError::TooLarge);
    }
    pad(initramfs);
    for (i, script) in scripts.iter().enumerate() {
        let name = format!("script.{}", i + 1);
        append_entry(initramfs, &name, 0o100_444, 1, script.as_ref());
    }
    append_entry(initramfs, "TRAILER!!!", 0, 0, "");
    Ok(())
}

fn pad(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

/// One `newc` entry; the fields are `ino`, `mode`, `uid`, `gid`, `nlink`, `mtime`, `filesize`,
/// device and rdev numbers, `namesize` and `check`, each as 8 hex digits.
fn append_entry(out: &mut Vec<u8>, name: &str, mode: u32, nlink: u32, data: &str) {
    // Lengths fit in `u32`: names are fixed and the caller bounds the data at 1 MiB.
    let (size, namesize) = (data.len() as u32, name.len() as u32 + 1);
    #[rustfmt::skip]
    let fields = [0, mode, 0, 0, nlink, 0, size, 0, 0, 0, 0, namesize, 0];
    out.extend_from_slice(b"070701");
    for field in fields {
        out.extend_from_slice(format!("{field:08x}").as_bytes());
    }
    out.extend_from_slice(name.as_bytes());
    out.push(0);
    pad(out);
    out.extend_from_slice(data.as_bytes());
    pad(out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest as _, Sha256};

    #[test]
    fn guest_init_matches_its_pin() {
        let digest = Sha256::digest(guest_init());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, GUEST_INIT_SHA256);
    }

    #[test]
    fn guest_init_is_a_static_arm64_elf_executable() {
        let elf = guest_init();
        // ELF magic, 64-bit class, little-endian data.
        assert_eq!(elf.get(..6), Some(&b"\x7fELF\x02\x01"[..]));
        let half = |at: usize| u16::from_le_bytes(elf[at..at + 2].try_into().unwrap());
        assert_eq!(half(16), 2, "e_type is ET_EXEC");
        assert_eq!(half(18), 183, "e_machine is EM_AARCH64");
        let phoff = u64::from_le_bytes(elf[32..40].try_into().unwrap()) as usize;
        let (phentsize, phnum) = (half(54) as usize, half(56) as usize);
        assert!(phnum > 0, "no program headers");
        for at in (0..phnum).map(|i| phoff + i * phentsize) {
            let p_type = u32::from_le_bytes(elf[at..at + 4].try_into().unwrap());
            assert_ne!(p_type, 3, "PT_INTERP would need a dynamic loader");
        }
    }

    /// Minimal independent newc reader: returns `(name, mode, nlink, data)` per entry before the
    /// trailer, starting at the first multiple of 4 at or after `start`, and checks the trailer
    /// ends the image on a 4-byte boundary.
    fn read_archive(image: &[u8], start: usize) -> Vec<(String, u32, u32, Vec<u8>)> {
        let hex = |at: usize| {
            u32::from_str_radix(std::str::from_utf8(&image[at..at + 8]).unwrap(), 16).unwrap()
        };
        let mut at = start.next_multiple_of(4);
        let mut entries = Vec::new();
        loop {
            assert!(image.len() >= at + 110, "no archive header at {at}");
            assert_eq!(&image[at..at + 6], b"070701");
            let field = |n: usize| hex(at + 6 + 8 * n);
            let (mode, nlink, size, namesize) = (field(1), field(4), field(6), field(11));
            let name_at = at + 110;
            let name = &image[name_at..name_at + namesize as usize - 1];
            assert_eq!(image[name_at + namesize as usize - 1], 0);
            let data_at = (name_at + namesize as usize).next_multiple_of(4);
            let data = image[data_at..data_at + size as usize].to_vec();
            at = (data_at + size as usize).next_multiple_of(4);
            if name == b"TRAILER!!!" {
                assert_eq!(at, image.len());
                return entries;
            }
            entries.push((String::from_utf8(name.to_vec()).unwrap(), mode, nlink, data));
        }
    }

    #[test]
    fn one_script_gives_exact_newc_bytes_and_repeats() {
        #[rustfmt::skip]
        let expected = concat!(
            "BASE!\0\0\0",
            "070701", "00000000", "00008124", "00000000", "00000000", "00000001", "00000000",
            "00000008", "00000000", "00000000", "00000000", "00000000", "00000009", "00000000",
            "script.1\0\0", "echo hi\n",
            "070701", "00000000", "00000000", "00000000", "00000000", "00000000", "00000000",
            "00000000", "00000000", "00000000", "00000000", "00000000", "0000000b", "00000000",
            "TRAILER!!!\0\0\0\0",
        );
        let mut image = b"BASE!".to_vec();
        append_job_scripts(&mut image, &["echo hi\n"]).unwrap();
        assert_eq!(image, expected.as_bytes());
        let mut again = b"BASE!".to_vec();
        append_job_scripts(&mut again, &["echo hi\n"]).unwrap();
        assert_eq!(again, image);
    }

    #[test]
    fn base_is_kept_and_archive_starts_on_a_multiple_of_four() {
        for len in 0..8usize {
            let base: Vec<u8> = (0..len).map(|i| 0xA0 + i as u8).collect();
            let mut image = base.clone();
            append_job_scripts(&mut image, &["x"]).unwrap();
            let start = len.next_multiple_of(4);
            assert_eq!(&image[..len], &base[..], "base length {len}");
            assert!(image.len() >= start, "image shorter than padded base {len}");
            assert!(
                image[len..start].iter().all(|&b| b == 0),
                "padding for {len}"
            );
            let magic = image.get(start..start + 6);
            assert_eq!(magic, Some(&b"070701"[..]), "archive start for {len}");
            assert_eq!(read_archive(&image, len).len(), 1);
        }
    }

    #[test]
    fn several_scripts_read_back_in_order() {
        let scripts = ["a", "echo héllo ✓\n", "", "set -e\nfalse\n", "12345"];
        let mut image = vec![7; 6];
        append_job_scripts(&mut image, &scripts).unwrap();
        let entries = read_archive(&image, 6);
        assert_eq!(entries.len(), scripts.len());
        for (i, ((name, mode, nlink, data), script)) in entries.iter().zip(scripts).enumerate() {
            assert_eq!(name, &format!("script.{}", i + 1));
            assert_eq!((*mode, *nlink), (0o100_444, 1));
            assert_eq!(data, script.as_bytes());
        }
    }

    #[test]
    fn invalid_jobs_are_refused_with_the_base_unchanged() {
        let base = vec![1, 2, 3, 4, 5];
        let cases: [(Vec<String>, JobScriptsError); 4] = [
            (vec![], JobScriptsError::NoScripts),
            (vec!["x".into(); 9], JobScriptsError::TooManyScripts),
            (
                vec!["a".repeat(MAX_JOB_SCRIPT_BYTES + 1)],
                JobScriptsError::TooLarge,
            ),
            (
                vec!["a".repeat(MAX_JOB_SCRIPT_BYTES), "b".into()],
                JobScriptsError::TooLarge,
            ),
        ];
        for (scripts, error) in cases {
            let mut image = base.clone();
            assert_eq!(append_job_scripts(&mut image, &scripts), Err(error));
            assert_eq!(image, base);
        }
    }

    #[test]
    fn eight_scripts_and_exactly_one_mebibyte_pass() {
        let mut image = Vec::new();
        append_job_scripts(&mut image, &["x"; 8]).unwrap();
        assert_eq!(read_archive(&image, 0).len(), 8);

        let big = vec!["a".repeat(MAX_JOB_SCRIPT_BYTES / 2); 2];
        let mut image = vec![9; 3];
        append_job_scripts(&mut image, &big).unwrap();
        let entries = read_archive(&image, 3);
        assert_eq!(entries.len(), 2);
        assert!(
            entries
                .iter()
                .all(|e| e.3.len() == MAX_JOB_SCRIPT_BYTES / 2 && e.3[0] == b'a')
        );
    }
}
