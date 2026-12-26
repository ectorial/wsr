// Boots the fixed synthetic guest once from an initramfs: no network, shares or disks.
// Usage: vm KERNEL INITRAMFS OUT_DIR MODE SECONDS. Exit 0 stopped, 124 watchdog, 3 output bound, 1 error.
// The watchdog stops the guest after SECONDS (1 to 305), a backstop for when `wsr` dies.
import Foundation
import Virtualization
let args = CommandLine.arguments
func fail(_ message: String) -> Never { fputs("vm: \(message)\n", stderr); exit(1) }
guard args.count == 6 else { fail("usage: vm KERNEL INITRAMFS OUT_DIR MODE SECONDS") }
guard let seconds = Int(args[5]), (1...305).contains(seconds) else {
    fail("SECONDS must be an integer from 1 to 305, not \"\(args[5])\"")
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
let result = Capture(limit: 13 + (1 << 20))  // hvc1: one WSR v1 frame, or up to 8 of at most 8205 bytes.
let boot = VZLinuxBootLoader(kernelURL: URL(fileURLWithPath: args[1]))
boot.initialRamdiskURL = URL(fileURLWithPath: args[2])
boot.commandLine = "console=hvc0 rdinit=/init panic=-1 -- \(args[4])"
let config = VZVirtualMachineConfiguration()
config.bootLoader = boot
config.cpuCount = 1
config.memorySize = 256 * 1024 * 1024
config.serialPorts = [console.port, result.port]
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
