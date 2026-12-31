//! Component execution placeholder, plus three pure pieces of the planned guest image, a pinned
//! file loader, a tar member reader, also for gzip, two functions that join them: one builds
//! the base image and one returns the guest kernel, and two that store such files on disk and
//! load them back.
//!
//! On Apple silicon Macs, `wsr run` calls [`ensure_ubuntu_guest`] to verify cached guest files
//! and fetch missing assets with system curl, then boots the job with `BootFiles::run_ubuntu_helper`. Isolation remains unproven.
//! Accepted design and open choices are recorded in the repository PLAN.md.
//! This placeholder does not establish runtime support or security/compatibility guarantees.

use std::collections::BTreeMap;
use std::fmt;

mod assets;
pub use assets::{
    BASE_IMAGE_SHA256, GuestAssetError, KERNEL_SHA256, UBUNTU_IMAGE_SHA256,
    base_image_from_archive, kernel_from_archive, ubuntu_image_from_archive,
};
#[cfg(unix)]
mod boot;
#[cfg(unix)]
pub use boot::{BootFiles, HelperOutcome};
mod pinned_file;
pub use pinned_file::{PinnedFileError, read_pinned_file};
mod store;
pub use store::{
    PreparedGuest, PreparedGuestError, ensure_guest, ensure_ubuntu_guest, ensure_ubuntu_image,
    load_prepared_guest, store_guest_asset,
};
mod supervise;
pub use supervise::supervise_helper;
mod tar;
pub use tar::{TarError, read_tar_gz_members, read_tar_members};
mod ubuntu;
pub use ubuntu::ubuntu_image_from_tar_gz;

/// Most scripts one job may carry (D-036).
pub const MAX_JOB_SCRIPTS: usize = 8;

/// Most script and variable bytes one job may carry in total, excluding the base image: 1 MiB.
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
    "327f7781373885061135992fcade74025e1f796aaff9b69f2a644a13c34f7a12";

/// The planned guest's prebuilt PID 1: a stripped static ARM64 Linux executable.
///
/// It statically links musl and Zig runtime code, whose notices are in `guest/COPYRIGHT-musl` and
/// `guest/COPYRIGHT-zig`. This only returns bytes; a caller that reads the file from elsewhere must
/// check [`GUEST_INIT_SHA256`] itself.
pub fn guest_init() -> &'static [u8] {
    include_bytes!("../guest/init-aarch64")
}

/// SHA-256 of [`guest_init_ubuntu`], in lowercase hexadecimal.
///
/// The file is the same `tools/guest-smoke/init.c` built with zig 0.17.1 and `-DWSR_UBUNTU`. To
/// rebuild it, run this from the repository root, then update this pin:
///
/// ```text
/// zig cc -target aarch64-linux-musl -static -Os -s -DWSR_UBUNTU \
///     -o crates/wsr-sandbox/guest/init-ubuntu-aarch64 tools/guest-smoke/init.c
/// ```
///
/// `tools/guest-smoke/test.sh` checks this build as it checks [`GUEST_INIT_SHA256`]'s.
pub const GUEST_INIT_UBUNTU_SHA256: &str =
    "6b956b07cdf050c964f26da126708ae5c69a5edc425b2886c312072083bd6350";

/// The Ubuntu guest's prebuilt PID 1 (D-038), a stripped static ARM64 Linux executable with the
/// same notices as [`guest_init`]. Unlike it, the job runs on a writable root as `runner`, UID and
/// GID 1001, and only the stdout and stderr logs are limited. `wsr run` and the opt-in
/// `tests/vm_boot.rs` boot it. This only returns bytes; a caller that reads the file from elsewhere must
/// check [`GUEST_INIT_UBUNTU_SHA256`] itself.
pub fn guest_init_ubuntu() -> &'static [u8] {
    include_bytes!("../guest/init-ubuntu-aarch64")
}

/// The VM helper `wsr run` stages beside the boot files: `helper/vm.swift`, compiled and ad hoc
/// signed with the virtualization entitlement when built natively on Apple silicon, including by
/// `cargo install`. `None` on other hosts or targets, or when `swiftc` or `codesign` fails.
pub fn vm_helper() -> Option<&'static [u8]> {
    #[cfg(wsr_vm_helper)]
    {
        Some(include_bytes!(concat!(env!("OUT_DIR"), "/vm")))
    }
    #[cfg(not(wsr_vm_helper))]
    {
        None
    }
}

/// Builds the planned guest's base image: one uncompressed cpio `newc` archive, to which
/// [`append_job_scripts`] can append a job.
///
/// It holds, in this order, the root directory, `bin`, `bin/busybox`, `bin/sh` and `bin/sleep`
/// (symbolic links to `/bin/busybox`, as in Alpine), `dev` (where PID 1 mounts devtmpfs), `lib`,
/// `lib/ld-musl-aarch64.so.1` and [`guest_init`] as `init`. All are root-owned with zero
/// timestamps. Directories have mode 0755 and files 0555, since nothing may change them. The root
/// is listed so that its mode does not depend on the kernel's default. The same input always gives
/// the same bytes, whose length is a multiple of 4.
///
/// The inputs are not checked: the caller must verify them first; [`base_image_from_archive`] does
/// so through the archive's digest. This only builds bytes: it executes nothing and proves no
/// isolation.
///
/// # Panics
///
/// If an input is 4 GiB or larger, which a `newc` size field cannot express.
pub fn base_image(busybox: &[u8], musl_loader: &[u8]) -> Vec<u8> {
    const DIR: u32 = 0o040_755;
    const FILE: u32 = 0o100_555;
    const SYMLINK: u32 = 0o120_777;
    let mut out = Vec::new();
    // One link each, directories too: every inode number is 0, so with more links host tools such as
    // bsdtar would take the directories for hard links to each other.
    append_entry(&mut out, ".", DIR, 1, b"");
    append_entry(&mut out, "bin", DIR, 1, b"");
    append_entry(&mut out, "bin/busybox", FILE, 1, busybox);
    append_entry(&mut out, "bin/sh", SYMLINK, 1, b"/bin/busybox");
    append_entry(&mut out, "bin/sleep", SYMLINK, 1, b"/bin/busybox");
    append_entry(&mut out, "dev", DIR, 1, b"");
    append_entry(&mut out, "lib", DIR, 1, b"");
    append_entry(&mut out, "lib/ld-musl-aarch64.so.1", FILE, 1, musl_loader);
    append_entry(&mut out, "init", FILE, 1, guest_init());
    append_entry(&mut out, "TRAILER!!!", 0, 0, b"");
    out
}

/// The shell a step's script runs in, as in GitHub Actions on Linux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepShell {
    /// `shell: sh`: `sh -e {0}`.
    Sh,
    /// No `shell:` declared: `bash -e {0}`, without `pipefail`.
    BashDefault,
    /// `shell: bash` declared: `bash --noprofile --norc -e -o pipefail {0}`.
    Bash,
}

/// A fixed refusal from [`append_job_scripts`]; `Display` gives each variant's meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobScriptsError {
    /// The job has no scripts.
    NoScripts,
    /// The job has more than [`MAX_JOB_SCRIPTS`] scripts.
    TooManyScripts,
    /// The scripts and any variables total more than [`MAX_JOB_SCRIPT_BYTES`] bytes.
    TooLarge,
}

impl fmt::Display for JobScriptsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoScripts => "a job needs at least one script",
            Self::TooManyScripts => "a job may have at most 8 scripts",
            Self::TooLarge => "job scripts and variables exceed 1 MiB in total",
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
    // One past the limit is enough for `append_job` to refuse the job.
    let steps: Vec<_> = scripts
        .iter()
        .take(MAX_JOB_SCRIPTS + 1)
        .map(|s| (StepShell::Sh, s))
        .collect();
    append_job(initramfs, None, &steps, &[])
}

/// Appends an Ubuntu job to a prepared initramfs: [`append_job_scripts`]'s archive, but with
/// [`guest_init_ubuntu`] first as `init`, a root-owned regular file with mode 0555 and one link.
/// The refusals are the same, counting only the user's scripts and variables, and nothing is
/// written for a refused job. A [`StepShell::Sh`] step is staged as in [`append_job_scripts`]. A Bash
/// step's `script.N` is instead one fixed line, `exec /bin/bash` with that shell's flags on
/// `/bash.N`, and `bash.N` (right after it, same mode) holds the exact script.
///
/// `env[i]` sets variables for step `i`; steps past its end have none, and entries past the last step
/// are ignored. Such a step's line runs its shell
/// through `/usr/bin/env`, with each `NAME=value` in single quotes, and an `sh` script moves to `sh.N`.
/// Names and values count towards the byte limit. The caller passes only shell-style names (letters,
/// digits and `_`, not starting with a digit) and no NUL bytes; this does not check that.
/// A `NAME=value` over 131,071 bytes is staged, but Linux refuses to start the step's shell with it.
///
/// The base must be an Ubuntu image from [`ensure_ubuntu_image`], which has no `init`; this does not
/// check that. It only builds bytes; `wsr run` calls it.
pub fn append_ubuntu_job(
    initramfs: &mut Vec<u8>,
    steps: &[(StepShell, impl AsRef<str>)],
    env: &[BTreeMap<String, String>],
) -> Result<(), JobScriptsError> {
    append_job(initramfs, Some(guest_init_ubuntu()), steps, env)
}

/// Validates the job, then appends one archive of `init` (if any), the scripts and the trailer.
fn append_job(
    initramfs: &mut Vec<u8>,
    init: Option<&[u8]>,
    steps: &[(StepShell, impl AsRef<str>)],
    env: &[BTreeMap<String, String>],
) -> Result<(), JobScriptsError> {
    if steps.is_empty() {
        return Err(JobScriptsError::NoScripts);
    }
    if steps.len() > MAX_JOB_SCRIPTS {
        return Err(JobScriptsError::TooManyScripts);
    }
    let used = env.iter().take(steps.len()).flatten();
    let variables = used.map(|(k, v)| k.len() + v.len());
    let scripts = steps.iter().map(|(_, s)| s.as_ref().len());
    if scripts.chain(variables).sum::<usize>() > MAX_JOB_SCRIPT_BYTES {
        return Err(JobScriptsError::TooLarge);
    }
    pad(initramfs);
    if let Some(init) = init {
        append_entry(initramfs, "init", 0o100_555, 1, init);
    }
    for (i, (shell, script)) in steps.iter().enumerate() {
        let (n, script) = (i + 1, script.as_ref().as_bytes());
        let variables = env.get(i).filter(|env| !env.is_empty());
        let (file, shell) = match shell {
            StepShell::Sh if variables.is_none() => {
                append_entry(initramfs, &format!("script.{n}"), 0o100_444, 1, script);
                continue;
            }
            StepShell::Sh => ("sh", "/bin/sh -e"),
            StepShell::BashDefault => ("bash", "/bin/bash -e"),
            StepShell::Bash => ("bash", "/bin/bash --noprofile --norc -e -o pipefail"),
        };
        // PID 1 runs `/bin/sh -e /script.N`. Here `script.N` is one line that execs the step's shell on
        // the exact script. The only user text in it is `env`, single-quoted; `env` sets it, so names
        // that are special to `sh` stay ordinary variables.
        let mut exec = "exec ".to_owned();
        if let Some(variables) = variables {
            exec.push_str("/usr/bin/env ");
            for (name, value) in variables {
                exec.push_str(&format!("'{name}={}' ", value.replace('\'', r"'\''")));
            }
        }
        exec.push_str(&format!("{shell} /{file}.{n}\n"));
        append_entry(
            initramfs,
            &format!("script.{n}"),
            0o100_444,
            1,
            exec.as_bytes(),
        );
        append_entry(initramfs, &format!("{file}.{n}"), 0o100_444, 1, script);
    }
    append_entry(initramfs, "TRAILER!!!", 0, 0, b"");
    Ok(())
}

fn pad(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

/// [`append_newc`] with inode number, owner and group 0.
fn append_entry(out: &mut Vec<u8>, name: &str, mode: u32, nlink: u32, data: &[u8]) {
    append_newc(out, name.as_bytes(), [0, mode, 0, 0, nlink], data);
}

/// One `newc` entry; the fields are `ino`, `mode`, `uid`, `gid` and `nlink` from `ids`, then a zero
/// `mtime`, `filesize`, zero device and rdev numbers, `namesize` and a zero `check`, each as 8 hex
/// digits. `data` is a file's contents, a symbolic link's target or, for a directory, empty.
fn append_newc(out: &mut Vec<u8>, name: &[u8], ids: [u32; 5], data: &[u8]) {
    let size = u32::try_from(data.len()).expect("newc entry data must be under 4 GiB");
    let namesize = name.len() as u32 + 1; // Names are fixed or at most 100 tar bytes.
    let [ino, mode, uid, gid, nlink] = ids;
    #[rustfmt::skip]
    let fields = [ino, mode, uid, gid, nlink, 0, size, 0, 0, 0, 0, namesize, 0];
    out.extend_from_slice(b"070701");
    for field in fields {
        out.extend_from_slice(format!("{field:08x}").as_bytes());
    }
    out.extend_from_slice(name);
    out.push(0);
    pad(out);
    out.extend_from_slice(data);
    pad(out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest as _, Sha256};

    #[test]
    fn guest_init_matches_its_pin() {
        for (init, pin) in [
            (guest_init(), GUEST_INIT_SHA256),
            (guest_init_ubuntu(), GUEST_INIT_UBUNTU_SHA256),
        ] {
            let digest = Sha256::digest(init);
            let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, pin);
        }
    }

    #[test]
    fn guest_init_is_a_static_arm64_elf_executable() {
        for elf in [guest_init(), guest_init_ubuntu()] {
            assert_static_arm64_elf(elf);
        }
    }

    fn assert_static_arm64_elf(elf: &[u8]) {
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
    /// ends the image on a 4-byte boundary and every other field, uid and gid included, is zero.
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
            for n in [0, 2, 3, 5, 7, 8, 9, 10, 12] {
                assert_eq!(field(n), 0, "field {n} of the entry at {at}");
            }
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
    fn base_image_lists_exactly_the_guest_files() {
        let (dir, file, link) = (0o040_755, 0o100_555, 0o120_777);
        #[rustfmt::skip]
        let expected: [(&str, u32, u32, &[u8]); 9] = [
            (".", dir, 1, b""),
            ("bin", dir, 1, b""),
            ("bin/busybox", file, 1, b"\x7fBB\0\xff"),
            ("bin/sh", link, 1, b"/bin/busybox"),
            ("bin/sleep", link, 1, b"/bin/busybox"),
            ("dev", dir, 1, b""),
            ("lib", dir, 1, b""),
            ("lib/ld-musl-aarch64.so.1", file, 1, b"loader"),
            ("init", file, 1, guest_init()),
        ];
        let entries = read_archive(&base_image(b"\x7fBB\0\xff", b"loader"), 0);
        let names: Vec<&str> = entries.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(names, expected.map(|e| e.0));
        for ((name, mode, nlink, data), want) in entries.iter().zip(expected) {
            assert_eq!((*mode, *nlink), (want.1, want.2), "{name}");
            assert!(data == want.3, "contents of {name}");
        }
    }

    #[test]
    fn base_image_has_exact_directory_and_symlink_bytes() {
        #[rustfmt::skip]
        let directory = concat!(
            "070701", "00000000", "000041ed", "00000000", "00000000", "00000001", "00000000",
            "00000000", "00000000", "00000000", "00000000", "00000000", "00000004", "00000000",
            "bin\0\0\0",
        );
        #[rustfmt::skip]
        let symlink = concat!(
            "070701", "00000000", "0000a1ff", "00000000", "00000000", "00000001", "00000000",
            "0000000c", "00000000", "00000000", "00000000", "00000000", "00000007", "00000000",
            "bin/sh\0\0\0\0", "/bin/busybox",
        );
        let image = base_image(b"busybox", b"loader");
        for entry in [directory, symlink] {
            let found = image
                .windows(entry.len())
                .filter(|w| *w == entry.as_bytes());
            assert_eq!(found.count(), 1, "{entry:?}");
        }
    }

    #[test]
    fn base_image_repeats_and_ends_on_a_multiple_of_four() {
        for len in 0..4 {
            let (busybox, loader) = (vec![0xB0; len], vec![0x1D; 3 - len]);
            let image = base_image(&busybox, &loader);
            assert!(image.ends_with(b"TRAILER!!!\0\0\0\0"), "no trailer");
            assert_eq!(image.len() % 4, 0);
            assert!(image == base_image(&busybox, &loader), "not repeatable");
        }
    }

    #[test]
    fn job_scripts_append_to_the_base_image() {
        let base = base_image(b"busybox", b"loader");
        let mut image = base.clone();
        append_job_scripts(&mut image, &["echo one\n", "exit 2\n"]).unwrap();
        assert!(image.starts_with(&base), "base bytes changed");
        assert_eq!(read_archive(&base, 0).len(), 9);
        let scripts = read_archive(&image, base.len());
        let names: Vec<&str> = scripts.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(names, ["script.1", "script.2"]);
        assert_eq!(scripts[1].3, b"exit 2\n");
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
    fn an_ubuntu_job_stages_its_pid_1_then_the_scripts_after_an_unchanged_base() {
        let scripts = ["echo one\n", "exit 2\n"];
        let steps = scripts.map(|script| (StepShell::Sh, script));
        // One base is already a multiple of 4 bytes long, the other is not.
        for base in [vec![7; 8], vec![7; 6]] {
            let mut image = base.clone();
            append_ubuntu_job(&mut image, &steps, &[]).unwrap();
            assert!(image.starts_with(&base), "base bytes changed");
            let entries = read_archive(&image, base.len());
            let names: Vec<&str> = entries.iter().map(|e| e.0.as_str()).collect();
            assert_eq!(names, ["init", "script.1", "script.2"]);
            let (name, mode, nlink, data) = &entries[0];
            assert_eq!((name.as_str(), *mode, *nlink), ("init", 0o100_555, 1));
            assert!(data == guest_init_ubuntu(), "init is not guest_init_ubuntu");
            let digest = Sha256::digest(data);
            let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, GUEST_INIT_UBUNTU_SHA256);
            for ((_, mode, nlink, data), script) in entries[1..].iter().zip(scripts) {
                assert_eq!(
                    (*mode, *nlink, data.as_slice()),
                    (0o100_444, 1, script.as_bytes())
                );
            }
        }
    }

    #[test]
    fn an_ubuntu_job_stages_bash_steps_as_a_fixed_exec_of_their_exact_script() {
        let user = "echo \"$1\" 'x' \\ $((1+1))\nfalse | true";
        let steps = [
            (StepShell::Sh, user),
            (StepShell::BashDefault, user),
            (StepShell::Bash, "echo hi\n"),
            (StepShell::Sh, ""),
        ];
        let mut image = vec![7; 6];
        append_ubuntu_job(&mut image, &steps, &[]).unwrap();
        let entries = read_archive(&image, 6);
        assert!(
            entries[0].3 == guest_init_ubuntu(),
            "init is not guest_init_ubuntu"
        );
        let list: Vec<_> = entries[1..]
            .iter()
            .map(|(name, mode, nlink, data)| {
                (
                    name.as_str(),
                    *mode,
                    *nlink,
                    std::str::from_utf8(data).unwrap(),
                )
            })
            .collect();
        let file = 0o100_444;
        let default = "exec /bin/bash -e /bash.2\n";
        let declared = "exec /bin/bash --noprofile --norc -e -o pipefail /bash.3\n";
        #[rustfmt::skip]
        let expected = [
            ("script.1", file, 1, user),
            ("script.2", file, 1, default),
            ("bash.2", file, 1, user),
            ("script.3", file, 1, declared),
            ("bash.3", file, 1, "echo hi\n"),
            ("script.4", file, 1, ""),
        ];
        assert_eq!(list, expected);
    }

    #[test]
    fn env_is_quoted_into_the_line_that_execs_the_steps_shell() {
        use StepShell::{Bash, BashDefault, Sh};
        let steps = [Sh, Bash, BashDefault, Sh].map(|shell| (shell, "x"));
        let env = |value: &str| BTreeMap::from([("A".to_owned(), value.to_owned())]);
        let mut image = Vec::new();
        append_ubuntu_job(&mut image, &steps, &[env("it's $B\n"), env(""), env("b")]).unwrap();
        let entries = read_archive(&image, 0);
        let list: Vec<_> = entries[1..]
            .iter()
            .map(|(name, _, _, data)| (name.as_str(), std::str::from_utf8(data).unwrap()))
            .collect();
        let sh = "exec /usr/bin/env 'A=it'\\''s $B\n' /bin/sh -e /sh.1\n";
        let bash = "exec /usr/bin/env 'A=' /bin/bash --noprofile --norc -e -o pipefail /bash.2\n";
        let default = "exec /usr/bin/env 'A=b' /bin/bash -e /bash.3\n";
        #[rustfmt::skip]
        let expected = [
            ("script.1", sh), ("sh.1", "x"), ("script.2", bash), ("bash.2", "x"),
            ("script.3", default), ("bash.3", "x"), ("script.4", "x"),
        ];
        assert_eq!(list, expected);

        // The name and value count with the scripts, unless no step uses them, and a refusal leaves
        // the image alone.
        let full = MAX_JOB_SCRIPT_BYTES - 5;
        let mut envs = vec![BTreeMap::new(); 5];
        (envs[0], envs[4]) = (env(&"v".repeat(full)), env("unused"));
        append_ubuntu_job(&mut Vec::new(), &steps, &envs).unwrap();
        let mut image = Vec::new();
        let over = append_ubuntu_job(&mut image, &steps, &[env(&"v".repeat(full + 1))]);
        assert_eq!((over, image), (Err(JobScriptsError::TooLarge), Vec::new()));
    }

    #[test]
    fn bash_steps_count_their_scripts_and_user_bytes_only() {
        for shell in [StepShell::BashDefault, StepShell::Bash] {
            let mut image = Vec::new();
            append_ubuntu_job(&mut image, &[(shell, "x"); 8], &[]).unwrap();
            assert_eq!(read_archive(&image, 0).len(), 1 + 16);

            // Exactly 1 MiB of user text passes, whatever the fixed lines add.
            let big = vec![(shell, "a".repeat(MAX_JOB_SCRIPT_BYTES / 2)); 2];
            append_ubuntu_job(&mut Vec::new(), &big, &[]).unwrap();
            let base = vec![3; 5];
            for (steps, error) in [
                (
                    vec![(shell, "x".to_string()); 9],
                    JobScriptsError::TooManyScripts,
                ),
                (
                    vec![(shell, "a".repeat(MAX_JOB_SCRIPT_BYTES + 1))],
                    JobScriptsError::TooLarge,
                ),
            ] {
                let mut image = base.clone();
                assert_eq!(append_ubuntu_job(&mut image, &steps, &[]), Err(error));
                assert_eq!(image, base);
            }
        }
    }

    #[test]
    fn too_many_scripts_are_refused_before_any_is_read() {
        #[derive(Clone, Copy)]
        struct Unread;
        impl AsRef<str> for Unread {
            fn as_ref(&self) -> &str {
                panic!("read a script of a refused job")
            }
        }
        // Takes no memory itself, but a list with one entry per script could not be allocated.
        let scripts = [Unread; usize::MAX];
        let refused = append_job_scripts(&mut Vec::new(), &scripts);
        assert_eq!(refused, Err(JobScriptsError::TooManyScripts));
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
            for shell in [StepShell::Sh, StepShell::BashDefault, StepShell::Bash] {
                let steps: Vec<_> = scripts.iter().map(|script| (shell, script)).collect();
                assert_eq!(append_ubuntu_job(&mut image, &steps, &[]), Err(error));
                assert_eq!(image, base);
            }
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
