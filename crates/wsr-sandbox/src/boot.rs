use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use tempfile::TempDir;

/// Private boot paths for one job. Dropping the guard removes the directory and both files
/// on a best-effort basis. A killed process may leave scripts on disk.
pub struct BootFiles(TempDir);

impl BootFiles {
    /// Stage the verified kernel, assembled job image and VM helper without consulting TMPDIR.
    pub fn stage(kernel: &[u8], initramfs: &[u8], helper: &[u8]) -> io::Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("wsr-boot-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        Self::write(dir, kernel, initramfs, helper)
    }

    fn write(dir: TempDir, kernel: &[u8], initramfs: &[u8], helper: &[u8]) -> io::Result<Self> {
        let files = Self(dir);
        for (path, bytes, mode) in [
            (files.kernel(), kernel, 0o600),
            (files.initramfs(), initramfs, 0o600),
            (files.helper(), helper, 0o500),
        ] {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(path)?
                .write_all(bytes)?;
        }
        Ok(files)
    }

    /// Kernel path valid while this guard is held.
    pub fn kernel(&self) -> PathBuf {
        self.0.path().join("kernel")
    }

    /// Job initramfs path valid while this guard is held.
    pub fn initramfs(&self) -> PathBuf {
        self.0.path().join("initramfs")
    }

    /// VM helper path, owner read and execute only, valid while this guard is held.
    pub fn helper(&self) -> PathBuf {
        self.0.path().join("vm")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn private_boot_files_live_only_with_guard() {
        let kernel = b"kernel\0";
        let image = b"base\0script";
        let files = BootFiles::stage(kernel, image, b"vm").unwrap();
        let dir = files.0.path().to_owned();
        assert_eq!(dir.parent(), Some(Path::new("/tmp")));
        assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        for (path, bytes) in [
            (files.kernel(), &kernel[..]),
            (files.initramfs(), &image[..]),
        ] {
            assert_eq!(path.parent(), Some(dir.as_path()));
            assert_eq!(fs::read(&path).unwrap(), bytes);
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        let other = BootFiles::stage(kernel, image, b"vm").unwrap();
        assert_ne!(other.kernel(), files.kernel());
        drop(files);
        assert!(!dir.try_exists().unwrap());
        assert_eq!(fs::read(other.initramfs()).unwrap(), image);
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn staged_helper_is_signed_for_virtualization_and_runs() {
        use std::process::Command;
        let files =
            BootFiles::stage(b"k", b"i", crate::vm_helper().expect("embedded helper")).unwrap();
        let helper = files.helper();
        assert_eq!(helper.parent(), files.kernel().parent());
        assert_eq!(
            helper.metadata().unwrap().permissions().mode() & 0o777,
            0o500
        );
        let codesign = |args: &[&str]| Command::new("codesign").args(args).arg(&helper).output();
        assert!(
            codesign(&["--verify", "--strict"])
                .unwrap()
                .status
                .success()
        );
        let entitlements = codesign(&["-d", "--entitlements", "-", "--xml"]).unwrap();
        let text = String::from_utf8_lossy(&entitlements.stdout);
        assert!(text.contains("com.apple.security.virtualization"), "{text}");
        // Without arguments the helper prints its usage and exits 1 before touching a VM.
        let usage = Command::new(&helper).output().unwrap();
        assert_eq!(usage.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&usage.stderr).starts_with("vm: usage"));
    }

    #[test]
    fn second_file_failure_removes_partial_staging() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().to_owned();
        fs::create_dir(path.join("initramfs")).unwrap();
        let result = BootFiles::write(dir, b"kernel", b"image", b"vm");
        assert_eq!(
            result.err().map(|e| e.kind()),
            Some(io::ErrorKind::AlreadyExists)
        );
        assert!(!path.try_exists().unwrap());
    }
}
