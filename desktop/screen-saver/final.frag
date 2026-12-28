#version 440
// SPDX-License-Identifier: GPL-3.0-or-later
// The full-size pass: scales the colour passes up (bicubic, as Pillow does it in reference.py),
// puts the faces through their masks, turns linear light into sRGB and dithers.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 screen;            // size of the screen in pixels
    vec2 boxOrigin;         // top left corner of the mark box, whole pixels (drift included)
    vec2 boxSize;           // size of the mark box in pixels
    vec2 bgGrid;            // size of the background pass
    vec2 faceGrid;          // size of each face pass
    vec4 shown;             // how much of each face shows: right, left, under, top
    float rise;             // how much of the picture is there: 0 = the desktop shows, 1 = all
    float brightness;
    float dither;           // 0 or 1
    vec2 seed;              // moves the noise every frame
    // Where Qt put each texture (it may turn a pass upside down).
    vec4 qt_SubRect_background;
    vec4 qt_SubRect_faceRight;
    vec4 qt_SubRect_faceLeft;
    vec4 qt_SubRect_faceUnder;
    vec4 qt_SubRect_faceTop;
    vec4 qt_SubRect_fillMask;
    vec4 qt_SubRect_lineMask;
};

layout(binding = 1) uniform sampler2D background;
layout(binding = 2) uniform sampler2D faceRight;
layout(binding = 3) uniform sampler2D faceLeft;
layout(binding = 4) uniform sampler2D faceUnder;
layout(binding = 5) uniform sampler2D faceTop;
layout(binding = 6) uniform sampler2D fillMask;     // r, g, b, a = right, left, under, top
layout(binding = 7) uniform sampler2D lineMask;     // the same order

// Cubic weights (a = -0.5) of the four texels around a point that lies f past the second one.
vec4 weights(float f)
{
    vec4 x = vec4(1.0 + f, f, 1.0 - f, 2.0 - f);
    vec4 inner = (1.5 * x - 2.5) * x * x + 1.0;
    vec4 outer = ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0;
    return mix(outer, inner, vec4(lessThan(x, vec4(1.0))));
}

// uv is 0..1 over the pass; its textures use nearest sampling. Texels beyond the edge are left
// out and the other weights scaled up, as Pillow does.
vec3 bicubic(sampler2D tex, vec4 sub, vec2 grid, vec2 uv)
{
    vec2 at = uv * grid - 0.5;
    vec2 first = floor(at) - 1.0;
    vec2 f = at - floor(at);
    vec4 wx = weights(f.x), wy = weights(f.y);
    for (int i = 0; i < 4; i++) {
        float x = first.x + float(i), y = first.y + float(i);
        if (x < -0.5 || x > grid.x - 0.5)
            wx[i] = 0.0;
        if (y < -0.5 || y > grid.y - 0.5)
            wy[i] = 0.0;
    }
    vec3 sum = vec3(0.0);
    for (int j = 0; j < 4; j++) {
        vec3 row = vec3(0.0);
        for (int i = 0; i < 4; i++) {
            vec2 c = (first + vec2(float(i), float(j)) + 0.5) / grid;
            row += wx[i] * texture(tex, sub.xy + sub.zw * c).rgb;
        }
        sum += wy[j] * row;
    }
    return sum / (dot(wx, vec4(1.0)) * dot(wy, vec4(1.0)));
}

// Nizho's own noise. It counts in whole numbers below the prime 2039, so every product stays under
// 2^24 and is exact in a float, on every graphics card. Cubing maps these 2039 numbers one to one
// (3 does not divide 2038), so each number comes up equally often.
const float P = 2039.0;

float cube(float n)
{
    n = mod(n, P);
    return mod(mod(n * n, P) * n, P);
}

// Two such numbers for one pixel, 0..1, one less the other: triangular, -1..1.
float grain(vec2 at)
{
    float n = cube(cube(cube(at.x + 331.0) + at.y) + at.x);
    return (n - cube(n + at.y + 577.0)) / P;
}

void main()
{
    vec2 pixel = floor(qt_TexCoord0 * screen) + 0.5;
    float p = max(max(shown.x, shown.y), max(shown.z, shown.w));
    vec3 img = bicubic(background, qt_SubRect_background, bgGrid, pixel / screen) * (1.0 - 0.62 * p);

    vec2 inBox = pixel - boxOrigin;
    if (p > 0.0 && all(greaterThan(inBox, vec2(0.0))) && all(lessThan(inBox, boxSize))) {
        vec2 uv = inBox / boxSize;
        vec4 fill = texture(fillMask, qt_SubRect_fillMask.xy + qt_SubRect_fillMask.zw * uv) * shown;
        vec4 line = 1.0 + 0.45 * texture(lineMask, qt_SubRect_lineMask.xy + qt_SubRect_lineMask.zw * uv);
        if (fill.r > 0.0)
            img = mix(img, bicubic(faceRight, qt_SubRect_faceRight, faceGrid, uv) * line.r, fill.r);
        if (fill.g > 0.0)
            img = mix(img, bicubic(faceLeft, qt_SubRect_faceLeft, faceGrid, uv) * line.g, fill.g);
        if (fill.b > 0.0)
            img = mix(img, bicubic(faceUnder, qt_SubRect_faceUnder, faceGrid, uv) * line.b, fill.b);
        if (fill.a > 0.0)
            img = mix(img, bicubic(faceTop, qt_SubRect_faceTop, faceGrid, uv) * line.a, fill.a);
    }

    vec3 c = clamp(img * brightness, 0.0, 1.0);
    vec3 s = mix(1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, c * 12.92, vec3(lessThanEqual(c, vec3(0.0031308))));
    s += dither * grain(floor(pixel) + seed) * 1.1 / 255.0;    // about one level, against banding
    // Premultiplied: the whole picture fades together over what is under it.
    fragColor = vec4(s, 1.0) * rise * qt_Opacity;
}
