//! Building the guest's base image from its pinned Alpine archive.

use crate::pinned_file::sha256_hex;
use crate::{PinnedFileError, TarError, base_image, read_pinned_file, read_tar_gz_members};
use std::{fmt, path::Path};

/// SHA-256 of the image [`base_image_from_archive`] returns, in lowercase hexadecimal.
///
/// It changes with the archive, [`crate::guest_init`] or the layout of [`base_image`].
pub const BASE_IMAGE_SHA256: &str =
    "a164ff3ed8e98fa7faa2241fea9cb000b7b8c7e99660e7389b3e662b73bf034e";

/// `alpine-minirootfs-3.25.1-aarch64.tar.gz`, also pinned in `tools/guest-smoke/run.sh`.
const ARCHIVE_SHA256: &str = "ec3045bc27d4fdb0a6f4405f7f8a71058477832225c03f853f062e949d442964";
const ARCHIVE_BYTES: u64 = 4_048_131;
/// The archive's exact uncompressed size.
const MAX_TAR_BYTES: u64 = 8_949_760;
/// The exact size of `BusyBox`, the larger of the two members.
const MAX_MEMBER_BYTES: u64 = 919_296;

/// A refusal from [`base_image_from_archive`]; it never contains archive contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestAssetError {
    /// The archive file could not be loaded or does not match its pin.
    Archive(PinnedFileError),
    /// The archive could not be decompressed, or its tar stream was refused.
    Tar(TarError),
    /// The image's SHA-256 is not [`BASE_IMAGE_SHA256`].
    ImageMismatch,
}

impl fmt::Display for GuestAssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Archive(error) => error.fmt(f),
            Self::Tar(error) => error.fmt(f),
            Self::ImageMismatch => f.write_str("the base image does not match its pin"),
        }
    }
}

impl std::error::Error for GuestAssetError {}

/// Builds the guest's [`base_image`] from a local copy of the pinned Alpine 3.25.1 ARM64 minirootfs.
///
/// The file must match its pinned SHA-256 and size. It is decompressed in memory within fixed
/// limits, through the gzip checksum at its end, and only `BusyBox` and the musl loader are kept. The
/// image is returned only if its digest is [`BASE_IMAGE_SHA256`]; any failure returns no bytes.
///
/// It downloads, extracts to disk and executes nothing, and proves no isolation.
pub fn base_image_from_archive(path: &Path) -> Result<Vec<u8>, GuestAssetError> {
    let archive =
        read_pinned_file(path, ARCHIVE_SHA256, ARCHIVE_BYTES).map_err(GuestAssetError::Archive)?;
    image_from_gzip(&archive, BASE_IMAGE_SHA256)
}

/// [`base_image_from_archive`] after the archive's own check, for an image with digest `sha256`.
fn image_from_gzip(archive: &[u8], sha256: &str) -> Result<Vec<u8>, GuestAssetError> {
    let names = ["./bin/busybox", "./lib/ld-musl-aarch64.so.1"];
    let [busybox, loader] = read_tar_gz_members(archive, names, MAX_MEMBER_BYTES, MAX_TAR_BYTES)
        .map_err(GuestAssetError::Tar)?;
    let image = base_image(&busybox, &loader);
    if sha256_hex(&image) != sha256 {
        return Err(GuestAssetError::ImageMismatch);
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::{GuestAssetError::*, *};
    use crate::tar::tests::{archive, entry, gzip};

    const BUSYBOX: &str = "./bin/busybox";
    const LOADER: &str = "./lib/ld-musl-aarch64.so.1";
    /// SHA-256 of `base_image(b"busybox", b"loader")`, computed by a separate Python script. Update
    /// it with [`BASE_IMAGE_SHA256`] when the layout or `guest_init` changes.
    const SAMPLE_SHA256: &str = "48f362ebc79ff9d877e67ff28ec4b8a80222a9913eea7357670254046204e885";

    /// A small stand-in for the Alpine archive, uncompressed.
    fn sample() -> Vec<u8> {
        archive(&[
            entry("./bin/", b'5', b""),
            entry(BUSYBOX, b'0', b"busybox"),
            entry(LOADER, b'0', b"loader"),
        ])
    }

    fn build(gzip: &[u8]) -> Result<Vec<u8>, GuestAssetError> {
        image_from_gzip(gzip, SAMPLE_SHA256)
    }

    #[test]
    fn a_small_archive_gives_the_pinned_image() {
        let image = build(&gzip(&sample()));
        assert!(image == Ok(base_image(b"busybox", b"loader")));
    }

    #[test]
    fn another_image_digest_is_refused() {
        let image = image_from_gzip(&gzip(&sample()), BASE_IMAGE_SHA256);
        assert!(image == Err(ImageMismatch));
    }

    #[test]
    fn a_truncated_or_corrupted_archive_is_refused() {
        let whole = gzip(&sample());
        let mut bad_crc = whole.clone();
        bad_crc[whole.len() - 8] ^= 1;
        for bad in [&whole[..whole.len() - 1], &bad_crc] {
            assert!(build(bad) == Err(Tar(TarError::Unreadable)));
        }
    }

    #[test]
    fn the_uncompressed_limit_is_inclusive_and_covers_bytes_after_the_end_marker() {
        let mut tar = sample();
        tar.resize(MAX_TAR_BYTES as usize, 0);
        assert!(build(&gzip(&tar)).is_ok());
        tar.push(0);
        assert!(build(&gzip(&tar)) == Err(Tar(TarError::TotalTooLarge)));
    }

    #[test]
    fn a_missing_or_oversize_member_is_refused() {
        let busybox = entry(BUSYBOX, b'0', b"busybox");
        let loader = entry(LOADER, b'0', b"loader");
        for only in [busybox, loader.clone()] {
            assert!(build(&gzip(&archive(&[only]))) == Err(Tar(TarError::Missing)));
        }
        // At the limit only the image digest differs.
        for (extra, error) in [(0, ImageMismatch), (1, Tar(TarError::MemberTooLarge))] {
            let big = entry(BUSYBOX, b'0', &vec![0; MAX_MEMBER_BYTES as usize + extra]);
            assert!(build(&gzip(&archive(&[big, loader.clone()]))) == Err(error));
        }
    }

    #[test]
    fn a_file_other_than_the_pinned_archive_is_refused() {
        let file = tempfile::NamedTempFile::new().unwrap();
        for (len, error) in [
            (ARCHIVE_BYTES, PinnedFileError::DigestMismatch),
            (ARCHIVE_BYTES + 1, PinnedFileError::TooLarge),
        ] {
            file.as_file().set_len(len).unwrap();
            assert!(base_image_from_archive(file.path()) == Err(Archive(error)));
        }
    }
}
