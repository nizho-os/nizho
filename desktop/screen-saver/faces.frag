#version 440
// SPDX-License-Identifier: GPL-3.0-or-later
// The colours inside one face of the mark, drawn at 1/4 of the mark box, in linear light.
// The same sums as field() with FACE in reference.py. face: 0 right, 1 left, 2 under, 3 top.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float t;            // place in the loop, 0..1
    float face;
    vec2 grid;          // size of this pass in pixels
};

vec3 lin(float r, float g, float b)
{
    vec3 c = vec3(r, g, b) / 255.0;
    return mix(pow((c + 0.055) / 1.055, vec3(2.4)), c / 12.92, vec3(lessThanEqual(c, vec3(0.04045))));
}

// One soft light on a closed path. shape = (amount, size, turns per loop, phase), path = (cx, cy, rx, ry).
void light(inout vec3 col, vec2 p, vec3 colour, float warm, vec4 shape, vec4 path, float tilt)
{
    float a = 6.283185307179586 * (shape.z * t + shape.w);
    vec2 u = p - path.xy - path.zw * vec2(cos(a), sin(a));
    float r = tilt + 0.22 * sin(a), c = cos(r), s = sin(r);
    vec2 e = vec2((c * u.x + s * u.y) / shape.y, (c * u.y - s * u.x) / (shape.y * 0.5));
    float d = dot(e, e);
    // Warm light: blue goes dark first, then warm, so there is no purple or green rim.
    if (warm > 0.5)
        col *= 1.0 - min(1.0, shape.x * 1.1) * exp(-pow(max(d / 2.1, 1e-9), 1.3)) * vec3(0.93, 0.95, 0.985);
    col += (colour - col) * (shape.x * exp(-d));
}

void main()
{
    vec2 p = floor(qt_TexCoord0 * grid) / grid;
    vec3 post = lin(19.0, 33.0, 63.0), post2 = lin(45.0, 82.0, 136.0), deep = lin(11.0, 38.0, 86.0);
    vec3 mid = lin(27.0, 80.0, 152.0), bright = lin(63.0, 147.0, 216.0), sky = lin(140.0, 196.0, 234.0);
    vec3 amber = lin(240.0, 149.0, 63.0), gold = lin(255.0, 208.0, 138.0), cream = lin(255.0, 240.0, 210.0);
    vec3 rust = lin(107.0, 53.0, 23.0);
    vec3 col;
    if (face < 0.5) {           // right
        col = post;
        light(col, p, post2, 0.0, vec4(0.95, 0.7, 1.0, 0.2),   vec4(0.8, 0.5, 0.3, 0.5), -0.5);
        light(col, p, mid,   0.0, vec4(0.8, 0.5, -1.0, 0.5),   vec4(0.8, 0.5, 0.3, 0.5), -0.5);
        light(col, p, amber, 1.0, vec4(0.85, 0.30, 1.0, 0.05), vec4(0.82, 0.5, 0.25, 0.55), -0.4);
    } else if (face < 1.5) {    // left
        col = post;
        light(col, p, post2, 0.0, vec4(0.95, 0.7, -1.0, 0.1),  vec4(0.15, 0.55, 0.3, 0.5), -0.5);
        light(col, p, mid,   0.0, vec4(0.8, 0.5, 1.0, 0.4),    vec4(0.15, 0.5, 0.3, 0.5), -0.5);
        light(col, p, gold,  1.0, vec4(0.6, 0.24, -1.0, 0.7),  vec4(0.14, 0.5, 0.25, 0.55), -0.4);
    } else if (face < 2.5) {    // under
        col = deep;
        light(col, p, rust,  1.0, vec4(0.95, 0.6, 1.0, 0.0),   vec4(0.5, 0.6, 0.4, 0.3), -0.6);
        light(col, p, amber, 1.0, vec4(0.85, 0.28, 1.0, 0.3),  vec4(0.5, 0.65, 0.42, 0.3), -0.7);
    } else {                    // top
        col = mid;
        light(col, p, bright, 0.0, vec4(1.0, 0.6, 1.0, 0.0),    vec4(0.45, 0.4, 0.45, 0.4), -0.7);
        light(col, p, sky,    0.0, vec4(0.85, 0.3, 1.0, 0.1),   vec4(0.45, 0.4, 0.42, 0.4), -0.7);
        light(col, p, amber,  1.0, vec4(0.92, 0.32, -1.0, 0.45), vec4(0.45, 0.4, 0.46, 0.42), -0.7);
        light(col, p, cream,  1.0, vec4(0.85, 0.17, -1.0, 0.5),  vec4(0.45, 0.4, 0.44, 0.40), -0.7);
    }
    fragColor = vec4(col, 1.0) * qt_Opacity;
}
