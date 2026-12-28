#version 440
// SPDX-License-Identifier: GPL-3.0-or-later
// Background colours of the screen saver, drawn at 1/8 of the screen size, in linear light.
// The same sums as field() with BACK in reference.py.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float t;            // place in the loop, 0..1
    vec2 grid;          // size of this pass in pixels
    vec2 screen;        // size of the screen in pixels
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
    vec2 p = (floor(qt_TexCoord0 * grid) + 0.5) * 8.0 / screen;
    vec3 col = lin(4.0, 9.0, 22.0);                                                                   // night
    light(col, p, lin(11.0, 38.0, 86.0),    0.0, vec4(1.0, 0.75, 1.0, 0.10),   vec4(0.45, 0.5, 0.45, 0.30), -0.5);  // deep
    light(col, p, lin(27.0, 80.0, 152.0),   0.0, vec4(0.85, 0.52, -1.0, 0.35), vec4(0.5, 0.45, 0.50, 0.40), -0.6);  // mid
    light(col, p, lin(63.0, 147.0, 216.0),  0.0, vec4(0.62, 0.34, 1.0, 0.62),  vec4(0.5, 0.4, 0.46, 0.42), -0.7);   // bright
    light(col, p, lin(107.0, 53.0, 23.0),   1.0, vec4(0.7, 0.50, -1.0, 0.80),  vec4(0.55, 0.6, 0.50, 0.42), -0.4);  // rust
    light(col, p, lin(240.0, 149.0, 63.0),  1.0, vec4(0.72, 0.30, -1.0, 0.84), vec4(0.55, 0.58, 0.50, 0.42), -0.5); // amber
    light(col, p, lin(255.0, 208.0, 138.0), 1.0, vec4(0.55, 0.15, -1.0, 0.87), vec4(0.55, 0.56, 0.48, 0.40), -0.5); // gold
    fragColor = vec4(col, 1.0) * qt_Opacity;
}
