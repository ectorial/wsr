// Fixed static fixture that the guest smoke's PID 1 runs once. MODE selects fixed output and exit.
// A failed or short write aborts, so a partial log never passes as a normal exit.
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void put(int fd, const char *s, long n) {
    if (write(fd, s, n) != n) abort();
}

static char big[8192];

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
    if (strcmp(mode, "overflow") == 0) {  // PID 1's file size limit must cut this at 4097 bytes.
        memset(big, 'x', sizeof big);
        if (write(1, big, sizeof big) != 4097) abort();
        return 0;
    }
    put(2, "wsr guest smoke: fail\n", 22);
    return 1;
}
