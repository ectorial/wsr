// Fixed synthetic PID 1 for the guest smoke: reports one WSR v1 frame on /dev/hvc1, powers off.
// MODE (after "--" on the kernel command line): ok, fail, or hang (never reports).
#include <fcntl.h>
#include <string.h>
#include <sys/reboot.h>
#include <termios.h>
#include <unistd.h>

int main(int argc, char **argv) {
    const char *mode = argc > 1 ? argv[1] : "ok";
    int con = open("/dev/hvc0", O_WRONLY | O_NOCTTY);  // Proves /init ran, even in hang mode.
    if (con >= 0) { write(con, "wsr guest smoke: init started\n", 30); close(con); }
    if (strcmp(mode, "hang") == 0) {
        for (;;) pause();
    }
    int fail = strcmp(mode, "ok") != 0;
    const char *log = fail ? "wsr guest smoke: fail\n" : "wsr guest smoke: ok\n";
    unsigned char len = strlen(log);
    // Magic, version, exit code, then big-endian stdout and stderr lengths (both under 256).
    unsigned char frame[64] = {'W', 'S', 'R', 1, fail, 0, 0, 0, fail ? 0 : len, 0, 0, 0, fail ? len : 0};
    memcpy(frame + 13, log, len);
    // The kernel's DEVTMPFS_MOUNT provides /dev on the read-only root.
    int fd = open("/dev/hvc1", O_WRONLY | O_NOCTTY);
    if (fd >= 0) {
        struct termios raw;
        if (tcgetattr(fd, &raw) == 0) {
            cfmakeraw(&raw);  // No newline translation: the frame is binary.
            tcsetattr(fd, TCSANOW, &raw);
        }
        write(fd, frame, 13 + len);  // A short write leaves a truncated frame the host refuses.
        tcdrain(fd);
        close(fd);
    }
    sync();
    reboot(RB_POWER_OFF);
    return 0;
}
