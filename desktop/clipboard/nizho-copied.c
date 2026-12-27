/* nizho-copied: the picture that is on the clipboard now, for Crest's Clipboard page.
 *
 * KDE's history keeps no copied pictures (its default, which Nizho leaves as it is, because it would
 * write them to the disk). So while that page is open Crest runs this program: it writes the picture to
 * its output, as the program that was copied from hands it out (PNG), waits until something else is
 * copied, and ends with 0. Nothing is kept or written to a file. Only a picture alone is taken: with
 * text beside it the history has it, and what a password manager marks is left out. */
#include "ext-data-control-client.h"
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <strings.h>
#include <sys/prctl.h>
#include <time.h>
#include <unistd.h>

enum { GIVE_MS = 5000 };      /* the other program may take this long to hand it out */

static struct ext_data_control_manager_v1 *control;
static struct wl_seat *seat;
static struct ext_data_control_offer_v1 *current;
static int selections, png, other;

static void type(void *d, struct ext_data_control_offer_v1 *o, const char *mime) {
    (void)d; (void)o;
    if (!strcmp(mime, "image/png")) png = 1;
    if (!strncmp(mime, "text/plain", 10) || !strcmp(mime, "text/uri-list") || !strcasecmp(mime, "x-kde-passwordManagerHint")) other = 1;
}
static const struct ext_data_control_offer_v1_listener offer_events = { type };
/* An offer is told first, then its types, then whether it is the clipboard or the marked text. */
static void offer(void *d, struct ext_data_control_device_v1 *c, struct ext_data_control_offer_v1 *o) {
    (void)d; (void)c;
    if (selections) return;
    png = other = 0;
    ext_data_control_offer_v1_add_listener(o, &offer_events, NULL);
}
static void selection(void *d, struct ext_data_control_device_v1 *c, struct ext_data_control_offer_v1 *o) {
    (void)d; (void)c;
    if (!selections++ && o && png && !other) current = o;
}
static void primary(void *d, struct ext_data_control_device_v1 *c, struct ext_data_control_offer_v1 *o) { (void)d; (void)c; (void)o; }
static void finished(void *d, struct ext_data_control_device_v1 *c) { (void)d; (void)c; }
static const struct ext_data_control_device_v1_listener device_events = { offer, selection, finished, primary };

static void global(void *d, struct wl_registry *r, uint32_t name, const char *iface, uint32_t version) {
    (void)d; (void)version;
    if (!strcmp(iface, ext_data_control_manager_v1_interface.name))
        control = wl_registry_bind(r, name, &ext_data_control_manager_v1_interface, 1);
    else if (!strcmp(iface, wl_seat_interface.name) && !seat)
        seat = wl_registry_bind(r, name, &wl_seat_interface, 1);
}
static void gone(void *d, struct wl_registry *r, uint32_t name) { (void)d; (void)r; (void)name; }
static const struct wl_registry_listener registry_events = { global, gone };

static long now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000L + t.tv_nsec / 1000000;
}

/* All of it goes to the output, or 0. */
static int hand_over(struct wl_display *display) {
    static char buffer[65536];
    int ends[2];
    const long end = now_ms() + GIVE_MS;
    if (pipe(ends)) return 0;
    ext_data_control_offer_v1_receive(current, "image/png", ends[1]);
    wl_display_flush(display);
    close(ends[1]);
    for (;;) {
        struct pollfd p = { ends[0], POLLIN, 0 };
        const long left = end - now_ms();
        if (left <= 0 || poll(&p, 1, (int)left) <= 0) return 0;
        ssize_t n = read(ends[0], buffer, sizeof buffer);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) { close(ends[0]); return n == 0; }
        for (ssize_t done = 0; done < n;) {
            ssize_t w = write(STDOUT_FILENO, buffer + done, (size_t)(n - done));
            if (w <= 0) return 0;
            done += w;
        }
    }
}

int main(void) {
    prctl(PR_SET_PDEATHSIG, SIGTERM);
    struct wl_display *display = wl_display_connect(NULL);
    if (!display) return 1;
    struct wl_registry *registry = wl_display_get_registry(display);
    wl_registry_add_listener(registry, &registry_events, NULL);
    wl_display_roundtrip(display);
    if (!control || !seat) return 1;
    struct ext_data_control_device_v1 *device = ext_data_control_manager_v1_get_data_device(control, seat);
    ext_data_control_device_v1_add_listener(device, &device_events, NULL);
    wl_display_roundtrip(display);
    if (current && !hand_over(display)) return 1;
    const int seen = selections;
    while (selections == seen)
        if (wl_display_dispatch(display) < 0) return 1;
    return 0;
}
