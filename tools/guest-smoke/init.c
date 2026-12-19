// Fixed synthetic PID 1 for the guest smoke: runs the fixed /child (or, in shell mode,
// "/bin/sh -e /script") once, reports its result as one WSR v1 frame on /dev/hvc1, powers off.
// MODE (after "--" on the kernel command line): ok, fail, mixed, credentials, descriptors, shell,
// overflow or hang (never reports). Any privilege drop, descriptor close, exec, capture or
// bound error fails closed: no frame is sent.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <signal.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/prctl.h>
#include <sys/reboot.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <termios.h>
#include <unistd.h>

enum { LOG_MAX = 4096 };  // Per-stream bound; more captured output fails closed.
// Magic, version, exit code, then big-endian stdout and stderr lengths and the logs themselves.
static unsigned char frame[13 + 2 * LOG_MAX] = {'W', 'S', 'R', 1};
static int over;  // Set when a captured stream exceeds LOG_MAX.

// Copies one captured stream to frame + at and its length to the big-endian field at len_at.
static long take(int fd, int len_at, long at) {
    struct stat st;
    if (fstat(fd, &st) != 0 || st.st_size < 0) return -1;
    if (st.st_size > LOG_MAX) return over = 1, -1;
    long n = st.st_size;
    if (pread(fd, frame + at, n, 0) != n) return -1;
    frame[len_at + 2] = n >> 8;  // n <= LOG_MAX, so the two high bytes stay zero.
    frame[len_at + 3] = n & 0xff;
    return n;
}

enum { NOBODY = 65534 };  // The child's uid and gid; PID 1 itself stays root to power off.

// Runs /child MODE, or the script in shell mode, with stdin /dev/null and separate memfd
// stdout and stderr, as uid and gid NOBODY
// with no supplementary groups and no_new_privs, after closing every descriptor above 2 with Linux
// close_range (no fallback: an error fails closed). Returns the frame length, or -1 on any error.
static long run(const char *mode) {
    int out = memfd_create("stdout", MFD_CLOEXEC), err = memfd_create("stderr", MFD_CLOEXEC);
    int in = open("/dev/null", O_RDONLY | O_CLOEXEC);
    if (out < 3 || err < 3 || in < 3) return -1;  // Below 3 would collide with the dup2 targets.
    pid_t pid = fork();
    if (pid < 0) return -1;
    if (pid == 0) {
        char *argv[] = {"child", (char *)mode, NULL};
        // GitHub Actions' template for an explicit `shell: sh` is `sh -e {0}`. Fixed environment.
        char *sh_argv[] = {"sh", "-e", "/script", NULL}, *sh_env[] = {"PATH=/bin", NULL};
        // Caps each memfd at LOG_MAX + 1 bytes, enough for the size check below to see overflow.
        struct rlimit fsize = {LOG_MAX + 1, LOG_MAX + 1};
        // Adversarial fixture: plants a writable non-CLOEXEC copy of stdout at a high descriptor.
        if (strcmp(mode, "descriptors") == 0 && dup2(out, 1000) != 1000) kill(getpid(), SIGKILL);
        if (setrlimit(RLIMIT_FSIZE, &fsize) == 0 && dup2(in, 0) == 0 && dup2(out, 1) == 1 &&
            dup2(err, 2) == 2 && syscall(SYS_close_range, 3U, ~0U, 0U) == 0 &&
            setgroups(0, NULL) == 0 && setresgid(NOBODY, NOBODY, NOBODY) == 0 &&
            setresuid(NOBODY, NOBODY, NOBODY) == 0 && prctl(PR_SET_NO_NEW_PRIVS, 1UL, 0UL, 0UL, 0UL) == 0) {
            if (strcmp(mode, "shell") == 0)
                execve("/bin/sh", sh_argv, sh_env);
            else
                execv("/child", argv);
        }
        kill(getpid(), SIGKILL);  // Never a normal exit, so PID 1 refuses it instead of reporting.
    }
    int status;
    while (waitpid(pid, &status, 0) != pid) {
        if (errno != EINTR) return -1;
    }
    if (!WIFEXITED(status)) return -1;
    frame[4] = WEXITSTATUS(status);
    long n = take(out, 5, 13), m = n < 0 ? -1 : take(err, 9, 13 + n);
    return m < 0 ? -1 : 13 + n + m;
}

// No automatic /dev on an initramfs: mounts it, then remounts the root read-only. True only if
// root PID 1 then fails to create a new file with EROFS.
static int read_only_root(void) {
    if (mount("devtmpfs", "/dev", "devtmpfs", MS_NOSUID | MS_NOEXEC, NULL) != 0 ||
        mount(NULL, "/", NULL, MS_REMOUNT | MS_RDONLY, NULL) != 0)
        return 0;
    int probe = open("/probe", O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (probe >= 0) return close(probe), 0;
    return errno == EROFS;
}

int main(int argc, char **argv) {
    const char *mode = argc > 1 ? argv[1] : "ok";
    int ready = read_only_root();
    // Proves /init ran on a read-only root, even in hang mode. Close-on-exec keeps it from the child.
    int con = open("/dev/hvc0", O_WRONLY | O_NOCTTY | O_CLOEXEC);
    if (con >= 0 && ready) write(con, "wsr guest smoke: init started\n", 30);
    if (ready && strcmp(mode, "hang") == 0) {
        for (;;) pause();
    }
    long len = ready ? run(mode) : -1;  // Otherwise no start report, no hang and no frame.
    const char *why = !ready ? "wsr guest smoke: root not read-only\n"
                      : over ? "wsr guest smoke: output over bound\n"
                             : "wsr guest smoke: child failed\n";
    if (len < 0 && con >= 0) write(con, why, strlen(why));
    int fd = len < 0 ? -1 : open("/dev/hvc1", O_WRONLY | O_NOCTTY);
    struct termios raw;
    if (fd >= 0 && tcgetattr(fd, &raw) == 0) {
        cfmakeraw(&raw);  // No newline translation: the frame is binary. Setup errors send nothing.
        // A short write leaves a truncated frame the host refuses.
        if (tcsetattr(fd, TCSANOW, &raw) == 0 && write(fd, frame, len) == len) tcdrain(fd);
    }
    if (fd >= 0) close(fd);
    sync();
    reboot(RB_POWER_OFF);
    return 0;
}
