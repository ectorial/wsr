//! Building the guest's base image and reading its kernel from their pinned archives.

use crate::pinned_file::sha256_hex;
use crate::tar::read_whole_tar;
use crate::{
    PinnedFileError, TarError, base_image, read_pinned_file, read_tar_gz_members,
    ubuntu_image_from_tar_gz,
};
use ruzstd::decoding::StreamingDecoder;
use std::{fmt, path::Path};

/// SHA-256 of the image [`base_image_from_archive`] returns, in lowercase hexadecimal.
///
/// It changes with the archive, [`crate::guest_init`] or the layout of [`base_image`].
pub const BASE_IMAGE_SHA256: &str =
    "8b179ac266f3d2a8ada29b28cea2d4cb42237a0740ff274329ce92a8230a6ce9";

/// `alpine-minirootfs-3.25.1-aarch64.tar.gz`, also pinned in `tools/guest-smoke/run.sh`.
const ARCHIVE_SHA256: &str = "ec3045bc27d4fdb0a6f4405f7f8a71058477832225c03f853f062e949d442964";
pub(crate) const ARCHIVE_BYTES: u64 = 4_048_131;
/// The archive's exact uncompressed size.
const MAX_TAR_BYTES: u64 = 8_949_760;
/// The exact size of `BusyBox`, the larger of the two members.
const MAX_MEMBER_BYTES: u64 = 919_296;

/// SHA-256 of the kernel [`kernel_from_archive`] returns, in lowercase hexadecimal.
pub const KERNEL_SHA256: &str = "daa09cde28472ee6afad203a20c94a6ce1c96c9d8dffafdd4c0e87c59262d64a";

/// Kata Containers 4.4.0's ARM64 `kata-static-substrate` archive, also pinned in
/// `tools/guest-smoke/run.sh`.
const KATA_SHA256: &str = "227cb3de0e98da47d5d9b3c48f263aa81e232345e6b1ce56de4dc374cf178e41";
pub(crate) const KATA_BYTES: u64 = 38_348_343;
/// The archive's exact uncompressed size.
const MAX_KATA_TAR_BYTES: u64 = 103_444_480;
/// The window its single zstd frame declares.
const KATA_WINDOW_BYTES: u64 = 4 << 20;
const KERNEL: &str = "./opt/kata/share/kata-containers/vmlinux-6.18.62-211";
/// The kernel's exact size.
pub(crate) const MAX_KERNEL_BYTES: u64 = 18_883_072;

/// SHA-256 of the image [`ubuntu_image_from_archive`] returns, in lowercase hexadecimal.
///
/// It changes with the archive or with [`ubuntu_image_from_tar_gz`]'s output format.
pub const UBUNTU_IMAGE_SHA256: &str =
    "09434e87590424f98cab8177e69e5ea0e4692507e590a448dff1430831531561";
/// The image's exact size.
pub(crate) const UBUNTU_IMAGE_BYTES: u64 = 101_299_064;

/// `ubuntu-base-24.04.5-base-arm64.tar.gz` (D-038).
const UBUNTU_ARCHIVE_SHA256: &str =
    "a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2";
pub(crate) const UBUNTU_ARCHIVE_BYTES: u64 = 29_936_675;
/// The archive's exact uncompressed size.
const UBUNTU_MAX_TAR_BYTES: u64 = 106_741_760;

/// A refusal from [`base_image_from_archive`], [`ubuntu_image_from_archive`] or
/// [`kernel_from_archive`]; it never contains archive contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestAssetError {
    /// The archive file could not be loaded or does not match its pin.
    Archive(PinnedFileError),
    /// The archive could not be decompressed, or its tar stream was refused.
    Tar(TarError),
    /// The image's SHA-256 is not the one pinned for its archive, [`BASE_IMAGE_SHA256`] or
    /// [`UBUNTU_IMAGE_SHA256`].
    ImageMismatch,
    /// The kernel's SHA-256 is not [`KERNEL_SHA256`].
    KernelMismatch,
}

impl fmt::Display for GuestAssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Archive(error) => error.fmt(f),
            Self::Tar(error) => error.fmt(f),
            Self::ImageMismatch => f.write_str("the base image does not match its pin"),
            Self::KernelMismatch => f.write_str("the kernel does not match its pin"),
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

/// Builds the Ubuntu Base 24.04.5 `newc` image (D-038) from a local copy of its pinned ARM64 archive.
///
/// The file must match its pinned SHA-256 and size. It is converted by [`ubuntu_image_from_tar_gz`]
/// within fixed limits and returned only if its digest is [`UBUNTU_IMAGE_SHA256`]; any failure
/// returns no bytes.
///
/// It downloads, extracts to disk and executes nothing, and proves no isolation.
pub fn ubuntu_image_from_archive(path: &Path) -> Result<Vec<u8>, GuestAssetError> {
    let archive = read_pinned_file(path, UBUNTU_ARCHIVE_SHA256, UBUNTU_ARCHIVE_BYTES)
        .map_err(GuestAssetError::Archive)?;
    ubuntu_image_from_gzip(&archive, UBUNTU_IMAGE_SHA256)
}

/// [`ubuntu_image_from_archive`] after the archive's own check, for an image with digest `sha256`.
fn ubuntu_image_from_gzip(archive: &[u8], sha256: &str) -> Result<Vec<u8>, GuestAssetError> {
    let image =
        ubuntu_image_from_tar_gz(archive, UBUNTU_MAX_TAR_BYTES).map_err(GuestAssetError::Tar)?;
    if sha256_hex(&image) != sha256 {
        return Err(GuestAssetError::ImageMismatch);
    }
    Ok(image)
}

/// Returns the guest kernel from a local copy of the pinned Kata Containers 4.4.0 ARM64 archive.
///
/// The file must match its pinned SHA-256 and size. It is decompressed in memory within fixed
/// limits, through the zstd checksum at its end, and only the kernel is kept. The kernel is returned
/// only if its digest is [`KERNEL_SHA256`]; any failure returns no bytes.
///
/// It downloads, extracts to disk and executes nothing, and proves no isolation.
pub fn kernel_from_archive(path: &Path) -> Result<Vec<u8>, GuestAssetError> {
    let archive =
        read_pinned_file(path, KATA_SHA256, KATA_BYTES).map_err(GuestAssetError::Archive)?;
    kernel_from_zstd(&archive, KERNEL_SHA256)
}

/// [`kernel_from_archive`] after the archive's own check, for a kernel with digest `sha256`.
fn kernel_from_zstd(mut archive: &[u8], sha256: &str) -> Result<Vec<u8>, GuestAssetError> {
    const UNREADABLE: GuestAssetError = GuestAssetError::Tar(TarError::Unreadable);
    // `ruzstd` buffers a whole window before it returns any output, and allows 128 MiB by default.
    let mut zstd = StreamingDecoder::new_with_max_window_size(&mut archive, KATA_WINDOW_BYTES)
        .map_err(|_| UNREADABLE)?;
    let [kernel] = read_whole_tar(&mut zstd, [KERNEL], MAX_KERNEL_BYTES, MAX_KATA_TAR_BYTES)
        .map_err(GuestAssetError::Tar)?;
    // `ruzstd` leaves comparing the content checksum, and looking for data after the frame, to the
    // caller. A frame without a checksum is refused too.
    let frame = zstd.into_frame_decoder();
    if frame.get_checksum_from_data() != frame.get_calculated_checksum() || !archive.is_empty() {
        return Err(UNREADABLE);
    }
    if sha256_hex(&kernel) != sha256 {
        return Err(GuestAssetError::KernelMismatch);
    }
    Ok(kernel)
}

#[cfg(test)]
mod tests {
    use super::{GuestAssetError::*, *};
    use crate::tar::tests::{archive, entry, gzip, patched};
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};

    const BUSYBOX: &str = "./bin/busybox";
    const LOADER: &str = "./lib/ld-musl-aarch64.so.1";
    /// SHA-256 of `base_image(b"busybox", b"loader")`, computed by a separate Python script. Update
    /// it with [`BASE_IMAGE_SHA256`] when the layout or `guest_init` changes.
    const SAMPLE_SHA256: &str = "2e7e88477b6d0cc97c4fe97bdaee82c83a3eab1ad6d674383db9743a96236f17";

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

    /// SHA-256 of the image of [`ubuntu_sample`], computed by `shasum` on the bytes written to disk.
    const UBUNTU_SAMPLE_SHA256: &str =
        "269f30520564f707151d702b5abe75ad8be3e2a77bd08385ee141378f947a69a";

    /// A small stand-in for the Ubuntu Base archive, gzip-compressed.
    fn ubuntu_sample() -> Vec<u8> {
        // The Ubuntu converter wants a mode, owner and group on every member.
        let member = |name, kind, mode, data| {
            let fields = format!("{mode:07o}\0{:07o}\0{:07o}\0", 0, 0);
            patched(entry(name, kind, data), 100, fields.as_bytes())
        };
        let dir = member("./etc/", b'5', 0o755, b"");
        gzip(&archive(&[
            dir,
            member("./etc/hostname", b'0', 0o644, b"ubuntu"),
        ]))
    }

    #[test]
    fn a_small_archive_converts_for_its_own_digest_and_not_for_the_ubuntu_pin() {
        let gz = ubuntu_sample();
        let image = ubuntu_image_from_gzip(&gz, UBUNTU_SAMPLE_SHA256).unwrap();
        assert_eq!(Ok(&image), ubuntu_image_from_tar_gz(&gz, 1 << 20).as_ref());
        let pinned = ubuntu_image_from_gzip(&gz, UBUNTU_IMAGE_SHA256);
        assert!(pinned == Err(ImageMismatch));
        let broken = ubuntu_image_from_gzip(&gz[..gz.len() - 1], UBUNTU_SAMPLE_SHA256);
        assert!(broken == Err(Tar(TarError::Unreadable)));
    }

    #[test]
    fn a_file_other_than_the_pinned_ubuntu_archive_is_refused() {
        let file = tempfile::NamedTempFile::new().unwrap();
        for (len, error) in [
            (UBUNTU_ARCHIVE_BYTES, PinnedFileError::DigestMismatch),
            (UBUNTU_ARCHIVE_BYTES + 1, PinnedFileError::TooLarge),
        ] {
            file.as_file().set_len(len).unwrap();
            assert!(ubuntu_image_from_archive(file.path()) == Err(Archive(error)));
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
        for (len, error) in [
            (KATA_BYTES, PinnedFileError::DigestMismatch),
            (KATA_BYTES + 1, PinnedFileError::TooLarge),
        ] {
            file.as_file().set_len(len).unwrap();
            assert!(kernel_from_archive(file.path()) == Err(Archive(error)));
        }
    }

    /// SHA-256 of `b"kernel"`, computed by `shasum`.
    const SAMPLE_KERNEL_SHA256: &str =
        "6923dd1bc0460082c5d55a831908c24a282860b7f1cd6c2b79cf1bc8857c639c";

    /// `tar` as one zstd frame with a content checksum, claiming the Kata archive's 4 MiB window.
    fn zstd(tar: &[u8]) -> Vec<u8> {
        zstd_at(CompressionLevel::Fastest, tar)
    }

    fn zstd_at(level: CompressionLevel, tar: &[u8]) -> Vec<u8> {
        let mut frame = compress_to_vec(tar, level);
        frame[5] = 0x60;
        frame
    }

    fn kernel_tar(data: &[u8]) -> Vec<u8> {
        archive(&[entry("./opt/", b'5', b""), entry(KERNEL, b'0', data)])
    }

    fn kernel(zstd: &[u8]) -> Result<Vec<u8>, GuestAssetError> {
        kernel_from_zstd(zstd, SAMPLE_KERNEL_SHA256)
    }

    #[test]
    fn a_small_zstd_archive_gives_the_pinned_kernel_only() {
        let frame = zstd(&kernel_tar(b"kernel"));
        assert_eq!(kernel(&frame), Ok(b"kernel".to_vec()));
        assert_eq!(kernel(&zstd(&kernel_tar(b"other"))), Err(KernelMismatch));
        let real_pin = kernel_from_zstd(&frame, KERNEL_SHA256);
        assert_eq!(real_pin, Err(KernelMismatch));
    }

    #[test]
    fn a_truncated_corrupted_or_extended_zstd_frame_is_refused() {
        let whole = zstd(&kernel_tar(b"kernel"));
        let refused = Err(Tar(TarError::Unreadable));
        for len in 0..whole.len() {
            assert_eq!(kernel(&whole[..len]), refused, "{len} bytes");
        }
        // The magic, no checksum flag, a 4.5 MiB window, the first block's type (made invalid), then
        // each checksum byte.
        let checksum = (whole.len() - 4..whole.len()).map(|at| (at, 1));
        for (at, bits) in [(0, 1), (4, 4), (5, 1), (6, 2)].into_iter().chain(checksum) {
            let mut bad = whole.clone();
            bad[at] ^= bits;
            assert_eq!(kernel(&bad), refused, "byte {at}");
        }
        // A complete frame that has no checksum to compare.
        let mut unchecked = whole[..whole.len() - 4].to_vec();
        unchecked[4] ^= 4;
        assert_eq!(kernel(&unchecked), refused);
        // Only one frame is decoded, so nothing may follow it.
        for extra in [&b"\0"[..], &whole] {
            assert_eq!(kernel(&[&whole, extra].concat()), refused);
        }
    }

    #[test]
    fn a_zstd_block_whose_sequences_expand_past_128_kib_is_refused() {
        // RUSTSEC-2026-0344: eight raw bytes, then a block that only repeats them `n` times, 65,539
        // bytes each, plus `extra` in both bytes of a 16-bit field, so 0xff adds 65,535.
        let frame = |n: u8, extra: u8| {
            let mut block = vec![0, n, 0x54, 0, 0, 52];
            block.resize(6 + 2 * usize::from(n), extra);
            block.push(1);
            let raw = b"\x28\xb5\x2f\xfd\x00\x60\x40\x00\x00repeated";
            [&raw[..], &[5 | (block.len() as u8) << 3, 0, 0], &block].concat()
        };
        // Within the limit it decodes, and only its tar header is wrong.
        assert_eq!(kernel(&frame(1, 0)), Err(Tar(TarError::InvalidHeader)));
        for bad in [frame(1, 0xff), frame(2, 0)] {
            assert_eq!(kernel(&bad), Err(Tar(TarError::Unreadable)));
        }
    }

    #[test]
    fn the_kernel_tar_limit_is_inclusive_and_covers_bytes_after_the_end_marker() {
        // Compressing this much is slow in debug builds.
        let stored = |tar: &[u8]| zstd_at(CompressionLevel::Uncompressed, tar);
        let mut tar = kernel_tar(b"kernel");
        tar.resize(MAX_KATA_TAR_BYTES as usize, 0);
        assert!(kernel(&stored(&tar)) == Ok(b"kernel".to_vec()));
        tar.push(0);
        assert!(kernel(&stored(&tar)) == Err(Tar(TarError::TotalTooLarge)));
    }

    #[test]
    fn a_missing_or_oversize_kernel_is_refused() {
        let other = zstd(&archive(&[entry("./vmlinux", b'0', b"kernel")]));
        assert_eq!(kernel(&other), Err(Tar(TarError::Missing)));
        // At the limit only the kernel digest differs.
        for (extra, error) in [(0, KernelMismatch), (1, Tar(TarError::MemberTooLarge))] {
            let big = kernel_tar(&vec![0; MAX_KERNEL_BYTES as usize + extra]);
            assert!(kernel(&zstd(&big)) == Err(error));
        }
    }
}
