#!/usr/bin/env python3
"""Draws the gitk-rs icon: an orange gear with a commit graph (a line that
branches and merges again) on a dark tile.

    assets/icons/make-icons.py

writes the scalable icon, hicolor/scalable/apps/gitk-rs.svg, and renders the
PNGs of the hicolor sizes from it with resvg (https://github.com/linebender/resvg;
set RESVG to run another command). Below 48 px the graph is drawn without its
nodes, with lines of at least a pixel, and the tile has no rim and a margin
of one pixel. The Windows icon, gitk-rs.ico, holds the PNGs up to 256 px.

The drawing was traced from a 2048 px picture, which is the unit here; the
origin is its centre.
"""
import math
import os
import pathlib
import struct
import subprocess
import tempfile

ORANGE = '#fe5618'
DARK = '#16181c'
RIM = '#68331f'

FULL = dict(
    # Tile: 1908 square, corners of radius 380, an 18 wide warm rim.
    tile=954, corner=380, rim=18,
    # Gear: ring from 413 to 547, six teeth to 670 (none at the sides, where
    # the graph is). A tooth is 192 wide at its tip, its flanks widen by a
    # quarter of the depth, and its tip corners are rounded.
    ring_in=413, ring_out=547, tip=670, tip_half=96, flank=0.25, tip_round=20,
    # Graph: 50 wide lines; nodes are rings from 39 to 89. The gear clears
    # 38.5 around the graph, and between its branches.
    stroke=50, node_in=39, node_out=89, gap=38.5,
    scale=1,
)

# The graph's centre lines: nodes A and B on the main line, C and D on the
# branches, which merge again at E.
A, B, E = (-588.5, 0), (-253.5, 0), (681.5, 0)
C, D = (151.5, -208), (151.5, 208)
LINE_START = -770
# The branches are S-curves (cubic Béziers). They leave B at an angle, and
# are level where they meet the other nodes' edges, LEVEL from their centre.
LEVEL = 89
BC_K1, BC_ANGLE, BC_K2, CE_K1, CE_K2 = 174.14, 7.77, 183.0, 190.82, 217.54

SIZES = (16, 24, 32, 48, 64, 128, 256, 512)

# The sizes in the Windows icon (256 px is the largest it can hold).
ICO_SIZES = (16, 24, 32, 48, 64, 128, 256)


def small(size, scale=1.0):
    """The design for `size` px (below 48)."""
    px = 2048 / size / scale  # a pixel, before the drawing is scaled
    return dict(FULL, scale=scale, tile=1024 - px * scale, rim=0,
                stroke=max(FULL['stroke'], px), node_out=0,
                gap=max(FULL['gap'], 0.75 * px), tip_round=max(FULL['tip_round'], 0.5 * px))


def design(size):
    if size >= 48:
        return FULL
    # At 16 px, the gear and graph fill more of the tile.
    return small(size, 1.12 if size < 24 else 1.0)


def num(v):
    return f'{v:.2f}'.rstrip('0').rstrip('.')


def pt(p):
    return f'{num(p[0])},{num(p[1])}'


def tooth(d):
    """The top tooth, from inside the ring to its tip."""
    base = (d['ring_in'] + d['ring_out']) / 2
    def half(r):
        return d['tip_half'] + d['flank'] * (d['tip'] - r)
    corner = (half(d['tip']), -d['tip'])
    flank = (half(base) - corner[0], d['tip'] - base)  # from the corner to the base
    n = math.hypot(*flank)
    u_flank = (flank[0] / n, flank[1] / n)
    phi = math.acos(-u_flank[0])  # between the flank and the tip
    t = d['tip_round'] / math.tan(phi / 2)
    on_flank = (corner[0] + t * u_flank[0], corner[1] + t * u_flank[1])
    on_tip = (corner[0] - t, corner[1])
    def mirror(p):
        return (-p[0], p[1])
    arc = f'A{num(d["tip_round"])},{num(d["tip_round"])} 0 0 0 '
    return (f'M{pt((half(base), -base))} L{pt(on_flank)} {arc}{pt(on_tip)} '
            f'L{pt(mirror(on_tip))} {arc}{pt(mirror(on_flank))} '
            f'L{pt((-half(base), -base))}Z')


def graph():
    """Path data: the main line, both branches, and the area between them."""
    a = math.radians(BC_ANGLE)
    def branch(c, s):
        c_in, c_out, e_in = (c[0] - LEVEL, c[1]), (c[0] + LEVEL, c[1]), (E[0] - LEVEL, 0)
        return [B,
                ('C', (B[0] + BC_K1 * math.cos(a), -s * BC_K1 * math.sin(a)),
                 (c_in[0] - BC_K2, c[1]), c_in),
                ('L', c_out),
                ('C', (c_out[0] + CE_K1, c[1]), (e_in[0] - CE_K2, 0), e_in),
                ('L', E)]
    def path(b, start=True):
        d = f'M{pt(b[0])}' if start else ''
        for seg in b[1:]:
            d += f' {seg[0]}' + ' '.join(pt(q) for q in seg[1:])
        return d
    def reverse(b):
        out = [b[-1][-1]]
        for i in range(len(b) - 1, 0, -1):
            prev = b[i - 1] if i == 1 else b[i - 1][-1]
            seg = b[i]
            out.append(('L', prev) if seg[0] == 'L' else ('C', seg[2], seg[1], prev))
        return out
    up, down = branch(C, 1), branch(D, -1)
    line = f'M{num(LINE_START)},0 L{pt(B)}'
    between = path(up) + path(reverse(down), start=False) + 'Z'
    return line, path(up), path(down), between


def svg(d, size):
    line, up, down, between = graph()
    nodes = [A, B, C, D, E] if d['node_out'] else []
    tile, rim, corner = d['tile'], d['rim'], d['corner']
    def square(inset, fill):
        h = tile - inset
        return (f'<rect x="{num(-h)}" y="{num(-h)}" width="{num(2 * h)}" height="{num(2 * h)}" '
                f'rx="{num(corner - inset)}" fill="{fill}"/>')
    tile_rects = square(0, RIM) + '\n' + square(rim, DARK) if rim else square(0, DARK)
    if d['node_in']:
        node_style = f'fill="{DARK}" stroke="{ORANGE}" stroke-width="{num(d["node_out"] - d["node_in"])}"'
        node_r = (d['node_in'] + d['node_out']) / 2
    else:
        node_style, node_r = f'fill="{ORANGE}"', d['node_out']
    teeth = ''.join(f'<use href="#tooth" transform="rotate({t})"/>' for t in (0, 45, 135, 180, 225, 315))
    clear = ''.join(f'<circle cx="{num(x)}" cy="{num(y)}" r="{num(d["node_out"] + d["gap"])}"/>' for x, y in nodes)
    node_circles = ''.join(f'<circle cx="{num(x)}" cy="{num(y)}" r="{num(node_r)}"/>' for x, y in nodes)
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="-1024 -1024 2048 2048" width="{size}" height="{size}">
<title>gitk-rs</title>
<defs>
<path id="tooth" d="{tooth(d)}"/>
<mask id="clear" maskUnits="userSpaceOnUse" x="-1024" y="-1024" width="2048" height="2048">
<rect x="-1024" y="-1024" width="2048" height="2048" fill="#fff"/>
<g transform="scale({num(d['scale'])})">
<g fill="none" stroke="#000" stroke-width="{num(d['stroke'] + 2 * d['gap'])}" stroke-linecap="round" stroke-linejoin="round">
<path d="{line}"/><path d="{up}"/><path d="{down}"/>
</g>
<path d="{between}" fill="#000"/>
<g fill="#000">{clear}</g>
</g>
</mask>
</defs>
{tile_rects}
<g transform="scale({num(d['scale'])})">
<g fill="{ORANGE}" mask="url(#clear)">
<circle r="{num((d['ring_in'] + d['ring_out']) / 2)}" fill="none" stroke="{ORANGE}" stroke-width="{num(d['ring_out'] - d['ring_in'])}"/>
{teeth}
</g>
<g fill="none" stroke="{ORANGE}" stroke-width="{num(d['stroke'])}" stroke-linejoin="round">
<path d="{line}"/><path d="{up}"/><path d="{down}"/>
</g>
<g {node_style}>{node_circles}</g>
</g>
</svg>
'''


def write_ico(hicolor, ico):
    """Writes the Windows icon `ico` from the PNGs in `hicolor`, which it
    holds as they are (Windows reads PNG icons since Vista)."""
    pngs = [(hicolor / f'{size}x{size}/apps/gitk-rs.png').read_bytes() for size in ICO_SIZES]
    # ICONDIR, then an ICONDIRENTRY per image (a size of 256 is written 0).
    header = struct.pack('<HHH', 0, 1, len(pngs))
    offset = len(header) + 16 * len(pngs)
    entries = b''
    for size, png in zip(ICO_SIZES, pngs):
        entries += struct.pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32, len(png), offset)
        offset += len(png)
    ico.write_bytes(header + entries + b''.join(pngs))


def main():
    here = pathlib.Path(__file__).resolve().parent / 'hicolor'
    resvg = os.environ.get('RESVG', 'resvg').split()
    scalable = here / 'scalable/apps/gitk-rs.svg'
    scalable.parent.mkdir(parents=True, exist_ok=True)
    scalable.write_text(svg(FULL, 512))
    with tempfile.TemporaryDirectory(dir=here) as tmp:
        for size in SIZES:
            source = pathlib.Path(tmp) / f'{size}.svg'
            source.write_text(svg(design(size), size))
            png = here / f'{size}x{size}/apps/gitk-rs.png'
            png.parent.mkdir(parents=True, exist_ok=True)
            subprocess.run([*resvg, '-w', str(size), '-h', str(size), str(source), str(png)], check=True)
            print(png.relative_to(here.parent))
    ico = here.parent / 'gitk-rs.ico'
    write_ico(here, ico)
    print(ico.relative_to(here.parent))


if __name__ == '__main__':
    main()
