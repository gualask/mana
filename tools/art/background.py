#!/usr/bin/env python3
"""Make the background of the screens without a video: a ribbon of thin
glowing lines that sweeps up from the bottom left, over a dark graphite
ground, shared by the TV and the desktop.

The ribbon keeps to blue and violet and leaves the top left empty, where
the screens put their title and rows. The picture is drawn stretched over
the screen; a faint ordered dither keeps the dark gradients from showing
bands. The same command makes the same file.

Usage: python3 tools/art/background.py [OUT.png]
"""
import math
import random
import struct
import sys
import zlib

WIDTH, HEIGHT = 1280, 720
OUT = 'crates/core/src/look/background.png'
# The ground, from the top left to the bottom right: a graphite with no
# tint of its own, so that the blue of what has the focus stands out.
GROUND = ((0.034, 0.036, 0.040), (0.052, 0.054, 0.060))
# The lines' colours, from one edge of the ribbon to the other.
EDGES = ((0.30, 0.50, 1.00), (0.55, 0.38, 1.00))
# The soft glow under the ribbon.
GLOW = (0.10, 0.10, 0.22)
LINES = 34
SEED = 11
# Light above this rolls off instead of clipping.
KNEE = 0.6
# The 4×4 Bayer matrix: sixteen thresholds within one 8-bit step.
BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]


def smoothstep(edge0, edge1, x):
    t = min(1.0, max(0.0, (x - edge0) / (edge1 - edge0)))
    return t * t * (3 - 2 * t)


def centre(u):
    """The ribbon's middle at `u` across the picture, in pixels down."""
    return HEIGHT * (0.97 - 0.62 * smoothstep(-0.1, 1.05, u) + 0.05 * math.sin(math.tau * (0.9 * u + 0.15)))


def spread(u):
    """How far apart the ribbon's edges are at `u`: it fans out to the right."""
    return HEIGHT * (0.03 + 0.30 * u ** 1.4)


def draw():
    """The picture, as three planes of linear light: the ground, then the
    glow under the ribbon and its lines, column by column."""
    rng = random.Random(SEED)
    picture = ground()
    lines = ribbon(rng)
    for x in range(WIDTH):
        u = (x + 0.5) / WIDTH
        mid, width = centre(u), spread(u)
        # Fades in from the left edge, strongest on the right.
        fade = smoothstep(0.02, 0.45, u) * (0.55 + 0.45 * u)
        add_glow(picture, x, mid, width, fade)
        for line in lines:
            add_line(picture, x, u, mid, width, fade, line)
    return picture


def ground():
    """A diagonal gradient."""
    def plane(c):
        low, high = GROUND[0][c], GROUND[1][c]
        return [low + (high - low) * (0.5 * (x / WIDTH + y / HEIGHT)) for y in range(HEIGHT) for x in range(WIDTH)]
    return [plane(c) for c in range(3)]


def ribbon(rng):
    """The lines of the ribbon, each with its place across it, its wobble,
    strength and width."""
    lines = []
    for n in range(LINES):
        lines.append({
            'at': n / (LINES - 1) - 0.5,
            'phase': rng.random(),
            'wobble': rng.uniform(0.004, 0.018),
            'strength': rng.uniform(0.18, 0.75),
            'width': rng.uniform(0.55, 1.1),
            # A brighter stretch along some lines, as light catching them.
            'glint': (rng.uniform(0.45, 0.95), rng.uniform(0.05, 0.12), rng.uniform(0.6, 1.6)) if rng.random() < 0.35 else None,
        })
    return lines


def add_glow(picture, x, mid, width, fade):
    """A wide soft glow under the ribbon, in column `x`."""
    sigma = 0.9 * width + 12
    top, bottom = max(0, int(mid - 4 * sigma)), min(HEIGHT, int(mid + 4 * sigma))
    for y in range(top, bottom):
        g = 0.16 * fade * math.exp(-0.5 * ((y + 0.5 - mid) / sigma) ** 2)
        for c, glow in enumerate(GLOW):
            picture[c][y * WIDTH + x] += g * glow


def add_line(picture, x, u, mid, width, fade, line):
    """One line of the ribbon, in column `x`."""
    k = line['at'] + 0.5
    y0 = mid + line['at'] * width + HEIGHT * line['wobble'] * math.sin(math.tau * (1.3 * u + line['phase']))
    # Lines cross the columns at an angle: their width is measured across them.
    y1 = centre(u + 1e-3) + line['at'] * spread(u + 1e-3)
    slope = (y1 - (mid + line['at'] * width)) / (1e-3 * WIDTH)
    across = 1 / math.sqrt(1 + slope * slope)
    strength = line['strength'] * fade
    if line['glint']:
        at, length, gain = line['glint']
        strength *= 1 + gain * math.exp(-0.5 * ((u - at) / length) ** 2)
    colour = [a + (b - a) * k for a, b in zip(*EDGES)]
    reach = int(4 * line['width'] / across) + 2
    for y in range(max(0, int(y0) - reach), min(HEIGHT, int(y0) + reach + 1)):
        d = (y + 0.5 - y0) * across / line['width']
        a = strength * math.exp(-0.5 * d * d)
        if a < 1e-3:
            continue
        for c in range(3):
            picture[c][y * WIDTH + x] += a * colour[c]


def encode(picture):
    """8-bit RGB rows, the light rolled off softly and dithered."""
    rows = []
    for y in range(HEIGHT):
        row = bytearray()
        for x in range(WIDTH):
            dither = (BAYER[y % 4][x % 4] + 0.5) / 16 - 0.5
            row.extend(byte(picture[c][y * WIDTH + x], dither) for c in range(3))
        rows.append(bytes(row))
    return rows


def byte(v, dither):
    """The light `v` as a byte: past KNEE it rolls off softly instead of
    clipping, then `dither` spreads the rounding."""
    if v > KNEE:
        v = KNEE + (1 - KNEE) * (1 - math.exp(-(v - KNEE) / (1 - KNEE)))
    return max(0, min(255, int(v * 255 + 0.5 + dither)))


def png(width, height, rows):
    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    raw, above = bytearray(), bytes(len(rows[0]))
    for row in rows:
        # Each row filtered with "up": the picture changes slowly downwards.
        raw.append(2)
        raw.extend((a - b) & 0xff for a, b in zip(row, above))
        above = row
    header = struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', header) + chunk(b'IDAT', zlib.compress(bytes(raw), 9)) + chunk(b'IEND', b'')


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else OUT
    with open(out, 'wb') as f:
        f.write(png(WIDTH, HEIGHT, encode(draw())))
    print(out)


if __name__ == '__main__':
    main()
