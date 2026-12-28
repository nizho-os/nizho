/* nizho-first-picture: the wallpaper, at once.
 *
 * Plasma's desktop window is black until plasmashell has loaded all of itself and decoded the wallpaper, which
 * takes several seconds on a slow disk. This small program starts as soon as KWin runs and shows a ready-made
 * picture of what the desktop is about to show: Nizho's Ribbon in the light of this hour, and on the first desktop
 * after a start the way it rests before it opens; or the picture that the person chose. It sits above Plasma's
 * desktop window and under everything else, takes no clicks, and ends when the wallpaper says that it is on
 * screen (NizhoShown.qml writes nizho-desktop-shown.ini), or after 25 seconds. Nothing waits for it.
 *
 * It must never show a picture that then changes into another one. So with a slide show, a colour, a kind of file
 * it does not read, screens with different wallpapers, or anything it does not know, it shows nothing and the
 * start is as it was.
 *
 *     nizho-first-picture [--which WxH]    --which: only print what it would show on a screen of this size
 *
 * The light is worked out as the dynamic wallpaper plugin (5.0.1) does it: src/lib/ksunposition.cpp, ksunpath.cpp
 * and dynamicwallpaperengine_solar.cpp, (C) 2020 Vlad Zahorodnii, GPL-3.0-or-later. So this file is
 * SPDX-License-Identifier: GPL-3.0-or-later
 */
#define _GNU_SOURCE
#include "viewporter-client.h"
#include "wlr-layer-shell-client.h"
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <math.h>
#include <poll.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>
#include <jpeglib.h>
#include <png.h>
#include <sys/stat.h>

enum { LONGEST_MS = 25000, MAX_STEPS = 32, MAX_SCREENS = 16 };
#define PLUGIN "com.github.zzag.dynamic"
#define RIBBON "/wallpapers/Nizho-Ribbon/contents/images/"

/* ---- where the sun is ------------------------------------------------------------------------------------ */
typedef struct { double x, y, z; } V;
static V cross(V a, V b) { return (V){a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x}; }
static double dot(V a, V b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
static V add(V a, V b, double k) { return (V){a.x + k * b.x, a.y + k * b.y, a.z + k * b.z}; }
static V unit(V a) { double l = sqrt(dot(a, a)); return l > 0 ? (V){a.x / l, a.y / l, a.z / l} : a; }
static double rad(double d) { return d * M_PI / 180; }
static double deg(double r) { return r * 180 / M_PI; }

typedef struct { double elevation, azimuth; } Sun;

static double obliquity(double c) {
    double seconds = 21.448 - c * (46.815 + c * (0.00059 - c * 0.001813));
    return rad(23.0 + (26.0 + seconds / 60) / 60 + 0.00256 * cos(rad(125.04 - c * 1934.136)));
}
static double anomaly(double c) { return rad(357.52911 + c * (35999.05029 - 0.0001537 * c)); }
static double mean_longitude(double c) {
    double l = fmod(280.46646 + c * (36000.76983 + c * 0.0003032), 360);
    return rad(l < 0 ? l + 360 : l);
}
static double declination(double c) {
    double m = anomaly(c);
    double centre = sin(2 * m) * (0.019993 - c * 0.000101) + sin(m) * (1.914602 - c * (0.004817 + c * 0.000014)) + sin(3 * m) * 0.000289;
    double apparent = mean_longitude(c) + rad(centre) + rad(-0.00569 - 0.00478 * sin(rad(125.04 - c * 1934.136)));
    return asin(sin(obliquity(c)) * sin(apparent));
}
static double equation_of_time(double c) {
    double e = 0.016708634 - c * (0.000042037 + 0.0000001267 * c), m = anomaly(c), l = mean_longitude(c), y = pow(tan(0.5 * obliquity(c)), 2);
    return 4 * deg(y * sin(2 * l) - 2 * e * sin(m) + 4 * e * y * sin(m) * cos(2 * l) - 0.5 * y * y * sin(4 * l) - 1.25 * e * e * sin(2 * m));
}
static double refraction(double e) {
    if (e > 85) return 0;
    double t = tan(rad(e));
    if (e > 5) return (58.1 / t - 0.07 / pow(t, 3) + 0.000086 / pow(t, 5)) / 3600;
    if (e > -0.575) return (1735 + e * (-518.2 + e * (103.4 + e * (-12.79 + e * 0.711)))) / 3600;
    return -20.774 / t / 3600;
}
static Sun sun_at_angle(double c, double lat, double hour_angle) {
    double d = declination(c);
    double zenith = deg(acos(sin(rad(lat)) * sin(d) + cos(rad(lat)) * cos(d) * cos(rad(hour_angle))));
    Sun s = {90 - zenith, NAN};
    s.elevation += refraction(s.elevation);
    double below = cos(rad(lat)) * sin(rad(zenith));
    if (fabs(below) <= 1e-12) return s;
    double a = acos(fmax(-1, fmin(1, (sin(rad(lat)) * cos(rad(zenith)) - sin(d)) / below)));
    s.azimuth = deg(hour_angle < 0 ? M_PI - a : a + M_PI);
    return s;
}
static double julian(double unix_time) { return unix_time / 86400 + 2440587.5; }
static double centuries(double jd) { return (jd - 2451545) / 36525; }
static Sun sun_at(double unix_time, double lat, double lon) {
    double jd = julian(unix_time), c = centuries(jd);
    double minutes = (jd - round(jd) - 0.5) * 1440;
    double angle = fmod(lon + (equation_of_time(c) + minutes - 720) / 4, 360);
    if (angle < -180) angle += 360;
    else if (angle > 180) angle -= 360;
    return sun_at_angle(c, lat, angle);
}
static Sun midnight(double unix_time, double lat, double lon) {
    double noon = round(julian(unix_time));
    noon += (720 - 4 * lon - equation_of_time(centuries(noon))) / 1440 - 0.5;
    return sun_at_angle(centuries(noon + 0.5), lat, -180);
}
static V direction(Sun s) {
    return (V){cos(rad(s.elevation)) * cos(rad(s.azimuth)), cos(rad(s.elevation)) * sin(rad(s.azimuth)), sin(rad(s.elevation))};
}

/* The day's path of the sun, as a circle, and a place on it as a part of the whole round since midnight. */
typedef struct { V centre, normal; double radius; } Path;
static bool path_for(double unix_time, double lat, double lon, Path *p) {
    enum { N = 24 };
    V s[N];
    double day = floor(unix_time / 86400) * 86400;
    *p = (Path){0};
    for (int i = 0; i < N; i++) {
        Sun at = sun_at(day + i * 3600, lat, lon);
        if (isnan(at.elevation) || isnan(at.azimuth)) return false;
        s[i] = direction(at);
        p->centre = add(p->centre, s[i], 1.0 / N);
    }
    for (int i = 0; i < N; i++) {
        V d = add(s[i], p->centre, -1);
        p->radius += sqrt(dot(d, d)) / N;
        if (i) p->normal = add(p->normal, unit(cross(add(s[i - 1], p->centre, -1), d)), 1);
    }
    p->normal = unit(p->normal);
    return fabs(p->normal.x) > 1e-5;
}
static V project(const Path *p, Sun s) {
    V n = unit(cross((V){1, 0, 0}, direction(s)));
    if (dot(n, n) == 0) return (V){0};
    V along = unit(cross(p->normal, n));
    V point = cross(n, along);
    double k = dot(p->normal, p->centre);
    point = (V){point.x * k, point.y * k, point.z * k};
    V delta = add(point, p->centre, -1);
    double b = dot(along, delta), disc = b * b - dot(delta, delta) + p->radius * p->radius;
    if (disc < 0) return (V){0};
    V one = add(point, along, -b - sqrt(disc)), two = add(point, along, -b + sqrt(disc));
    if (fabs(s.elevation) <= 1e-12) return (s.azimuth < 180) == (one.y < two.y) ? two : one;
    return (s.elevation < 0) == (one.z < two.z) ? one : two;
}
static double progress(const Path *p, Sun night, Sun s) {
    V a = unit(add(project(p, night), p->centre, -1)), b = unit(add(project(p, s), p->centre, -1));
    double angle = atan2(dot(p->normal, cross(a, b)), dot(a, b));
    return (angle < 0 ? angle + 2 * M_PI : angle) / (2 * M_PI);
}

/* ---- which two pictures, and how much of the second ------------------------------------------------------ */
typedef struct { double at; int fade, picture; double elevation, azimuth, time; } Step;
typedef struct { int a, b; double blend; } Light;

static int by_time(const void *a, const void *b) {
    double d = ((const Step *)a)->at - ((const Step *)b)->at;
    return d < 0 ? -1 : d > 0;
}
static double span(double from, double to) { return to < from ? 1 - from + to : to - from; }
static double blend_factor(double from, double to, double now) {
    double rf = 1 - from, rt = 1 - to, whole = span(from, to), gone = span(from, now);
    if ((rf < from) != (rt < to)) {
        if (rf < to) {
            double t = span(from, rf);
            return gone < t ? 0 : (gone - t) / (whole - t);
        }
        if (from < rt) {
            double t = span(from, rt);
            return t < gone ? 1 : gone / t;
        }
    }
    return gone / whole;
}
/* DIR/schedule: a line per step of the wallpaper's day: elevation azimuth fade(0|1) time(part of a day) picture */
static bool light_now(const char *dir, double now, double lat, double lon, Light *out) {
    char name[512];
    Step s[MAX_STEPS];
    int n = 0;
    snprintf(name, sizeof name, "%s/schedule", dir);
    FILE *f = fopen(name, "re");
    if (!f) return false;
    while (n < MAX_STEPS && fscanf(f, "%lf %lf %d %lf %d", &s[n].elevation, &s[n].azimuth, &s[n].fade, &s[n].time, &s[n].picture) == 5) n++;
    fclose(f);
    if (!n) return false;
    Path p;
    Sun night = midnight(now, lat, lon);
    double at;
    if (!isnan(night.azimuth) && path_for(now, lat, lon, &p)) {
        for (int i = 0; i < n; i++) s[i].at = progress(&p, night, (Sun){s[i].elevation, s[i].azimuth});
        at = progress(&p, night, sun_at(now, lat, lon));
    } else {
        time_t t = (time_t)now;
        struct tm l;
        localtime_r(&t, &l);
        for (int i = 0; i < n; i++) s[i].at = s[i].time;
        at = (l.tm_hour * 3600 + l.tm_min * 60 + l.tm_sec) / 86400.0;
    }
    qsort(s, (size_t)n, sizeof *s, by_time);
    int next = 0;
    while (next < n && s[next].at <= at) next++;
    next %= n;
    const Step *cur = &s[(next + n - 1) % n];
    out->a = cur->picture;
    out->b = s[next].picture;
    out->blend = cur->fade ? blend_factor(cur->at, s[next].at, at) : 0;
    return true;
}

/* ---- what this account's desktop shows -------------------------------------------------------------------- */
typedef struct {
    int screens;                /* that it is saved for, 0: a new account */
    bool ribbon, opens;
    char image[1024];           /* "" when there is nothing to show */
    double lat, lon;            /* 0 0 when no place is known, as in the plugin's own settings */
    int fill;
} Desk;

static FILE *config(const char *name) {
    char p[1024];
    const char *c = getenv("XDG_CONFIG_HOME"), *h = getenv("HOME");
    if (c && *c) snprintf(p, sizeof p, "%s/%s", c, name);
    else snprintf(p, sizeof p, "%s/.config/%s", h ? h : "", name);
    return fopen(p, "re");
}
/* One value of a KDE settings file, "" when it is not there. */
static void value(const char *file, const char *group, const char *key, char *out, size_t size) {
    char line[2048];
    bool in = false;
    size_t k = strlen(key);
    out[0] = 0;
    FILE *f = config(file);
    if (!f) return;
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\r\n")] = 0;
        if (line[0] == '[') in = !strcmp(line, group);
        else if (in && !strncmp(line, key, k) && line[k] == '=') snprintf(out, size, "%s", line + k + 1);
    }
    fclose(f);
}
static bool same(const Desk *a, const Desk *b) {
    return a->ribbon == b->ribbon && a->opens == b->opens && a->fill == b->fill && a->lat == b->lat && a->lon == b->lon
        && !strcmp(a->image, b->image);
}
/* Every desktop that belongs to a screen must show the same, or there is no telling which one comes up where. */
static Desk read_desk(void) {
    enum { MOST = 64 };
    static struct One { int id, screen; bool desktop, picture; Desk d; } c[MOST];
    Desk none = {.screens = 1}, d = {0};
    char line[2048], rest[256];
    int n = 0;
    struct One *in = NULL;
    enum { OTHER, ITSELF, MOVING, STILL } part = OTHER;
    FILE *f = config("plasma-org.kde.plasma.desktop-appletsrc");
    while (f && fgets(line, sizeof line, f)) {
        line[strcspn(line, "\r\n")] = 0;
        if (line[0] == '[') {
            int id;
            part = OTHER;
            rest[0] = 0;
            if (sscanf(line, "[Containments][%d]%255s", &id, rest) < 1) continue;
            if (!rest[0]) part = ITSELF;
            else if (!strcmp(rest, "[Wallpaper][" PLUGIN "][General]")) part = MOVING;
            else if (!strcmp(rest, "[Wallpaper][org.kde.image][General]")) part = STILL;
            else continue;
            for (in = c; in < c + n && in->id != id; in++) { }
            if (in == c + MOST) return none;
            if (in == c + n) *in = (struct One){.id = id, .screen = -1, .d = {.fill = 2, .opens = true}}, n++;
            continue;
        }
        char *v = strchr(line, '=');
        if (!v || part == OTHER) continue;
        *v++ = 0;
        if (part == ITSELF) {
            if (!strcmp(line, "lastScreen")) in->screen = atoi(v);
            else if (!strcmp(line, "plugin")) in->desktop = !strcmp(v, "org.kde.plasma.folder") || !strcmp(v, "org.kde.desktopcontainment");
            else if (!strcmp(line, "wallpaperplugin")) in->d.ribbon = !strcmp(v, PLUGIN), in->picture = in->d.ribbon || !strcmp(v, "org.kde.image");
        } else if (part == (in->d.ribbon ? MOVING : STILL)) {       /* Plasma writes the desktop itself before its settings */
            if (!strcmp(line, "Image")) {
                if (strlen(v) >= sizeof in->d.image) return none;
                snprintf(in->d.image, sizeof in->d.image, "%.*s", (int)sizeof in->d.image - 1, v);
            } else if (!strcmp(line, "FillMode")) in->d.fill = atoi(v);
            else if (part == STILL) continue;
            else if (!strcmp(line, "NizhoReveal")) in->d.opens = strcmp(v, "false") != 0;
            else if (!strcmp(line, "AutoDetectLocation") && !strcmp(v, "true")) return none;      /* asks for the place, later */
            else if (!strcmp(line, "ManualLatitude")) in->d.lat = strtod(v, NULL);
            else if (!strcmp(line, "ManualLongitude")) in->d.lon = strtod(v, NULL);
        }
    }
    if (f) fclose(f);
    unsigned seen = 0;
    for (struct One *o = c; o < c + n; o++) {
        if (!o->desktop || o->screen < 0 || o->screen > 31) continue;
        if (!o->picture || !o->d.image[0] || o->d.fill != 2 || (seen && !same(&o->d, &d))) return none;
        d = o->d;
        seen |= 1u << o->screen;
    }
    d.screens = __builtin_popcount(seen);
    if (!seen) {            /* a new account: system/nizho-layout.js does the same, from what nizho-wallpaper found and chose */
        char lat[64], lon[64];
        d = (Desk){.ribbon = true, .fill = 2, .opens = true};
        value("nizhowallpaperrc", "[Default]", "Image", d.image, sizeof d.image);
        if (strcmp(d.image, "file:///usr/share" RIBBON "dynamic.avif#emerald")) snprintf(d.image, sizeof d.image, "file:///usr/share" RIBBON "dynamic.avif");
        value("nizhowallpaperrc", "[Location]", "Latitude", lat, sizeof lat);
        value("nizhowallpaperrc", "[Location]", "Longitude", lon, sizeof lon);
        if (*lat && *lon) d.lat = strtod(lat, NULL), d.lon = strtod(lon, NULL);
    }
    return d;
}

/* The folder with the ready-made pictures: "dynamic", or "emerald-waves" (as wallpapers/dynamic/patch-location.py maps the name). */
static bool made_for(const char *image, char *dir, size_t size) {
    const char *base = getenv("NIZHO_FIRST_DIR"), *r = strstr(image, RIBBON), *name;
    if (!r) return false;
    r += strlen(RIBBON);
    if (!strcmp(r, "dynamic.avif")) name = "dynamic";
    else if (!strcmp(r, "dynamic.avif#emerald") || !strcmp(r, "emerald-waves.avif")) name = "emerald-waves";
    else return false;
    snprintf(dir, size, "%s/%s", base ? base : "/usr/share/nizho/first", name);
    return access(dir, R_OK) == 0;
}
/* The file behind a picture chosen in Plasma or Settings; from a wallpaper package the one Plasma takes for this size
 * (wallpapers/image/plugin/finder/packagefinder.cpp). */
static bool file_for(const char *image, int w, int h, char *out, size_t size) {
    char path[1024], dir[1100];
    size_t n = 0;
    if (!strncmp(image, "file://", 7)) {
        for (const char *s = image + 7; *s && n < sizeof path - 1; s++) {
            unsigned c;
            if (*s == '%' && sscanf(s + 1, "%2x", &c) == 1 && c) path[n++] = (char)c, s += 2;
            else if (strchr("?#\\", *s)) return false;
            else path[n++] = *s;
        }
        path[n] = 0;
    } else if (image[0] == '/' && !strpbrk(image, "#\\")) snprintf(path, sizeof path, "%s", image);
    else return false;
    struct stat st;
    if (stat(path, &st)) return false;
    if (S_ISREG(st.st_mode)) return snprintf(out, size, "%s", path) < (int)size;
    snprintf(dir, sizeof dir, "%s/contents/images_dark", path);     /* changes with the look, or with the sun */
    if (!access(dir, F_OK)) return false;
    snprintf(dir, sizeof dir, "%s/contents/images", path);
    DIR *d = opendir(dir);
    if (!d) return false;
    double best = INFINITY;
    out[0] = 0;
    for (struct dirent *e; (e = readdir(d)); ) {
        int cw, ch, end = 0;
        if (sscanf(e->d_name, "%dx%d%n", &cw, &ch, &end) != 2 || e->d_name[end] != '.' || cw <= 0 || ch <= 0) continue;
        double wider = cw - w, off = fabs((double)cw / ch - (double)w / h) * 25000 + (wider >= 0 ? wider : -2 * wider);
        if (off == best) out[0] = 0;        /* two that fit alike: no telling */
        else if (off < best && snprintf(out, size, "%s/%s", dir, e->d_name) < (int)size) best = off;
    }
    closedir(d);
    return out[0] != 0;
}

/* ---- the picture -------------------------------------------------------------------------------------------- */
typedef struct { uint8_t *pixels; int w, h; } Picture;      /* rows of B, G, R, 255 */
struct jpeg_stop { struct jpeg_error_mgr m; jmp_buf back; };
static void stop(j_common_ptr c) { longjmp(((struct jpeg_stop *)c->err)->back, 1); }
static void quiet(j_common_ptr c) { (void)c; }

/* A photo that has to be turned (Exif orientation other than 1): Plasma's reader turns it, this one does not. */
static bool turned(const struct jpeg_decompress_struct *c) {
    for (jpeg_saved_marker_ptr m = c->marker_list; m; m = m->next) {
        const uint8_t *d = m->data;
        size_t n = m->data_length;
        if (m->marker != JPEG_APP0 + 1 || n < 14 || memcmp(d, "Exif\0", 6)) continue;
        bool little = d[6] == 'I';
        #define N2(p) (little ? d[p] | d[(p) + 1] << 8 : d[p] << 8 | d[(p) + 1])
        #define N4(p) (little ? (size_t)N2(p) | (size_t)N2((p) + 2) << 16 : (size_t)N2(p) << 16 | (size_t)N2((p) + 2))
        size_t at = 6 + N4(10);
        if (at + 2 > n) continue;
        int tags = N2(at);
        for (at += 2; tags-- && at + 12 <= n; at += 12) if (N2(at) == 0x0112) return N2(at + 8) != 1;
        #undef N2
        #undef N4
    }
    return false;
}
/* A small file can say that it holds a huge picture. What it would take is worked out from its header, before anything
 * is unpacked: up to 8K (33 million dots) each picture, and 200 MB for a photo that is stored in several passes, which
 * has to be in memory whole before it can be made smaller. */
static bool fits(size_t w, size_t h) { return w > 0 && h > 0 && w <= 8192 && h <= 8192 && w * h <= 40000000; }
static bool light(const struct jpeg_decompress_struct *c) {
    size_t dots = (size_t)c->image_width * c->image_height;
    return dots <= 200000000 && (!jpeg_has_multiple_scans((j_decompress_ptr)c) || dots * (size_t)c->num_components * 2 <= 200000000);
}
/* W, H: the screen; a larger photo is read at the next eighth that still covers it. 0: as it is. */
static bool read_jpeg(const char *file, int w, int h, Picture *out) {
    struct jpeg_decompress_struct c;
    struct jpeg_stop e;
    FILE *f = fopen(file, "rbe");
    if (!f) return false;
    uint8_t *volatile mem = NULL;
    c.err = jpeg_std_error(&e.m);
    e.m.error_exit = stop;
    e.m.output_message = quiet;
    if (setjmp(e.back)) {
        jpeg_destroy_decompress(&c);
        free(mem);
        fclose(f);
        return false;
    }
    jpeg_create_decompress(&c);
    jpeg_stdio_src(&c, f);
    jpeg_save_markers(&c, JPEG_APP0 + 1, 0xffff);
    jpeg_read_header(&c, TRUE);
    if (turned(&c) || c.num_components == 4 || !light(&c)) stop((j_common_ptr)&c);
    c.out_color_space = JCS_EXT_BGRA;
    c.scale_denom = 8;
    c.scale_num = 8;
    while (w && c.scale_num > 1 && (long)c.image_width * (c.scale_num - 1) >= 8L * w && (long)c.image_height * (c.scale_num - 1) >= 8L * h) c.scale_num--;
    jpeg_calc_output_dimensions(&c);
    if (!fits(c.output_width, c.output_height)) stop((j_common_ptr)&c);
    jpeg_start_decompress(&c);
    out->w = (int)c.output_width;
    out->h = (int)c.output_height;
    mem = malloc((size_t)out->w * 4 * (size_t)out->h);
    if (!mem) stop((j_common_ptr)&c);
    while (c.output_scanline < c.output_height) {
        JSAMPROW row = mem + (size_t)c.output_scanline * (size_t)out->w * 4;
        jpeg_read_scanlines(&c, &row, 1);
    }
    jpeg_finish_decompress(&c);
    jpeg_destroy_decompress(&c);
    fclose(f);
    out->pixels = mem;
    return true;
}
static bool read_png(const char *file, Picture *out) {
    png_image p = {.version = PNG_IMAGE_VERSION};
    if (!png_image_begin_read_from_file(&p, file)) return false;
    bool plain = !(p.format & PNG_FORMAT_FLAG_LINEAR) && fits(p.width, p.height);       /* not 16 bits a colour */
    p.format = PNG_FORMAT_BGRA;
    uint8_t *mem = plain ? malloc(PNG_IMAGE_SIZE(p)) : NULL;
    if (!mem || !png_image_finish_read(&p, NULL, mem, 0, NULL)) {
        png_image_free(&p);
        free(mem);
        return false;
    }
    for (size_t i = 3; i < PNG_IMAGE_SIZE(p); i += 4)
        if (mem[i] != 255) return free(mem), false;     /* Plasma shows a colour behind it */
    *out = (Picture){mem, (int)p.width, (int)p.height};
    return true;
}
static bool read_any(const char *file, int w, int h, Picture *out) {
    uint8_t head[8] = {0};
    FILE *f = fopen(file, "rbe");
    if (!f) return false;
    size_t n = fread(head, 1, sizeof head, f);
    fclose(f);
    if (n == 8 && !png_sig_cmp(head, 0, 8)) return read_png(file, out);
    return n == 8 && head[0] == 0xff && head[1] == 0xd8 && read_jpeg(file, w, h, out);
}
static bool read_light(const char *dir, Light l, bool rests, Picture *out) {
    char file[600];
    Picture second;
    snprintf(file, sizeof file, "%s/%d%s.jpg", dir, l.a, rests ? "-rest" : "");
    if (!read_jpeg(file, 0, 0, out)) return false;
    int k = (int)lround(l.blend * 256);
    if (l.a == l.b || k <= 0) return true;
    snprintf(file, sizeof file, "%s/%d%s.jpg", dir, l.b, rests ? "-rest" : "");
    if (!read_jpeg(file, 0, 0, &second)) return false;
    if (second.w != out->w || second.h != out->h) return false;
    for (size_t i = 0, n = (size_t)out->w * 4 * (size_t)out->h; i < n; i++) out->pixels[i] = (uint8_t)((out->pixels[i] * (256 - k) + second.pixels[i] * k + 128) >> 8);
    free(second.pixels);
    return true;
}

/* ---- on the screens --------------------------------------------------------------------------------------- */
static struct wl_compositor *compositor;
static struct wl_shm *shm;
static struct wp_viewporter *viewporter;
static struct zwlr_layer_shell_v1 *shell;
static int screens, gone;
static struct Screen {
    struct wl_output *output;
    struct wl_surface *surface;
    struct wp_viewport *view;
    struct zwlr_layer_surface_v1 *layer;
    struct wl_buffer *buffer;
    int w, h, turn;             /* in pixels */
    int pic_w, pic_h;
    char file[1200];
} screen[MAX_SCREENS];

static void configure(void *data, struct zwlr_layer_surface_v1 *layer, uint32_t serial, uint32_t w, uint32_t h) {
    struct Screen *s = data;
    zwlr_layer_surface_v1_ack_configure(layer, serial);
    if (!w || !h) return;
    /* scaled and cropped, like the wallpaper */
    double k = fmin((double)s->pic_w / w, (double)s->pic_h / h), cw = w * k, ch = h * k;
    wp_viewport_set_source(s->view, wl_fixed_from_double((s->pic_w - cw) / 2), wl_fixed_from_double((s->pic_h - ch) / 2),
                           wl_fixed_from_double(cw), wl_fixed_from_double(ch));
    wp_viewport_set_destination(s->view, (int32_t)w, (int32_t)h);
    wl_surface_attach(s->surface, s->buffer, 0, 0);
    wl_surface_damage(s->surface, 0, 0, INT32_MAX, INT32_MAX);
    wl_surface_commit(s->surface);
}
static void closed(void *data, struct zwlr_layer_surface_v1 *layer) {
    struct Screen *s = data;
    zwlr_layer_surface_v1_destroy(layer);
    wp_viewport_destroy(s->view);
    wl_surface_destroy(s->surface);
    gone++;
}
static const struct zwlr_layer_surface_v1_listener layer_events = { configure, closed };

static void geometry(void *d, struct wl_output *o, int32_t x, int32_t y, int32_t mw, int32_t mh, int32_t sub, const char *make, const char *model, int32_t turn) {
    (void)o; (void)x; (void)y; (void)mw; (void)mh; (void)sub; (void)make; (void)model;
    ((struct Screen *)d)->turn = turn;
}
static void mode(void *d, struct wl_output *o, uint32_t flags, int32_t w, int32_t h, int32_t hz) {
    (void)o; (void)hz;
    if (flags & WL_OUTPUT_MODE_CURRENT) ((struct Screen *)d)->w = w, ((struct Screen *)d)->h = h;
}
static const struct wl_output_listener output_events = { .geometry = geometry, .mode = mode };

static void global(void *d, struct wl_registry *r, uint32_t name, const char *iface, uint32_t version) {
    (void)d; (void)version;
    if (!strcmp(iface, wl_compositor_interface.name)) compositor = wl_registry_bind(r, name, &wl_compositor_interface, 1);
    else if (!strcmp(iface, wl_shm_interface.name)) shm = wl_registry_bind(r, name, &wl_shm_interface, 1);
    else if (!strcmp(iface, wp_viewporter_interface.name)) viewporter = wl_registry_bind(r, name, &wp_viewporter_interface, 1);
    else if (!strcmp(iface, zwlr_layer_shell_v1_interface.name)) shell = wl_registry_bind(r, name, &zwlr_layer_shell_v1_interface, 1);
    else if (!strcmp(iface, wl_output_interface.name) && screens < MAX_SCREENS) {
        screen[screens].output = wl_registry_bind(r, name, &wl_output_interface, 1);
        wl_output_add_listener(screen[screens].output, &output_events, &screen[screens]);
        screens++;
    }
}
static void removed(void *d, struct wl_registry *r, uint32_t name) { (void)d; (void)r; (void)name; }
static const struct wl_registry_listener registry_events = { global, removed };

/* The picture in memory shared with KWin. With alpha, though it is solid: KWin would neither draw a desktop window that
 * is covered nor tell it to go on, and then the wallpaper could never say that it is there. */
static struct wl_buffer *share(Picture p) {
    size_t size = (size_t)p.w * 4 * (size_t)p.h;
    int mem = memfd_create("nizho-first-picture", MFD_CLOEXEC);
    if (mem < 0 || ftruncate(mem, (off_t)size) < 0) return NULL;
    void *to = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, mem, 0);
    if (to == MAP_FAILED) return NULL;
    memcpy(to, p.pixels, size);
    munmap(to, size);
    struct wl_shm_pool *pool = wl_shm_create_pool(shm, mem, (int32_t)size);
    struct wl_buffer *b = wl_shm_pool_create_buffer(pool, 0, p.w, p.h, p.w * 4, WL_SHM_FORMAT_ARGB8888);
    wl_shm_pool_destroy(pool);
    close(mem);
    return b;
}

static long now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000L + t.tv_nsec / 1000000;
}

int main(int argc, char **argv) {
    const char *run = getenv("XDG_RUNTIME_DIR"), *at = getenv("NIZHO_FIRST_NOW");
    char dir[512] = "", mark[512], line[256];
    int ask_w = 0, ask_h = 0;
    if (argc > 1 && (argc != 3 || strcmp(argv[1], "--which") || sscanf(argv[2], "%dx%d", &ask_w, &ask_h) != 2 || ask_w <= 0 || ask_h <= 0))
        return fputs("usage: nizho-first-picture [--which WxH]\n", stderr), 2;
    if (!run) return 0;

    Desk d = read_desk();
    Light l = {0};
    bool rests = false, ok = d.image[0] != 0;
    if (ok && d.ribbon) {
        ok = made_for(d.image, dir, sizeof dir) && light_now(dir, at ? strtod(at, NULL) : (double)time(NULL), d.lat, d.lon, &l);
        /* Does it open? The note is written before every session, animations can be off (kdeglobals), and so can the opening. */
        snprintf(mark, sizeof mark, "%s/nizho-start.ini", run);
        FILE *f = fopen(mark, "re");
        while (f && fgets(line, sizeof line, f)) if (!strncmp(line, "play=true", 9)) rests = d.opens;
        if (f) fclose(f);
        value("kdeglobals", "[KDE]", "AnimationDurationFactor", line, sizeof line);
        if (*line && strtod(line, NULL) <= 0) rests = false;
    }
    if (ask_w) {
        Picture p;
        if (ok && !d.ribbon) ok = file_for(d.image, ask_w, ask_h, screen[0].file, sizeof screen[0].file) && read_any(screen[0].file, ask_w, ask_h, &p);
        if (!ok) puts("nothing");
        else if (d.ribbon) printf("%s %d %d %.3f%s\n", dir, l.a, l.b, l.blend, rests ? " rests" : "");
        else printf("%s at %dx%d\n", screen[0].file, p.w, p.h);
        return 0;
    }
    if (!ok) return 0;

    snprintf(mark, sizeof mark, "%s/nizho-desktop-shown.ini", run);
    int watch = inotify_init1(IN_CLOEXEC | IN_NONBLOCK);
    if (watch < 0 || inotify_add_watch(watch, run, IN_CREATE | IN_MOVED_TO) < 0) return 1;
    if (access(mark, F_OK) == 0) return 0;      /* Plasma was faster */

    struct wl_display *display = wl_display_connect(NULL);
    if (!display) return 1;
    wl_registry_add_listener(wl_display_get_registry(display), &registry_events, NULL);
    if (wl_display_roundtrip(display) < 0 || wl_display_roundtrip(display) < 0 || !compositor || !shm || !viewporter || !shell || !screens) return 1;
    if (d.screens && screens > d.screens) return 0;     /* a screen it was never saved for */

    Picture p = {0};
    for (int i = 0; i < screens; i++) {
        struct Screen *s = &screen[i], *old = screen;
        if (!s->w || !s->h) return 0;
        if (s->turn & 1) { int w = s->w; s->w = s->h, s->h = w; }
        if (!d.ribbon && !file_for(d.image, s->w, s->h, s->file, sizeof s->file)) return 0;
        while (old < s && (strcmp(old->file, s->file) || (!d.ribbon && (old->w != s->w || old->h != s->h)))) old++;
        if (old == s) {
            if (!(d.ribbon ? read_light(dir, l, rests, &p) : read_any(s->file, s->w, s->h, &p))) return 0;
            s->buffer = share(p);
            free(p.pixels);
            if (!s->buffer) return 1;
            s->pic_w = p.w, s->pic_h = p.h;
        } else s->buffer = old->buffer, s->pic_w = old->pic_w, s->pic_h = old->pic_h;
    }
    struct wl_region *nowhere = wl_compositor_create_region(compositor);
    for (int i = 0; i < screens; i++) {
        struct Screen *s = &screen[i];
        s->surface = wl_compositor_create_surface(compositor);
        s->view = wp_viewporter_get_viewport(viewporter, s->surface);
        s->layer = zwlr_layer_shell_v1_get_layer_surface(shell, s->surface, s->output, ZWLR_LAYER_SHELL_V1_LAYER_BOTTOM, "splash");     /* KWin shrinks and fades any other window that goes */
        zwlr_layer_surface_v1_add_listener(s->layer, &layer_events, s);
        zwlr_layer_surface_v1_set_anchor(s->layer, 15);
        zwlr_layer_surface_v1_set_exclusive_zone(s->layer, -1);
        wl_surface_set_input_region(s->surface, nowhere);
        wl_surface_commit(s->surface);
    }
    long end = now_ms() + LONGEST_MS;
    while (gone < screens && now_ms() < end && access(mark, F_OK) != 0) {
        struct pollfd w[2] = { { wl_display_get_fd(display), POLLIN, 0 }, { watch, POLLIN, 0 } };
        char events[4096];
        long left = end - now_ms();
        wl_display_flush(display);
        if (poll(w, 2, (int)(left > 0 ? left : 0)) < 0 && errno != EINTR) break;
        if (w[1].revents) while (read(watch, events, sizeof events) > 0) { }
        if (w[0].revents && wl_display_dispatch(display) < 0) return 0;
    }
    /* With several screens the others follow within a moment. */
    if (screens > 1) usleep(400000);
    wl_display_disconnect(display);
    return 0;
}
