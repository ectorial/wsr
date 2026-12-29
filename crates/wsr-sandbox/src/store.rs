//! Keeping the prepared guest's files in one directory, named by their SHA-256.

use crate::assets::{
    BASE_IMAGE_SHA256, KERNEL_SHA256, MAX_KERNEL_BYTES, UBUNTU_ARCHIVE_BYTES, UBUNTU_IMAGE_BYTES,
    UBUNTU_IMAGE_SHA256,
};
use crate::pinned_file::{PinnedFileError, read_pinned_file, sha256_hex};
use anyhow::Context as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fmt, fs, io, io::Write as _};

/// Most bytes read for the base image. The real one has 1,661,388; its digest is the actual check.
const MAX_BASE_IMAGE_BYTES: u64 = 2 << 20;

/// Writes `bytes` to `dir` as `sha256-<hex>`, named by their own SHA-256.
///
/// They go to a temporary file in `dir`, which is synced and then renamed over the final name, so
/// on Unix that name never shows a partial file and concurrent stores of the same bytes succeed.
/// An existing file is always replaced, which also repairs a damaged one, and so is a symbolic
/// link, without following it. A directory there is kept and is an error. Errors remove the
/// temporary file if possible; a killed process may leave one, named `.tmp*`, which nothing reads
/// or removes.
///
/// Missing directories are created, on Unix with mode at most 0700 and files at most 0600 (the
/// umask only removes bits); an existing directory keeps its mode and may be a link. The directory
/// itself is not synced, so a power loss may lose the new name. Nothing here stops the same user
/// from changing a file later: whoever loads it must check its digest with
/// [`crate::read_pinned_file`].
pub fn store_guest_asset(dir: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(dir)?;
    // Created with mode 0600 on Unix, and removed when dropped.
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(asset_path(dir, &sha256_hex(bytes)))?;
    Ok(())
}

/// The guest files [`load_prepared_guest`], [`ensure_guest`] and [`ensure_ubuntu_guest`] return.
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedGuest {
    /// The kernel, whose SHA-256 is [`KERNEL_SHA256`].
    pub kernel: Vec<u8>,
    /// The base image, whose SHA-256 is [`BASE_IMAGE_SHA256`], or [`UBUNTU_IMAGE_SHA256`] from
    /// [`ensure_ubuntu_guest`].
    pub base_image: Vec<u8>,
}

/// A refusal from [`load_prepared_guest`]; it never contains file contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreparedGuestError {
    /// A file is absent: the guest was never prepared, or only partly.
    NotPrepared,
    /// Something is at the kernel's path, but it is damaged or unreadable.
    Kernel(PinnedFileError),
    /// Something is at the base image's path, but it is damaged or unreadable.
    BaseImage(PinnedFileError),
}

impl fmt::Display for PreparedGuestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPrepared => f.write_str("the guest has not been prepared"),
            Self::Kernel(error) => write!(f, "the prepared kernel is unusable: {error}"),
            Self::BaseImage(error) => write!(f, "the prepared base image is unusable: {error}"),
        }
    }
}

impl std::error::Error for PreparedGuestError {}

/// Loads the kernel and base image that [`store_guest_asset`] put in `dir`, only if both match their
/// pins, through [`read_pinned_file`].
///
/// The kernel is checked first, and the first problem is returned. A symbolic link or a directory
/// at a file's path is refused, not treated as absent. This never prepares or downloads anything,
/// and a match is not isolation evidence.
pub fn load_prepared_guest(dir: &Path) -> Result<PreparedGuest, PreparedGuestError> {
    load(dir, KERNEL_SHA256, BASE_IMAGE_SHA256)
}

/// [`load_prepared_guest`] for a kernel and base image with the given digests.
fn load(dir: &Path, kernel: &str, image: &str) -> Result<PreparedGuest, PreparedGuestError> {
    let read = |sha256, max_bytes, unusable: fn(PinnedFileError) -> PreparedGuestError| {
        read_pinned_file(&asset_path(dir, sha256), sha256, max_bytes).map_err(|error| match error {
            PinnedFileError::Missing => PreparedGuestError::NotPrepared,
            error => unusable(error),
        })
    };
    Ok(PreparedGuest {
        kernel: read(kernel, MAX_KERNEL_BYTES, PreparedGuestError::Kernel)?,
        base_image: read(image, MAX_BASE_IMAGE_BYTES, PreparedGuestError::BaseImage)?,
    })
}

/// Where a file with this digest is kept.
fn asset_path(dir: &Path, sha256: &str) -> PathBuf {
    dir.join(format!("sha256-{sha256}"))
}

const KATA_URL: &str = "https://github.com/kata-containers/kata-containers/releases/download/4.4.0/kata-static-substrate-4.4.0-arm64.tar.zst";
const UBUNTU_URL: &str = "https://cdimage.ubuntu.com/ubuntu-base/releases/24.04.5/release/ubuntu-base-24.04.5-base-arm64.tar.gz";
const ALPINE_URL: &str = "https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/aarch64/alpine-minirootfs-3.25.1-aarch64.tar.gz";

/// Loads the pinned ARM64 guest, downloading only missing assets via system curl.
/// Each archive and its result are checked before publication. Damaged files are refused.
/// A retry after a partial setup can reuse each successfully stored file offline.
pub fn ensure_guest(dir: &Path) -> anyhow::Result<PreparedGuest> {
    let kernel = ensure_kernel(dir, curl(KATA_URL))?;
    let base_image = ensure_base_image(dir, curl(ALPINE_URL))?;
    Ok(PreparedGuest { kernel, base_image })
}

/// [`ensure_guest`] with the Ubuntu Base 24.04.5 image (D-038) instead of the Alpine one: the kernel
/// first, then [`ensure_ubuntu_image`]. `wsr run` calls this.
pub fn ensure_ubuntu_guest(dir: &Path) -> anyhow::Result<PreparedGuest> {
    let kernel = ensure_kernel(dir, curl(KATA_URL))?;
    let base_image = ensure_ubuntu_image(dir)?;
    Ok(PreparedGuest { kernel, base_image })
}

/// The kernel, fetched with `transfer` if it is missing.
fn ensure_kernel(dir: &Path, transfer: Command) -> anyhow::Result<Vec<u8>> {
    ensure_asset(dir, KERNEL_SHA256, MAX_KERNEL_BYTES, || {
        let archive = download(transfer, KATA_URL, crate::assets::KATA_BYTES)?;
        Ok(crate::kernel_from_archive(archive.path())?)
    })
    .context("could not prepare the Kata 4.4.0 kernel")
}

/// The base image, fetched with `transfer` if it is missing.
fn ensure_base_image(dir: &Path, transfer: Command) -> anyhow::Result<Vec<u8>> {
    ensure_asset(dir, BASE_IMAGE_SHA256, MAX_BASE_IMAGE_BYTES, || {
        let archive = download(transfer, ALPINE_URL, crate::assets::ARCHIVE_BYTES)?;
        Ok(crate::base_image_from_archive(archive.path())?)
    })
    .context("could not prepare the Alpine 3.25.1 base image")
}

/// The Ubuntu Base 24.04.5 image (D-038), fetched with system curl if it is missing.
/// The archive and the result are checked before publication, and a damaged cached file is refused.
pub fn ensure_ubuntu_image(dir: &Path) -> anyhow::Result<Vec<u8>> {
    ensure_ubuntu_image_with(dir, curl(UBUNTU_URL))
}

/// The Ubuntu image, fetched with `transfer` if it is missing.
fn ensure_ubuntu_image_with(dir: &Path, transfer: Command) -> anyhow::Result<Vec<u8>> {
    ensure_asset(dir, UBUNTU_IMAGE_SHA256, UBUNTU_IMAGE_BYTES, || {
        let archive = download(transfer, UBUNTU_URL, UBUNTU_ARCHIVE_BYTES)?;
        Ok(crate::ubuntu_image_from_archive(archive.path())?)
    })
    .context("could not prepare the Ubuntu Base 24.04.5 image")
}

fn ensure_asset(
    dir: &Path,
    pin: &str,
    limit: u64,
    fetch: impl FnOnce() -> anyhow::Result<Vec<u8>>,
) -> anyhow::Result<Vec<u8>> {
    let path = asset_path(dir, pin);
    match read_pinned_file(&path, pin, limit) {
        Ok(bytes) => return Ok(bytes),
        Err(PinnedFileError::Missing) => {}
        Err(error) => return Err(error.into()),
    }
    let bytes = fetch()?;
    if sha256_hex(&bytes) != pin {
        return Err(PinnedFileError::DigestMismatch.into());
    }
    store_guest_asset(dir, &bytes)?;
    Ok(read_pinned_file(&path, pin, limit)?)
}

/// The only transfer program: system curl with a clean environment and only `https` allowed.
fn curl(url: &str) -> Command {
    let mut command = Command::new("/usr/bin/curl");
    command
        .env_clear()
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--location",
            "--proto",
            "=https",
        ])
        .args([
            "--max-redirs",
            "5",
            "--connect-timeout",
            "15",
            "--max-time",
            "180",
        ])
        .arg(url);
    command
}

/// Runs `transfer`, which should write the archive at `url` to its stdout, and keeps the result only
/// if it has exactly `size` bytes.
fn download(
    mut transfer: Command,
    url: &str,
    size: u64,
) -> anyhow::Result<tempfile::NamedTempFile> {
    use std::io::Read as _;
    use std::process::Stdio;

    let mut archive = tempfile::NamedTempFile::new()?;
    let mut child = transfer
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .context("could not start /usr/bin/curl")?;
    // Close the pipe before waiting, including on disk errors and oversized replies.
    let mut body = child
        .stdout
        .take()
        .expect("piped curl stdout")
        .take(size + 1);
    let copied = io::copy(&mut body, &mut archive);
    drop(body);
    let status = child.wait()?;
    let bytes = copied?;
    anyhow::ensure!(status.success(), "download failed ({status}) from {url}");
    anyhow::ensure!(bytes == size, "unexpected archive size from {url}");
    Ok(archive)
}

#[cfg(test)]
mod tests {
    use super::{PreparedGuestError::*, *};

    /// Digests of `b"kernel"` and `b"image"`, computed by `shasum`.
    const KERNEL: &str = "6923dd1bc0460082c5d55a831908c24a282860b7f1cd6c2b79cf1bc8857c639c";
    const IMAGE: &str = "6105d6cc76af400325e94d588ce511be5bfdbb73b437dc51eca43917d7a43e3d";

    fn names(dir: &Path) -> Vec<String> {
        let entries = fs::read_dir(dir).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// A temporary directory holding both files, and their paths.
    fn prepared() -> (tempfile::TempDir, [PathBuf; 2]) {
        let dir = tempfile::tempdir().unwrap();
        store_guest_asset(dir.path(), b"kernel").unwrap();
        store_guest_asset(dir.path(), b"image").unwrap();
        let paths = [KERNEL, IMAGE].map(|pin| asset_path(dir.path(), pin));
        (dir, paths)
    }

    #[test]
    fn only_missing_assets_are_fetched_and_rechecked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let fetch = || Ok(b"kernel".to_vec());
        assert_eq!(ensure_asset(path, KERNEL, 6, fetch).unwrap(), b"kernel");
        let offline = || panic!("unexpected download");
        assert_eq!(ensure_asset(path, KERNEL, 6, offline).unwrap(), b"kernel");
        fs::write(asset_path(path, KERNEL), b"bad").unwrap();
        assert!(ensure_asset(path, KERNEL, 6, offline).is_err());
        assert_eq!(fs::read(asset_path(path, KERNEL)).unwrap(), b"bad");
    }

    #[test]
    fn a_failed_download_can_be_retried() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        assert!(ensure_asset(path, IMAGE, 5, || anyhow::bail!("offline")).is_err());
        assert!(names(path).is_empty());
        assert_eq!(
            ensure_asset(path, IMAGE, 5, || Ok(b"image".to_vec())).unwrap(),
            b"image"
        );
    }

    #[test]
    fn fetched_bytes_that_are_not_the_pin_are_refused_and_store_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let guest = dir.path().join("guest");
        let error = ensure_asset(&guest, IMAGE, 5, || Ok(b"other".to_vec())).unwrap_err();
        assert_eq!(
            error.downcast_ref::<PinnedFileError>(),
            Some(&PinnedFileError::DigestMismatch)
        );
        assert!(!guest.exists());
    }

    /// A stand-in for curl that writes `bytes` zero bytes.
    #[cfg(unix)]
    fn zeros(bytes: u64) -> Command {
        let mut command = Command::new("/usr/bin/head");
        command.args(["-c", &bytes.to_string(), "/dev/zero"]);
        command
    }

    /// Replies of the wrong size, or of the right size with the wrong bytes, store nothing. One
    /// byte too long is the most `download` reads. A longer reply closes the pipe on the writer,
    /// which dies of `SIGPIPE`, so curl would report a failed transfer. The longest reply is 16 MiB
    /// over, far past any pipe buffer, and finite so a regression cannot fill a disk.
    #[test]
    #[cfg(unix)]
    fn a_wrong_sized_or_altered_archive_is_refused_and_stores_nothing() {
        type Ensure = fn(&Path, Command) -> anyhow::Result<Vec<u8>>;
        let assets: [(Ensure, &str, &str, u64); 3] = [
            (
                ensure_kernel,
                "Kata 4.4.0 kernel",
                KATA_URL,
                crate::assets::KATA_BYTES,
            ),
            (
                ensure_base_image,
                "Alpine 3.25.1 base image",
                ALPINE_URL,
                crate::assets::ARCHIVE_BYTES,
            ),
            (
                ensure_ubuntu_image_with,
                "Ubuntu Base 24.04.5 image",
                UBUNTU_URL,
                UBUNTU_ARCHIVE_BYTES,
            ),
        ];
        for (ensure, name, url, size) in assets {
            let size_error = format!("unexpected archive size from {url}");
            let cases = [
                (size - 1, size_error.clone()),
                (size + 1, size_error),
                (size, "the file does not match its pin".to_owned()),
                (
                    size + (16 << 20),
                    format!("download failed (signal: 13 (SIGPIPE)) from {url}"),
                ),
            ];
            for (bytes, error) in cases {
                let dir = tempfile::tempdir().unwrap();
                let guest = dir.path().join("guest");
                let result = ensure(&guest, zeros(bytes)).unwrap_err();
                assert_eq!(
                    format!("{result:#}"),
                    format!("could not prepare the {name}: {error}")
                );
                assert!(!guest.exists(), "{name}, {bytes} bytes");
            }
        }
    }

    /// A stand-in for curl that creates `marker`, so a test can see that it ran.
    #[cfg(unix)]
    fn marking(marker: &Path) -> Command {
        let mut command = Command::new("/usr/bin/touch");
        command.arg(marker);
        command
    }

    #[test]
    #[cfg(unix)]
    fn a_damaged_or_oversize_cached_ubuntu_image_is_refused_untouched_and_never_fetched() {
        let cases = [
            (7, "the file does not match its pin"),
            (
                UBUNTU_IMAGE_BYTES + 1,
                "the file is larger than the allowed size",
            ),
        ];
        for (len, error) in cases {
            let (dir, scratch) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let marker = scratch.path().join("curl-ran");
            let path = asset_path(dir.path(), UBUNTU_IMAGE_SHA256);
            fs::File::create(&path).unwrap().set_len(len).unwrap();
            let result = ensure_ubuntu_image_with(dir.path(), marking(&marker)).unwrap_err();
            let message = format!("could not prepare the Ubuntu Base 24.04.5 image: {error}");
            assert_eq!(format!("{result:#}"), message, "{len} bytes");
            assert!(!marker.exists(), "{len} bytes: the transfer started");
            assert_eq!(fs::metadata(&path).unwrap().len(), len);
            assert_eq!(names(dir.path()), [format!("sha256-{UBUNTU_IMAGE_SHA256}")]);
        }
    }

    /// Downloads about 30 MB from cdimage.ubuntu.com through `/usr/bin/curl`, and hashes about
    /// 100 MB; run it in release mode. Expected values are literals, not the crate's constants.
    #[test]
    #[cfg(unix)]
    #[ignore = "downloads the real 29,936,675-byte Ubuntu Base archive over the network"]
    fn the_real_ubuntu_image_is_fetched_once_and_then_reused_offline() {
        let pin = "09434e87590424f98cab8177e69e5ea0e4692507e590a448dff1430831531561";
        let (dir, scratch) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let marker = scratch.path().join("curl-ran");
        let log = scratch.path().join("curl-log");
        // Logs each start with its arguments, then runs the real curl with its cleared environment.
        let real = curl(UBUNTU_URL);
        let mut wrapper = Command::new("/bin/sh");
        wrapper
            .env_clear()
            .args([
                "-c",
                "log=$1; shift; printf '%s\\n' \"$*\" >> \"$log\"; exec \"$@\"",
                "sh",
            ])
            .arg(&log)
            .arg(real.get_program())
            .args(real.get_args());
        let image = ensure_ubuntu_image_with(dir.path(), wrapper).unwrap();
        assert_eq!(
            (image.len(), sha256_hex(&image).as_str()),
            (101_299_064, pin)
        );
        let log = fs::read_to_string(&log).unwrap();
        let url = "https://cdimage.ubuntu.com/ubuntu-base/releases/24.04.5/release/ubuntu-base-24.04.5-base-arm64.tar.gz";
        assert!(
            log.lines().count() == 1 && log.trim_end().ends_with(url),
            "{log}"
        );
        assert_eq!(names(dir.path()), [format!("sha256-{pin}")]);
        let again = ensure_ubuntu_image_with(dir.path(), marking(&marker)).unwrap();
        assert!(
            again == image && !marker.exists(),
            "the second call used the network"
        );
        assert!(ensure_ubuntu_image(dir.path()).unwrap() == image);
        let path = dir.path().join(format!("sha256-{pin}"));
        let mut damaged = image;
        damaged[0] ^= 1;
        fs::write(&path, &damaged).unwrap();
        let error = ensure_ubuntu_image_with(dir.path(), marking(&marker)).unwrap_err();
        assert!(format!("{error:#}").ends_with(": the file does not match its pin"));
        assert!(!marker.exists() && fs::read(&path).unwrap() == damaged);
    }

    #[test]
    fn a_prepared_guest_loads_exactly() {
        let (dir, _) = prepared();
        let guest = load(dir.path(), KERNEL, IMAGE).ok().unwrap();
        assert_eq!(guest.kernel, b"kernel");
        assert_eq!(guest.base_image, b"image");
        // The public function wants the real files.
        assert!(load_prepared_guest(dir.path()) == Err(NotPrepared));
        fs::write(asset_path(dir.path(), KERNEL_SHA256), b"kernel").unwrap();
        let mismatch = Err(Kernel(PinnedFileError::DigestMismatch));
        assert!(load_prepared_guest(dir.path()) == mismatch);
    }

    #[test]
    fn an_absent_file_or_directory_means_not_prepared() {
        for absent in 0..2 {
            let (dir, paths) = prepared();
            fs::remove_file(&paths[absent]).unwrap();
            assert!(load(dir.path(), KERNEL, IMAGE) == Err(NotPrepared));
            assert!(load(&dir.path().join("absent"), KERNEL, IMAGE) == Err(NotPrepared));
        }
    }

    #[test]
    fn a_damaged_file_a_directory_and_a_symlink_are_refused_and_not_called_absent() {
        let errors: [fn(PinnedFileError) -> PreparedGuestError; 2] = [Kernel, BaseImage];
        for (index, error) in errors.into_iter().enumerate() {
            let (dir, paths) = prepared();
            let path = &paths[index];
            let refused = |why| assert!(load(dir.path(), KERNEL, IMAGE) == Err(error(why)));
            fs::write(path, b"damaged").unwrap();
            refused(PinnedFileError::DigestMismatch);
            fs::remove_file(path).unwrap();
            // Even a dangling link is something at the path.
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink("nowhere", path).unwrap();
                refused(PinnedFileError::NotRegularFile);
                fs::remove_file(path).unwrap();
            }
            fs::create_dir(path).unwrap();
            refused(PinnedFileError::NotRegularFile);
        }
    }

    #[test]
    fn stored_files_have_exact_names_and_bytes_even_when_stored_twice() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("new/guest");
        for bytes in [&b"kernel"[..], b"image", b"kernel"] {
            store_guest_asset(&dir, bytes).unwrap();
        }
        let expected = [format!("sha256-{IMAGE}"), format!("sha256-{KERNEL}")];
        assert_eq!(names(&dir), expected);
        assert_eq!(fs::read(asset_path(&dir, KERNEL)).unwrap(), b"kernel");
        assert_eq!(fs::read(asset_path(&dir, IMAGE)).unwrap(), b"image");
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_stores_succeed_and_readers_always_find_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = vec![7; 1 << 20];
        let pin = sha256_hex(&bytes);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..8 {
                        store_guest_asset(dir.path(), &bytes).unwrap();
                        let read = read_pinned_file(&asset_path(dir.path(), &pin), &pin, 1 << 20);
                        assert!(read.is_ok());
                    }
                });
            }
        });
        assert_eq!(names(dir.path()), [format!("sha256-{pin}")]);
    }

    #[test]
    fn a_damaged_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = asset_path(dir.path(), KERNEL);
        fs::write(&path, b"kerneL and more").unwrap();
        store_guest_asset(dir.path(), b"kernel").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"kernel");
    }

    #[test]
    fn a_directory_at_the_final_path_is_an_error_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = asset_path(dir.path(), KERNEL);
        fs::create_dir(&path).unwrap();
        assert!(store_guest_asset(dir.path(), b"kernel").is_err());
        assert!(path.is_dir());
        let left = names(dir.path());
        assert_eq!(left, [format!("sha256-{KERNEL}")], "no temporary file");
    }

    /// Unlike a read-only directory, this also fails for root.
    #[test]
    fn a_directory_that_cannot_be_created_is_an_error() {
        let file = tempfile::NamedTempFile::new().unwrap();
        for dir in [file.path(), &file.path().join("guest")] {
            assert!(store_guest_asset(dir, b"kernel").is_err());
        }
        assert_eq!(fs::read(file.path()).unwrap(), b"");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_at_the_final_path_is_replaced_and_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let (path, target) = (asset_path(dir.path(), KERNEL), dir.path().join("target"));
        fs::write(&target, b"target").unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        store_guest_asset(dir.path(), b"kernel").unwrap();
        assert!(fs::symlink_metadata(&path).unwrap().is_file());
        assert_eq!(fs::read(&path).unwrap(), b"kernel");
        assert_eq!(fs::read(&target).unwrap(), b"target");
    }

    #[cfg(unix)]
    #[test]
    fn new_files_and_directories_are_private_and_an_existing_directory_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let parent = tempfile::tempdir().unwrap();
        fs::set_permissions(parent.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let dir = parent.path().join("new/guest");
        store_guest_asset(&dir, b"kernel").unwrap();
        assert_eq!(mode(&asset_path(&dir, KERNEL)), 0o600);
        assert_eq!([mode(&dir), mode(dir.parent().unwrap())], [0o700; 2]);
        store_guest_asset(parent.path(), b"kernel").unwrap();
        assert_eq!(mode(parent.path()), 0o755);
    }

    /// Runs itself again under a file size limit, which makes a write fail partway, for root too.
    #[cfg(unix)]
    #[test]
    fn a_write_that_fails_partway_leaves_nothing() {
        const DIR: &str = "WSR_TEST_STORE_DIR";
        if let Some(dir) = std::env::var_os(DIR) {
            let error = store_guest_asset(Path::new(&dir), &[7; 1 << 16]).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let script = "trap '' XFSZ; ulimit -f 8; exec \"$0\" --exact \"$1\"";
        let output = std::process::Command::new("sh")
            .args(["-c", script])
            .arg(std::env::current_exe().unwrap())
            .arg("store::tests::a_write_that_fails_partway_leaves_nothing")
            .env(DIR, dir.path())
            // Keeps the child's coverage profile from being cut short by the size limit.
            .env("LLVM_PROFILE_FILE", "/dev/null")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("1 passed"), "{stdout}");
        assert_eq!(names(dir.path()), [""; 0]);
    }
}
