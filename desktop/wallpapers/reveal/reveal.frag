#version 440
// The Ribbon opens strand by strand, from a low fold. Every output pixel is a pixel of the wallpaper that is on screen,
// moved only up or down: in each column the two strands (the grey shape and the ribbon) are stacked from the bottom of
// the screen, each one grows from its fold to its own height, front strand first, and the light and the sky above take
// the room that is left. It is the same for every picture of the Ribbon, by day and by night. No layer pictures, so nothing can double or leave a hole, and at the end every pixel is at home.
// Rebuild reveal.frag.qsb with build-shader.sh after any change.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float time;      // seconds since it began to open
    float stagger;   // between one strand and the next
    float grow;      // how long one strand takes
    float spread;    // how long the opening takes to run across the screen
    float outward;   // 1: from the middle to both sides ("expand"); 0: left to right ("wave")
    vec4 crop;       // the part of the 16:9 artwork on screen: x, y, width, height (fractions of it)
    float pixel;     // one device pixel, as a fraction of the height
    float dim;       // darkens the resting picture; clears while it opens
    float fade;      // how long that takes, in seconds
} u;

layout(binding = 1) uniform sampler2D source;   // the wallpaper as it is on screen
layout(binding = 2) uniform sampler2D edges;    // 1024 x 2, see make-edges.py

float edgeTexel(float col, float row) {
    vec2 c = texture(edges, vec2((col + 0.5) / 1024.0, (row + 0.5) / 2.0)).rg;
    return 1.5 * (c.r * 65280.0 + c.g * 255.0) / 65535.0;
}

// Height of one edge in this column, as a fraction of the screen (0 top, 1 bottom).
float edgeAt(float artX, float row) {
    float x = clamp(artX * 1024.0 - 0.5, 0.0, 1023.0);
    float c = floor(x);
    float v = mix(edgeTexel(c, row), edgeTexel(min(c + 1.0, 1023.0), row), x - c);
    return max((v - u.crop.y) / u.crop.w, 0.0);
}

// A strand's height, with the corner rounded off where two edges cross or one leaves the screen. It
// only shapes the motion: once a strand is fully open, every pixel is at home whatever this returns.
float footHeight(float d, float k) {
    if (d >= k)
        return d;
    return d <= -k ? 0.0 : (d + k) * (d + k) / (4.0 * k);
}

const float FOLD = 0.45;    // how far each strand is open while it rests

float opened(float turn, float x) {
    // from the middle outwards, rounded at the middle so the opening strand has no point there
    float c = 2.0 * (x - 0.5);
    float along = mix(x, sqrt(c * c + 0.09) - 0.3, u.outward);
    float k = clamp((u.time - turn * u.stagger - along * u.spread) / u.grow, 0.0, 1.0);
    // Leaves the fold from a standstill and settles the same way: no jump at either end.
    return k * k * k * (k * (6.0 * k - 15.0) + 10.0);
}

// One pixel of the artwork, by its place in the 16:9 picture.
vec3 art(float x, float y) {
    return texture(source, clamp((vec2(x, y) - u.crop.xy) / u.crop.zw, 0.002, 0.998)).rgb;
}

// sky:begin
vec3 skyAt(float x, float y) {
    vec3 a = vec3(1.0, x, y);
    vec3 b = vec3(x * x, x * y, y * y);
    vec3 c = vec3(0.0);
    c += art(0.06, 0.04) * (dot(a, vec3(1.04901, -2.88295, -3.38756)) + dot(b, vec3(1.98108, 2.89584, 1.02061)));
    c += art(0.30, 0.04) * (dot(a, vec3(0.32532, 0.12528, -1.77682)) + dot(b, vec3(-0.44029, 0.13155, 1.75731)));
    c += art(0.50, 0.04) * (dot(a, vec3(-0.01171, 1.26245, -0.78377)) + dot(b, vec3(-1.15303, -1.87143, 1.76050)));
    c += art(0.70, 0.04) * (dot(a, vec3(-0.10689, 1.15445, -0.10822)) + dot(b, vec3(-0.67934, -3.60113, 1.20849)));
    c += art(0.94, 0.04) * (dot(a, vec3(0.09815, -0.61877, 0.28335)) + dot(b, vec3(1.45516, -5.31605, -0.18679)));
    c += art(0.06, 0.22) * (dot(a, vec3(0.21450, -1.10032, 2.15364)) + dot(b, vec3(0.97883, -1.96665, -4.93933)));
    c += art(0.20, 0.22) * (dot(a, vec3(-0.10063, 0.35055, 1.63102)) + dot(b, vec3(-0.55518, 1.38769, -2.35033)));
    c += art(0.36, 0.12) * (dot(a, vec3(-0.07534, 0.87411, 0.69242)) + dot(b, vec3(-1.08663, 1.46209, -2.00903)));
    c += art(0.52, 0.10) * (dot(a, vec3(-0.18766, 1.31384, 0.49146)) + dot(b, vec3(-1.34889, 1.22556, -0.82444)));
    c += art(0.75, 0.10) * (dot(a, vec3(-0.16665, 0.65329, 0.37329)) + dot(b, vec3(-0.51824, 2.03753, -0.44174)));
    c += art(0.94, 0.12) * (dot(a, vec3(0.09899, -1.30265, -0.37330)) + dot(b, vec3(1.30572, 5.87744, -0.21550)));
    c += art(0.06, 0.34) * (dot(a, vec3(-0.13711, 0.17071, 0.80449)) + dot(b, vec3(0.06082, -2.26245, 5.22024)));
    return c;
}
// sky:end

// The strands' resting edges and where each stands now, for this column.
float rest[2];
float top[2];       // resting edge, never below the strand in front
float now[2];       // edge now
float grown[2];
float light[2];     // how far the two lights above the ribbon are up

// Which row of the wallpaper belongs at screen row y inside the strands, and how squeezed
// the picture is there. Above them: skyRow is the resting row that sits on their outline.
float outline;      // where that outline is now
float skyRow;       // and the row of the wallpaper that belongs on it
float rowAt(float y, out float rate) {
    for (int i = 0; i < 2; ++i) {
        if (y >= now[i]) {
            rate = 1.0 / grown[i];
            float below = i == 0 ? 1.0 : top[i - 1];
            float base = i == 0 ? 1.0 : now[i - 1];
            if (y < base)
                return top[i] + (y - now[i]) / grown[i];
        }
    }
    // not in a strand (the caller paints the sky here), or in one found above
    rate = 1.0;
    return -1.0;
}

// A squeezed strand would shimmer along its thin rim: average the rows it covers. The reach is zero
// when nothing is squeezed.
vec4 rows(float x, float sy, float rate) {
    float reach = clamp(rate - 1.0, 0.0, 6.0) * u.pixel;
    vec4 colour = vec4(0.0);
    for (int j = 0; j < 4; ++j)
        colour += texture(source, vec2(x, clamp(sy + (float(j) - 1.5) * 0.25 * reach, 0.0, 1.0)));
    return colour * 0.25;
}

// Smoothly never more than m.
float upTo(float v, float m) {
    float h = clamp(0.5 + (v - m) / 0.3, 0.0, 1.0);
    return mix(v, m, h) - 0.15 * h * (1.0 - h);
}

// The picture at screen row y: the strands, and over them the sky.
vec3 pick(float x, float y) {
    float rate;
    if (y >= outline) {
        float sy = rowAt(y, rate);
        if (sy >= 0.0)
            return rows(x, sy, rate).rgb;
    }

    float artX = u.crop.x + x * u.crop.z;
    float artY = u.crop.y + y * u.crop.w;
    float d = max(outline - y, 0.0);
    vec3 near = texture(source, vec2(x, clamp(skyRow - d, 0.0, 1.0))).rgb;
    // Above the ribbon there is light, not sheets: the glow rides on the bright edge and its reach grows softly upwards
    // until the whole sky is the picture's own.
    float reach = 0.04 + 0.22 * light[0] + 3.2 * light[1] * light[1] * light[1] * light[1];
    float glow = (1.0 - smoothstep(0.3 * reach, reach, d))
                 * smoothstep(0.1, 0.4, grown[1]);      // no glow before its strand is there
    return mix(skyAt(artX, upTo(artY, 0.22)), near, glow);
}

void main() {
    float x = qt_TexCoord0.x;
    float y = qt_TexCoord0.y;
    float artX = u.crop.x + x * u.crop.z;

    rest[0] = edgeAt(artX, 0.0);
    rest[1] = edgeAt(artX, 1.0);

    float below = 1.0;      // where the strand in front rests
    float base = 1.0;       // where it is now
    for (int i = 0; i < 2; ++i) {
        float th = min(footHeight(below - rest[i], i == 0 ? 0.20 : 0.12), below);
        below -= th;
        float p = opened(float(i), x);
        // In "expand" the front strand rises as one piece, so it stays a smooth curve; the others open
        // over it.
        if (i == 0)
            p = opened(0.0, mix(x, 0.5, u.outward));
        // Folded, every strand already shows: this is the picture the lock screen rests on.
        p = mix(FOLD, 1.0, p);
        grown[i] = p;
        base -= th * p;
        top[i] = below;
        now[i] = base;
    }
    for (int i = 0; i < 2; ++i)
        light[i] = mix(FOLD, 1.0, opened(float(i + 2), x));
    outline = now[1];
    skyRow = mix(top[0], top[1], smoothstep(0.0, 0.3, grown[1]));

    // Two rows per pixel only near a strand's outline, so it stays smooth while it moves.
    bool near = false;
    for (int i = 0; i < 2; ++i) {
        if (abs(y - now[i]) < u.pixel && grown[i] < 0.999)
            near = true;
    }
    vec3 colour = near ? 0.5 * (pick(x, y - 0.25 * u.pixel) + pick(x, y + 0.25 * u.pixel))
                       : pick(x, y);

    // The picture comes up from the lock screen's darkening, so the first frame is the lock's picture.
    colour *= 1.0 - u.dim * (1.0 - smoothstep(0.0, u.fade, u.time));
    // half a level of noise while the picture is filled in, so the smooth sky does not step
    float grain = fract(sin(dot(qt_TexCoord0, vec2(12.9898, 78.233))) * 43758.5453) - 0.5;
    colour += grain / 255.0 * (1.0 - step(0.9999, light[1]));
    fragColor = vec4(colour, 1.0) * u.qt_Opacity;
}
