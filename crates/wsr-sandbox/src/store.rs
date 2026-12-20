//! Keeping the prepared guest's files in one directory, named by their SHA-256.

use crate::assets::{BASE_IMAGE_SHA256, KERNEL_SHA256, MAX_KERNEL_BYTES};
use crate::pinned_file::{PinnedFileError, read_pinned_file, sha256_hex};
use std::path::{Path, PathBuf};
use std::{fmt, fs, io, io::Write as _};

/// Most bytes read for the base image. The real one has 1,660,740; its digest is the actual check.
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

/// The guest files [`load_prepared_guest`] returns.
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedGuest {
    /// The kernel, whose SHA-256 is [`KERNEL_SHA256`].
    pub kernel: Vec<u8>,
    /// The base image, whose SHA-256 is [`BASE_IMAGE_SHA256`].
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
