// Fixed synthetic PID 1 for the guest smoke: runs the fixed /child (or, in shell mode,
// "/bin/sh -e /script") once, reports its result as one WSR v1 frame on /dev/hvc1, powers off.
// "job COUNT" instead runs /script.1 to /script.COUNT in order, each as a fresh child, until one
// fails, and reports one frame per normal exit, back to back; a step over LOG_MAX sends
// only a 13-byte header declaring LOG_MAX + 1 stdout bytes, which the host refuses before any payload.
// A later child killed by a signal within the limit sends only the 13-byte marker WSR-SIGNAL-v1.
// MODE (after "--" on the kernel command line): ok, fail, mixed, credentials, descriptors, shell,
// job, overflow or hang (never reports). Any other privilege drop, descriptor close, exec, capture or
// bound error, in any step, and any overflow outside job mode, fails closed: no frame is sent.
#define _GNU_SOURCE
#include <arpa/inet.h>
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

enum { LOG_MAX = 65536 };  // Per-stream bound; more captured output fails closed.
enum { STEPS_MAX = 8 };   // Same bound as run.sh; one digit in "/script.N".
// Each frame: magic, version, exit code, big-endian stdout and stderr lengths, then both logs.
static unsigned char frames[STEPS_MAX * (13 + 2 * LOG_MAX)];
static int over;  // Set when a captured stream exceeds LOG_MAX.

static void put_length(unsigned char *field, uint32_t length) {
    uint32_t be = htonl(length);
    memcpy(field, &be, sizeof be);
}

// Copies one captured stream to frame + at and its length to the big-endian field at len_at.
static long take(int fd, unsigned char *frame, int len_at, long at) {
    struct stat st;
    if (fstat(fd, &st) != 0 || st.st_size < 0) return -1;
    if (st.st_size > LOG_MAX) return over = 1, -1;
    long n = st.st_size;
    if (pread(fd, frame + at, n, 0) != n) return -1;
    put_length(frame + len_at, n);
    return n;
}

enum { NOBODY = 65534 };  // The child's uid and gid; PID 1 itself stays root to power off.

// Runs /child MODE, or "/bin/sh -e SCRIPT" unless script is NULL, with stdin /dev/null and separate memfd
// stdout and stderr, as uid and gid NOBODY
// with no supplementary groups and no_new_privs, after closing every descriptor above 2 with Linux
// close_range (no fallback: an error fails closed). Returns the length of the frame written at frame,
// zero for a signaled job child at or after the exec attempt, or -1 on error.
static long run(const char *mode, const char *script, unsigned char *frame, volatile char *attempt) {
    int out = memfd_create("stdout", MFD_CLOEXEC), err = memfd_create("stderr", MFD_CLOEXEC);
    int in = open("/dev/null", O_RDONLY | O_CLOEXEC);
    if (out < 3 || err < 3 || in < 3) return -1;  // Below 3 would collide with the dup2 targets.
    pid_t pid = fork();
    if (pid < 0) return -1;
    if (pid == 0) {
        char *argv[] = {"child", (char *)mode, NULL};
        // GitHub Actions' template for an explicit `shell: sh` is `sh -e {0}`. Fixed environment.
        char *sh_argv[] = {"sh", "-e", (char *)script, NULL}, *sh_env[] = {"PATH=/bin", NULL};
        // Caps each memfd at LOG_MAX + 1 bytes, enough for the size check below to see overflow.
        struct rlimit fsize = {LOG_MAX + 1, LOG_MAX + 1};
        // Adversarial fixture: plants a writable non-CLOEXEC copy of stdout at a high descriptor.
        if (strcmp(mode, "descriptors") == 0 && dup2(out, 1000) != 1000) kill(getpid(), SIGKILL);
        if (setrlimit(RLIMIT_FSIZE, &fsize) == 0 && dup2(in, 0) == 0 && dup2(out, 1) == 1 &&
            dup2(err, 2) == 2 && syscall(SYS_close_range, 3U, ~0U, 0U) == 0 &&
            setgroups(0, NULL) == 0 && setresgid(NOBODY, NOBODY, NOBODY) == 0 &&
            setresuid(NOBODY, NOBODY, NOBODY) == 0 && prctl(PR_SET_NO_NEW_PRIVS, 1UL, 0UL, 0UL, 0UL) == 0) {
            if (!script)
                execv("/child", argv);
            else if (access(script, R_OK) == 0) {  // Else sh itself would exit normally.
                if (attempt) *attempt = 1;
                execve("/bin/sh", sh_argv, sh_env);
                if (attempt) *attempt = 0;  // exec failed; our own SIGKILL is a setup error.
            }
        }
        kill(getpid(), SIGKILL);  // Never a normal exit, so PID 1 refuses it instead of reporting.
    }
    int status;
    while (waitpid(pid, &status, 0) != pid) {
        if (errno != EINTR) return -1;
    }
    memcpy(frame, "WSR\1", 4);
    // Capture first: a child killed by the size limit must still set over.
    long n = take(out, frame, 5, 13), m = n < 0 ? -1 : take(err, frame, 9, 13 + n);
    close(out), close(err), close(in);
    if (m < 0) return -1;
    if (WIFSIGNALED(status) && attempt && *attempt) return 0;
    if (!WIFEXITED(status)) return -1;
    frame[4] = WEXITSTATUS(status);
    return 13 + n + m;
}

// Runs the job's steps until one fails. Returns the length of all their records, or -1
// if any step otherwise fails to run or report. Processes a step leaves behind are not stopped before the next.
static long run_job(const char *count) {
    if (count[0] < '1' || count[0] > '0' + STEPS_MAX || count[1]) return -1;
    // One byte shared across fork, unmapped in the shell by exec. PID 1 runs just one job.
    volatile char *attempt = mmap(NULL, 1, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (attempt == MAP_FAILED) return -1;
    char script[] = "/script.0";
    long len = 0;
    for (char step = '1'; step <= count[0]; step++) {
        script[8] = step;
        unsigned char *frame = frames + len;
        *attempt = 0;
        long n = run("job", script, frame, attempt);
        if (n < 0 && over) {  // Also when the limit killed the child: run captures before checking it.
            memset(frame + 4, 0, 9);  // Keep the magic and version, discard any captured stdout length.
            put_length(frame + 5, LOG_MAX + 1);
            return len + 13;
        }
        if (n < 0) return -1;
        if (n == 0) {
            if (!len) return -1;  // No earlier logs to preserve.
            memcpy(frame, "WSR-SIGNAL-v1", 13);
            return len + 13;
        }
        len += n;
        if (frame[4] != 0) break;
    }
    return len;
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
    long len = !ready                     ? -1
               : strcmp(mode, "job") == 0 ? run_job(argc > 2 ? argv[2] : "")
                                          : run(mode, strcmp(mode, "shell") == 0 ? "/script" : NULL, frames, NULL);
    // If not ready: no start report, no hang and no frame.
    const char *why = !ready ? "wsr guest smoke: root not read-only\n"
                      : over ? "wsr guest smoke: output over bound\n"
                             : "wsr guest smoke: child failed\n";
    if ((len < 0 || over) && con >= 0) write(con, why, strlen(why));
    int fd = len < 0 ? -1 : open("/dev/hvc1", O_WRONLY | O_NOCTTY);
    struct termios raw;
    if (fd >= 0 && tcgetattr(fd, &raw) == 0) {
        cfmakeraw(&raw);  // No newline translation: the frame is binary. Setup errors send nothing.
        if (tcsetattr(fd, TCSANOW, &raw) == 0) {
            long sent = 0;
            while (sent < len) {
                ssize_t n = write(fd, frames + sent, len - sent);
                if (n < 0 && errno == EINTR) continue;
                if (n <= 0) break;  // The host refuses incomplete results.
                sent += n;
            }
            if (sent == len) tcdrain(fd);
        }
    }
    if (fd >= 0) close(fd);
    sync();
    reboot(RB_POWER_OFF);
    return 0;
}
