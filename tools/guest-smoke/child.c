// Fixed static fixture that the guest smoke's PID 1 runs once. MODE selects fixed output and exit.
// A failed or short write aborts, so a partial log never passes as a normal exit.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <unistd.h>

static void put(int fd, const char *s, long n) {
    if (write(fd, s, n) != n) abort();
}

static char big[128 * 1024];

// Independently checks what PID 1 must have dropped before exec: every uid and gid is 65534, no
// supplementary groups, no_new_privs set, and each attempt to regain uid or gid 0 fails with EPERM.
static int dropped(void) {
    uid_t r, e, s;
    gid_t rg, eg, sg, zero = 0;
    if (getresuid(&r, &e, &s) != 0 || getresgid(&rg, &eg, &sg) != 0) return 0;
    if (r != 65534 || e != 65534 || s != 65534 || rg != 65534 || eg != 65534 || sg != 65534) return 0;
    if (getgroups(0, NULL) != 0 || prctl(PR_GET_NO_NEW_PRIVS, 0UL, 0UL, 0UL, 0UL) != 1) return 0;
    errno = 0;
    if (setuid(0) != -1 || errno != EPERM) return 0;
    errno = 0;
    if (setgid(0) != -1 || errno != EPERM) return 0;
    errno = 0;
    return setgroups(1, &zero) == -1 && errno == EPERM;
}

// Independently checks that exec left only stdio: every descriptor from 3 to 1023, including the
// non-CLOEXEC one planted at 1000 in this mode, is closed (EBADF), and stdin reads as empty.
static int only_stdio(void) {
    char c;
    for (int fd = 3; fd < 1024; fd++) {
        errno = 0;
        if (fcntl(fd, F_GETFD) != -1 || errno != EBADF) return 0;
    }
    return read(0, &c, 1) == 0;
}

int main(int argc, char **argv) {
    const char *mode = argc > 1 ? argv[1] : "";
    if (strcmp(mode, "ok") == 0) {
        put(1, "wsr guest smoke: ok\n", 20);
        return 0;
    }
    if (strcmp(mode, "mixed") == 0) {  // Distinct binary logs, including NUL, CR and high bytes.
        put(1, "\0\377out\n\200", 7);
        put(2, "\376\0err\r\n", 7);
        return 37;
    }
    if (strcmp(mode, "credentials") == 0) {
        if (!dropped()) {
            put(2, "wsr guest smoke: credentials not dropped\n", 41);
            return 3;
        }
        put(1, "wsr guest smoke: credentials dropped\n", 37);
        return 0;
    }
    if (strcmp(mode, "descriptors") == 0) {  // Exact stdout and stderr also prove both still work.
        if (!only_stdio()) {
            put(2, "wsr guest smoke: descriptor leaked\n", 35);
            return 4;
        }
        put(1, "wsr guest smoke: descriptors closed\n", 36);
        put(2, "wsr guest smoke: stderr open\n", 29);
        return 0;
    }
    if (strcmp(mode, "overflow") == 0) {  // PID 1's file size limit must cut this at 65537 bytes.
        memset(big, 'x', sizeof big);
        if (write(1, big, sizeof big) != 65537) abort();
        return 0;
    }
    put(2, "wsr guest smoke: fail\n", 22);
    return 1;
}
