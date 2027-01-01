// The lock screen's wait after five wrong passwords in a row: 30 seconds, then 1, 2 and at most 5 minutes.
// Used only by the PAM service "kde", which only Plasma's lock screen asks (nizho-lockscreen-patch.py adds it):
//
//     auth  optional  pam_nizho_lock_wait.so          before the password check: waits here until the time is over
//     auth  substack  password-auth
//     auth  optional  pam_nizho_lock_wait.so typed    after it: notes whether anything was typed
//
// libpam tells the result to a function of the lock screen, for the pause after a wrong password (pam_fail_delay(3)).
// This module puts its own in front of it. There a wrong password is counted, and a right one sets it back to zero.
//
// The wait is served before the password is asked for, not after a wrong one: hiding the password field, Escape and
// a greeter that is killed all end the process this runs in, and with it a delay that comes afterwards.
// It never refuses anything (always PAM_IGNORE), so a fault in here cannot keep the person out: without the count
// there is no wait, and no wait is longer than five minutes.
//
// The count is in $XDG_RUNTIME_DIR, because the check runs as the person and not as root. It is gone after a restart
// or when the person has signed out everywhere. A program that runs as the person could remove it; from the locked
// keyboard nothing can. The clock counts sleep as well and cannot be set.
//
// The pause is made even, too. libpam varies it from 1 to 3 seconds, and when an answer is refused less than two
// seconds after the last one, four times running, Plasma takes the password check for broken and does not ask for
// the password again until its lock screen is started anew.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <security/pam_ext.h>
#include <security/pam_modules.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <syslog.h>
#include <time.h>
#include <unistd.h>

#ifndef SECOND                          // the tests let time pass faster
#define SECOND 1000000000LL
#endif
#define PAUSE (SECOND * 21 / 10)

struct state {
    int64_t wrong;                      // wrong passwords in a row
    int64_t until;                      // when the next one may be asked for, CLOCK_BOOTTIME in nanoseconds
};

static int64_t now(void)
{
    struct timespec t;
    clock_gettime(CLOCK_BOOTTIME, &t);
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

static int64_t wait_after(int64_t wrong)
{
    if (wrong < 5)
        return 0;
    return (wrong == 5 ? 30 : wrong == 6 ? 60 : wrong == 7 ? 120 : 300) * SECOND;
}

// The file with the count, or -1. The folder is the person's own, nobody else can put one there. A link is not followed.
static int open_state(int flags)
{
    char path[PATH_MAX];
    const char *dir = secure_getenv("XDG_RUNTIME_DIR");
    int n = dir && *dir == '/' ? snprintf(path, sizeof path, "%s/nizho-lock-wait", dir)
                               : snprintf(path, sizeof path, "/run/user/%u/nizho-lock-wait", (unsigned)geteuid());
    if (n < 0 || n >= (int)sizeof path)
        return -1;
    return open(path, O_RDWR | O_CLOEXEC | O_NOFOLLOW | flags, 0600);
}

static struct state load(int fd)
{
    struct state s;
    if (fd < 0 || pread(fd, &s, sizeof s, 0) != sizeof s || s.wrong < 0 || s.until < 0)
        s = (struct state){0, 0};
    return s;
}

static int save(int fd, struct state s)
{
    return fd >= 0 && pwrite(fd, &s, sizeof s, 0) == sizeof s;
}

static void serve_wait(pam_handle_t *pamh)
{
    int fd = open_state(0);
    struct state s = load(fd);
    int64_t whole = wait_after(s.wrong), start = now();
    // At most the whole time: the pause after the wrong password may have been cut short, or the file is damaged.
    if (s.until - start > whole) {
        s.until = start + whole;
        save(fd, s);
    }
    if (fd >= 0)
        close(fd);
    if (s.until <= start)
        return;
    // The lock screen reads these two lines (NizhoWait.qml), once a second, so that it never needs a clock of its own.
    for (int64_t left; (left = s.until - now()) > 0;) {
        int64_t seconds = (left + SECOND - 1) / SECOND, next = s.until - (seconds - 1) * SECOND;
        struct timespec t = {next / 1000000000LL, next % 1000000000LL};
        pam_info(pamh, "Too many tries. Try again in %d second%s.", (int)seconds, seconds == 1 ? "" : "s");
        int error = clock_nanosleep(CLOCK_BOOTTIME, TIMER_ABSTIME, &t, NULL);
        if (error && error != EINTR)
            sleep(1);
    }
    pam_info(pamh, "You can type your password again.");
}

static pam_handle_t *handle;
static int typed;                                       // the last answer was not empty
static void (*lock_screen)(int, unsigned, void *);      // what the lock screen wants to be told

// The password was judged. "pause" is libpam's own idea of how long to wait now.
static void judged(int result, unsigned pause, void *data)
{
    int wrong = result != PAM_SUCCESS;
    if (typed || !wrong) {
        int fd = open_state(wrong ? O_CREAT : 0);
        struct state s = load(fd);
        s.wrong = !wrong ? 0 : s.wrong < 8 ? s.wrong + 1 : s.wrong;
        s.until = s.wrong < 5 ? 0 : now() + PAUSE + wait_after(s.wrong);
        if (!save(fd, s) && wrong)
            pam_syslog(handle, LOG_WARNING, "the wrong password could not be counted: %s", strerror(errno));
        if (fd >= 0)
            close(fd);
    }
    typed = 0;
    if (wrong)
        pause = PAUSE / 1000;
    if (lock_screen)
        lock_screen(result, pause, data);
    else if (wrong)
        usleep(pause);
}

int pam_sm_authenticate(pam_handle_t *pamh, int flags, int argc, const char **argv)
{
    const void *item = NULL;
    (void)flags;
    if (argc == 1 && !strcmp(argv[0], "typed")) {
        // An empty Enter is not a try. A question that was called off leaves an empty answer too.
        typed = pam_get_item(pamh, PAM_AUTHTOK, &item) == PAM_SUCCESS && item && *(const char *)item;
        return PAM_IGNORE;
    }
    handle = pamh;
    typed = 0;
    if (pam_get_item(pamh, PAM_FAIL_DELAY, &item) == PAM_SUCCESS && item != (const void *)judged) {
        lock_screen = (void (*)(int, unsigned, void *))item;
        pam_set_item(pamh, PAM_FAIL_DELAY, (const void *)judged);
    }
    serve_wait(pamh);
    return PAM_IGNORE;
}

int pam_sm_setcred(pam_handle_t *pamh, int flags, int argc, const char **argv)
{
    (void)pamh, (void)flags, (void)argc, (void)argv;
    return PAM_IGNORE;
}
