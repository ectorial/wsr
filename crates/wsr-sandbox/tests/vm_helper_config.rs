//! WSR-16, D-036 `boundary`: the VM helper refuses a configuration holding a device besides its serial
//! ports. Each test compiles `helper/vm.swift` without the virtualization entitlement (the linker only
//! ad hoc signs it), so `validate` fails before any VM is created. Apple silicon macOS only, and skipped when
//! `swiftc` does not run.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::fs;
use std::process::Command;

const SOURCE: &str = include_str!("../helper/vm.swift");
const ANCHOR: &str = "config.serialPorts = [console.port, result.port]\n";

/// Whether `swiftc` runs; the macOS shim fails without developer tools. Reports a skip otherwise.
fn swiftc_works() -> bool {
    let works = Command::new("swiftc")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !works {
        eprintln!("skipped: swiftc does not run, so the VM helper cannot be compiled");
    }
    works
}

/// Compiles `source` as build.rs does, without the entitlement, and runs it with readable dummy boot files.
fn run(source: &str) -> (Option<i32>, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let swift = dir.path().join("vm.swift");
    let helper = dir.path().join("vm");
    fs::write(&swift, source).unwrap();
    let built = Command::new("swiftc")
        .args(["-swift-version", "5", "-O", "-module-cache-path"])
        .arg(dir.path().join("swift-cache"))
        .arg("-o")
        .arg(&helper)
        .arg(&swift)
        .status()
        .unwrap();
    assert!(built.success(), "swiftc failed");
    let (kernel, initramfs) = (dir.path().join("kernel"), dir.path().join("initramfs"));
    // Zeros: also a valid raw disk image for the inserted storage device.
    fs::write(&kernel, [0; 4096]).unwrap();
    fs::write(&initramfs, [0; 4096]).unwrap();
    let output = Command::new(&helper)
        .arg(&kernel)
        .arg(&initramfs)
        .arg(dir.path())
        .args(["job", "5", "256"])
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        output.status.code(),
        text(output.stdout),
        text(output.stderr),
    )
}

/// The host's macOS major version, which decides which device lists its framework has.
fn macos_major() -> u32 {
    let output = Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .unwrap();
    let version = String::from_utf8(output.stdout).unwrap();
    version.trim().split('.').next().unwrap().parse().unwrap()
}

/// Adds network, sharing and storage devices, and a console (macOS 13), USB controller (macOS 15) and
/// custom Virtio device (macOS 27) by name where the host has them, so the inserted line compiles with older SDKs too.
#[test]
fn helper_refuses_every_added_device_kind() {
    if !swiftc_works() {
        return;
    }
    assert_eq!(
        SOURCE.matches(ANCHOR).count(),
        1,
        "anchor line not found exactly once"
    );
    let devices = "config.networkDevices = [VZVirtioNetworkDeviceConfiguration()]; \
                   config.directorySharingDevices = [VZVirtioFileSystemDeviceConfiguration(tag: \"share\")]; \
                   config.storageDevices = [VZVirtioBlockDeviceConfiguration(attachment: \
                   try! VZDiskImageStorageDeviceAttachment(url: URL(fileURLWithPath: args[1]), readOnly: true))]; \
                   for (name, key) in [(\"VZVirtioConsoleDeviceConfiguration\", \"consoleDevices\"), \
                   (\"VZXHCIControllerConfiguration\", \"usbControllers\"), \
                   (\"VZCustomVirtioDeviceConfiguration\", \"customVirtioDevices\")] { \
                   if let type = NSClassFromString(name) as? NSObject.Type { config.setValue([type.init()], forKey: key) } }\n";
    let (code, stdout, stderr) = run(&SOURCE.replace(ANCHOR, &format!("{ANCHOR}{devices}")));
    let mut kinds = vec!["directory sharing", "network", "storage"];
    if macos_major() >= 13 {
        kinds.push("console");
    }
    if macos_major() >= 15 {
        kinds.push("USB controller");
    }
    if macos_major() >= 27 {
        kinds.push("custom Virtio");
    }
    kinds.sort();
    let expected = format!(
        "vm: refusing to start: the VM configuration has unexpected devices: {}\n",
        kinds.join(", ")
    );
    assert_eq!(
        (code, stdout.as_str(), stderr.as_str()),
        (Some(1), "", expected.as_str())
    );
}

/// The unchanged helper passes the device check and stops at `validate` for lack of the entitlement.
#[test]
fn unchanged_helper_passes_the_device_check() {
    if !swiftc_works() {
        return;
    }
    let (code, stdout, stderr) = run(SOURCE);
    assert_eq!((code, stdout.as_str()), (Some(1), ""));
    assert!(
        stderr.starts_with("vm: invalid configuration: "),
        "{stderr}"
    );
    assert!(
        stderr.contains("com.apple.security.virtualization"),
        "{stderr}"
    );
}
