//! Builds the macOS VM helper from `helper/vm.swift` and ad hoc signs it with `helper/vm.entitlements`,
//! so `wsr run` needs no toolchain or manual signing at run time. Only for native Apple silicon
//! builds, where the host can compile and sign for the target; otherwise nothing is embedded.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(wsr_vm_helper)");
    println!("cargo::rerun-if-changed=build.rs");
    let var = |key| std::env::var(key).unwrap_or_default();
    if var("HOST") != "aarch64-apple-darwin" || var("TARGET") != "aarch64-apple-darwin" {
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("helper");
    let (source, entitlements) = (dir.join("vm.swift"), dir.join("vm.entitlements"));
    for input in [&source, &entitlements] {
        println!("cargo::rerun-if-changed={}", input.display());
    }
    let out = Path::new(&var("OUT_DIR")).to_owned();
    let helper = out.join("vm");
    let built = Command::new("swiftc")
        .args(["-swift-version", "5", "-O", "-module-cache-path"])
        .arg(out.join("swift-cache"))
        .arg("-o")
        .arg(&helper)
        .arg(&source)
        .status()
        .is_ok_and(|status| status.success())
        && Command::new("codesign")
            .args(["--force", "--sign", "-", "--entitlements"])
            .arg(&entitlements)
            .arg(&helper)
            .status()
            .is_ok_and(|status| status.success());
    if built {
        println!("cargo::rustc-cfg=wsr_vm_helper");
    } else {
        println!(
            "cargo::warning=wsr-sandbox: no VM helper embedded; `wsr run` will refuse guest setup"
        );
    }
}
