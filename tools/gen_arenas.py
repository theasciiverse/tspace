#!/usr/bin/env python3
"""Generates the built-in arenas from one quadrant each, mirrored four
ways: rectangles of wall, or a `solid(x, y)` rule for round and dug shapes. Run once per change; the text files in arenas/ are
what the game loads and may be hand-edited afterwards.

    python3 tools/gen_arenas.py          # writes arenas/*.txt
"""

from math import atan2, hypot, pi


def carousel(x, y):
    """Broken rings round a hub; the gaps of one ring sit off the next's."""
    dx, dy = 59.5 - x, 59.5 - y
    r, turn = hypot(dx, dy), atan2(dy, dx) / (pi / 2)   # 0..1 over the quadrant
    if r > 57.5:
        return True
    gap = lambda at, half: abs(turn - at) * r * pi / 2 < half
    if 43 <= r < 45.2:
        return not (gap(0.5, 6) or gap(0, 5) or gap(1, 5))
    if 28.5 <= r < 30.7:
        return not (gap(0.22, 5) or gap(0.78, 5))
    if 14.5 <= r < 16.7:
        return not (gap(0, 4.5) or gap(1, 4.5) or gap(0.5, 3.5))
    # spokes that stop a lap at full speed
    return 36 <= r < 45 and (gap(0.27, 1.1) or gap(0.73, 1.1))


def warren(x, y):
    """Solid rock, with chambers and tunnels dug out of it."""
    chambers = [(10, 9, 7), (30, 11, 7.5), (13, 26, 7), (43.5, 31.5, 10), (31, 25, 4.5)]
    tunnels = [(10, 9, 30, 11), (30, 11, 44, 7), (10, 9, 13, 26), (13, 26, 31, 25), (30, 11, 31, 25),
               (31, 25, 43, 31), (13, 26, 8, 32), (44, 7, 44, 20)]
    if any(hypot(x - cx, y - cy) < r for cx, cy, r in chambers):
        return False
    for x0, y0, x1, y1 in tunnels:
        ex, ey = x1 - x0, y1 - y0
        t = min(1, max(0, ((x - x0) * ex + (y - y0) * ey) / (ex * ex + ey * ey)))
        if hypot(x - x0 - ex * t, y - y0 - ey * t) < 3.4:
            return False
    return True


ARENAS = {
    # 160x160, for up to eight
    'foundry': dict(
        name='Foundry', w=160, h=160, about='big, for up to eight', theme='ember',
        walls=[
            (18, 6, 19, 20), (6, 18, 14, 19),          # corner base
            (30, 12, 32, 14), (12, 30, 14, 32), (46, 18, 48, 20), (18, 46, 20, 48),
            (32, 32, 34, 34), (52, 52, 54, 54),         # pillars
            (38, 28, 58, 29), (28, 38, 29, 58),         # long bars
            (64, 64, 73, 65), (64, 64, 65, 73),         # centre ring corners
            (60, 8, 61, 22), (8, 60, 22, 61),           # side baffles
            (70, 20, 79, 21), (20, 70, 21, 79),         # axis spurs
            (38, 10, 39, 11), (10, 38, 11, 39), (52, 34, 53, 35), (34, 52, 35, 53),  # crates
            (62, 40, 63, 47), (40, 62, 47, 63), (70, 32, 73, 33), (32, 70, 33, 73),  # the approach to the ring
        ] + [(42 + 4 * k, 42 + 4 * k, 43 + 4 * k, 43 + 4 * k) for k in range(4)],  # stepping stones
        spawns=[(9, 9), (14, 10), (10, 14)],
        pickups=[(40, 40), (70, 10), (10, 70), (77, 77)],
    ),
    # 96x72, for two to four: a corridor round the edge, a hall in the middle
    'hollow': dict(
        name='Hollow', w=96, h=72, about='small, for two to four', theme='ice',
        walls=[
            (8, 8, 26, 9), (8, 8, 9, 20),               # corner L
            (36, 14, 47, 15),                           # bar over the hall
            (20, 24, 22, 26),                           # pillar
            (34, 26, 35, 35),                           # hall sides
            (30, 4, 31, 9),                             # top baffle
            (4, 30, 9, 31),                             # side baffle
        ],
        spawns=[(4, 4), (16, 4), (4, 14)],
        pickups=[(24, 18), (44, 32)],
    ),
    # 128x96, for four to six: a field of pillars to bank shots off and
    # hide behind, an open lane round the middle
    'lattice': dict(
        name='Lattice', w=128, h=96, about='pillars everywhere, for four to six', theme='violet',
        walls=[(x, y, x + 1, y + 1) for x in range(12, 60, 9) for y in range(10, 46, 8) if not (x > 44 and y > 34)]
        # some of them grown into crosses and slabs
        + [(x - 2, y, x + 3, y + 1) for x, y in [(21, 18), (39, 10), (48, 26), (30, 34)]]
        + [(x, y - 2, x + 1, y + 3) for x, y in [(21, 18), (39, 26), (12, 34), (57, 18)]]
        + [(56, 44, 63, 47)],                           # the centre block
        spawns=[(4, 4), (4, 20), (20, 4)],
        pickups=[(16, 14), (52, 30), (34, 41)],
    ),
    # 168x64, for six to eight: a wide middle lane, a tighter one above and
    # below, and cover to hop between; long enough for a front line
    'causeway': dict(
        name='Causeway', w=168, h=64, about='three long lanes, made for teams', theme='rust',
        walls=[
            (14, 10, 15, 22),                           # the end wall
            (24, 18, 40, 19), (48, 18, 64, 19), (72, 18, 83, 19),  # between the lanes
            (31, 6, 32, 10), (56, 9, 57, 13), (76, 5, 77, 9),      # baffles in the side lane
            (28, 27, 30, 31), (52, 25, 53, 28), (68, 29, 71, 31),  # cover in the middle
            (82, 24, 83, 26),
        ],
        spawns=[(5, 5), (7, 14), (5, 28)],
        pickups=[(44, 18), (68, 12), (60, 29), (22, 5)],
    ),
    # 120x120, for four to eight
    'carousel': dict(
        name='Carousel', w=120, h=120, about='ring within ring, for four to eight', theme='reef',
        solid=carousel, walls=[],
        spawns=[(24, 29), (30, 23), (11, 53)],
        pickups=[(56, 56), (56, 38), (38, 56), (34, 34)],
    ),
    # 88x64, for two to four
    'warren': dict(
        name='Warren', w=88, h=64, about='burrows in the rock, for two to four', theme='moss',
        solid=warren, walls=[],
        spawns=[(10, 8), (30, 11), (13, 26)],
        pickups=[(40, 28), (31, 25), (41, 6)],
    ),
}


def build(a):
    w, h = a['w'], a['h']
    g = [['.'] * w for _ in range(h)]

    def put(x, y, c):
        for xx in (x, w - 1 - x):
            for yy in (y, h - 1 - y):
                g[yy][xx] = c

    if 'solid' in a:
        for y in range(h // 2):
            for x in range(w // 2):
                if a['solid'](x, y):
                    put(x, y, '#')
    for x0, y0, x1, y1 in a['walls']:
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                put(x, y, '#')
    for x in range(w):
        put(x, 0, '#')
    for y in range(h):
        put(0, y, '#')
    for x, y in a['spawns']:
        put(x, y, 'S')
    for x, y in a['pickups']:
        put(x, y, '*')
    head = '# tspace arena. Legend: # wall, . open, S spawn point, * pickup spot.\n'
    return head + f"name: {a['name']}\nabout: {a['about']}\ntheme: {a['theme']}\n" + ''.join(''.join(r) + '\n' for r in g)


if __name__ == '__main__':
    for key, a in ARENAS.items():
        with open(f'arenas/{key}.txt', 'w') as f:
            f.write(build(a))
