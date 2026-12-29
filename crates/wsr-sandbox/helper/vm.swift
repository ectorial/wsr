// Boots the fixed synthetic guest once from an initramfs: no network, shares or disks.
// Usage: vm KERNEL INITRAMFS OUT_DIR MODE SECONDS MIB. Exit 0 stopped, 124 watchdog, 3 output bound, 1 error.
// The watchdog stops the guest after SECONDS (1 to 305), a backstop for when `wsr` dies.
// MIB is the guest's memory: 256 for the Alpine guest or 1024 for the Ubuntu one `wsr run` uses (D-038).
import Foundation
import Virtualization
let args = CommandLine.arguments
func fail(_ message: String) -> Never { fputs("vm: \(message)\n", stderr); exit(1) }
guard args.count == 7 else { fail("usage: vm KERNEL INITRAMFS OUT_DIR MODE SECONDS MIB") }
guard let seconds = Int(args[5]), (1...305).contains(seconds) else {
    fail("SECONDS must be an integer from 1 to 305, not \"\(args[5])\"")
}
guard let mib: UInt64 = ["256": 256, "1024": 1024][args[6]] else {
    fail("MIB must be 256 or 1024, not \"\(args[6])\"")
}
// Missing boot files fail here, before any VM is configured or started.
for path in args[1...2] where !FileManager.default.isReadableFile(atPath: path) { fail("cannot read \(path)") }

// Collects one serial port into memory on the main queue, dropping and flagging bytes past `limit`.
final class Capture {
    let pipe = Pipe()
    let limit: Int
    let source: DispatchSourceRead
    var data = Data()
    var overflow = false
    init(limit: Int) {
        self.limit = limit
        let fd = pipe.fileHandleForReading.fileDescriptor
        let flags = fcntl(fd, F_GETFL)
        guard flags >= 0, fcntl(fd, F_SETFL, flags | O_NONBLOCK) == 0 else { fail("fcntl failed") }
        source = DispatchSource.makeReadSource(fileDescriptor: fd, queue: .main)
        source.setEventHandler { [unowned self] in drain() }
        source.resume()
    }
    // Reads everything available now; EAGAIN means the pipe is empty.
    func drain() {
        var buffer = [UInt8](repeating: 0, count: 65536)
        while true {
            let count = read(pipe.fileHandleForReading.fileDescriptor, &buffer, buffer.count)
            if count > 0 {
                overflow = overflow || data.count + count > limit
                if !overflow { data.append(contentsOf: buffer[0..<count]) }
            } else if count == 0 || errno == EAGAIN {
                return  // Empty: our Pipe keeps the write end open, so EOF does not occur.
            } else if errno != EINTR {
                fail("serial read failed: errno \(errno)")
            }
        }
    }
    func finish(to url: URL) {
        source.cancel()
        drain()
        do { try data.write(to: url) } catch { fail("cannot write \(url.path): \(error)") }
    }
    var port: VZVirtioConsoleDeviceSerialPortConfiguration {
        let port = VZVirtioConsoleDeviceSerialPortConfiguration()
        port.attachment = VZFileHandleSerialPortAttachment(
            fileHandleForReading: nil, fileHandleForWriting: pipe.fileHandleForWriting)
        return port
    }
}
let console = Capture(limit: 256 * 1024)  // hvc0: kernel log.
let result = Capture(limit: 8 * 13 + (1 << 20))  // hvc1: 8 WSR v1 headers and 16 full 64 KiB streams.
let boot = VZLinuxBootLoader(kernelURL: URL(fileURLWithPath: args[1]))
boot.initialRamdiskURL = URL(fileURLWithPath: args[2])
boot.commandLine = "console=hvc0 rdinit=/init panic=-1 -- \(args[4])"
// Refuses a configuration with any device list besides the two serial ports, which are all the guest gets.
func requireOnlySerialPorts(_ configuration: VZVirtualMachineConfiguration) {
    var lists: [(String, Int)] = [
        ("audio", configuration.audioDevices.count),
        ("directory sharing", configuration.directorySharingDevices.count),
        ("entropy", configuration.entropyDevices.count),
        ("graphics", configuration.graphicsDevices.count),
        ("keyboard", configuration.keyboards.count),
        ("memory balloon", configuration.memoryBalloonDevices.count),
        ("network", configuration.networkDevices.count),
        ("pointing", configuration.pointingDevices.count),
        ("socket", configuration.socketDevices.count),
        ("storage", configuration.storageDevices.count),
    ]
    // Read by name, so the helper still compiles with SDKs or deployment targets older than these lists
    // (macOS 13, 15 and 27). An OS without such a list cannot configure such a device.
    let newer = [("console", "consoleDevices"), ("USB controller", "usbControllers"), ("custom Virtio", "customVirtioDevices")]
    for (kind, key) in newer where configuration.responds(to: NSSelectorFromString(key)) {
        guard let list = configuration.value(forKey: key) as? [Any] else { fail("cannot read \(key)") }
        lists.append((kind, list.count))
    }
    let unexpected = lists.filter { $0.1 > 0 }.map { $0.0 }.sorted()
    if !unexpected.isEmpty {
        fail("refusing to start: the VM configuration has unexpected devices: \(unexpected.joined(separator: ", "))")
    }
    if configuration.serialPorts.count != 2 {
        fail("refusing to start: the VM configuration has \(configuration.serialPorts.count) serial ports, not 2")
    }
}
let config = VZVirtualMachineConfiguration()
config.bootLoader = boot
config.cpuCount = 1
config.memorySize = mib * 1024 * 1024
config.serialPorts = [console.port, result.port]
requireOnlySerialPorts(config)
do { try config.validate() } catch { fail("invalid configuration: \(error)") }

func finish(_ vm: VZVirtualMachine, status: Int32, state: String) {
    guard vm.state == .stopped || vm.state == .error else {
        fail("unexpected state \(vm.state.rawValue) at teardown")
    }
    let out = URL(fileURLWithPath: args[3])
    console.finish(to: out.appendingPathComponent("console.log"))
    result.finish(to: out.appendingPathComponent("result.bin"))
    if console.overflow || result.overflow {
        fputs("vm: guest output exceeded its bound\n", stderr)
        exit(3)
    }
    print("vm state: \(state)")
    exit(status)
}

final class Stopper: NSObject, VZVirtualMachineDelegate {
    func guestDidStop(_ vm: VZVirtualMachine) { finish(vm, status: 0, state: "stopped") }
    func virtualMachine(_ vm: VZVirtualMachine, didStopWithError error: Error) {
        finish(vm, status: 1, state: "stopped with error: \(error)")
    }
}

// The VM's delegate and completions also run on the main queue, so no read interleaves a finish.
let vm = VZVirtualMachine(configuration: config)
let stopper = Stopper()
vm.delegate = stopper
vm.start { if case .failure(let error) = $0 { fail("start failed: \(error)") } }
DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(seconds)) {
    vm.stop { _ in finish(vm, status: 124, state: "watchdog stopped the guest") }
}
dispatchMain()
