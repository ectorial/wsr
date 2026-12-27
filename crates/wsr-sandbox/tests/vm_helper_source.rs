//! WSR-16, D-036 `boundary`: the VM helper's source configures no network, shared-directory or disk
//! device. This reads `helper/vm.swift` as text, so it runs on every host; it does not boot a VM.

const SOURCE: &str = include_str!("../helper/vm.swift");
const DECISION: &str = "A new VM device or configuration property needs a decision (D-036) and an update to \
                        this allowlist in crates/wsr-sandbox/tests/vm_helper_source.rs";

/// Each maximal identifier in `SOURCE` that starts with `prefix` at an identifier boundary.
fn uses(prefix: &str) -> Vec<String> {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut found = Vec::new();
    for (at, _) in SOURCE.match_indices(prefix) {
        if SOURCE[..at].chars().next_back().is_some_and(is_ident) {
            continue;
        }
        let rest = &SOURCE[at + prefix.len()..];
        let end = rest.find(|c| !is_ident(c)).unwrap_or(rest.len());
        found.push(format!("{prefix}{}", &rest[..end]));
    }
    found
}

#[test]
fn helper_configures_only_boot_loader_cpu_memory_and_two_serial_ports() {
    let mut types = uses("VZ");
    types.sort();
    types.dedup();
    assert_eq!(
        types,
        [
            "VZFileHandleSerialPortAttachment",
            "VZLinuxBootLoader",
            "VZVirtioConsoleDeviceSerialPortConfiguration",
            "VZVirtualMachine",
            "VZVirtualMachineConfiguration",
            "VZVirtualMachineDelegate",
        ],
        "{DECISION}: the helper uses a different Virtualization type"
    );

    let mut members = uses("config.");
    members.sort();
    assert_eq!(
        members,
        [
            "config.bootLoader",
            "config.cpuCount",
            "config.memorySize",
            "config.serialPorts",
            "config.validate"
        ],
        "{DECISION}: the helper touches a different member of the VM configuration"
    );

    let ports = "config.serialPorts = [console.port, result.port]";
    assert_eq!(
        SOURCE.lines().filter(|line| line.trim() == ports).count(),
        1,
        "{DECISION}: serialPorts is not exactly the two console ports"
    );
}
