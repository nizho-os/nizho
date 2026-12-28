#!/usr/bin/env python3
"""make-sky.py: the sample points and weights reveal.frag fills the sky with while the strands open.

    python3 make-sky.py reveal.frag      # rewrites the block between "// sky:begin" and "// sky:end"

The sky behind the strands is a smooth wash, so a quadratic through twelve pixels of the real sky (all
clear of the strands in every picture) stands in for it, with no edge or band of its own. The weights
are the least-squares solution for those fixed points, so the shader only adds up twelve samples.
"""
import sys

import numpy as np

DAY = [(.06, .04), (.30, .04), (.50, .04), (.70, .04), (.94, .04), (.06, .28), (.20, .28), (.36, .20),
       (.52, .16), (.06, .50), (.18, .50), (.30, .44)]
EMERALD = [(.06, .04), (.30, .04), (.50, .04), (.70, .04), (.94, .04), (.06, .22), (.20, .22), (.36, .12),
           (.52, .10), (.75, .10), (.94, .12), (.06, .34)]


def weights(points):
    x, y = np.array(points).T
    a = np.stack([np.ones_like(x), x, y, x * x, x * y, y * y], -1)
    ridge = np.diag([0, 0, 0, 1, 1, 1]) * 0.002
    return np.linalg.solve(a.T @ a + ridge, a.T)      # 6 x 12


def block():
    out = []
    for name, pts in (('day', DAY), ('emerald', EMERALD)):
        w = weights(pts)
        out.append(f'vec3 {name}Sky(float x, float y) {{')
        out.append('    vec3 a = vec3(1.0, x, y);')
        out.append('    vec3 b = vec3(x * x, x * y, y * y);')
        out.append('    vec3 c = vec3(0.0);')
        for i, (px, py) in enumerate(pts):
            lo = ', '.join(f'{v:.5f}' for v in w[:3, i])
            hi = ', '.join(f'{v:.5f}' for v in w[3:, i])
            out.append(f'    c += art({px:.2f}, {py:.2f}) * (dot(a, vec3({lo})) + dot(b, vec3({hi})));')
        out.append('    return c;')
        out.append('}')
    return '\n'.join(out)


def main(path):
    text = open(path).read()
    head, rest = text.split('// sky:begin\n')
    _, tail = rest.split('// sky:end\n')
    open(path, 'w').write(head + '// sky:begin\n' + block() + '\n// sky:end\n' + tail)


if __name__ == '__main__':
    main(sys.argv[1])
