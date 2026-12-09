#!/usr/bin/env python3
"""Generates Star Basket's graphics, screen layouts and note tables.

Writes into build/: chr.bin (8 KiB of tiles), title.nam and play.nam (full
nametables with attributes), constants.inc and tables.inc for the assembler.
All art here was drawn for this game.
"""
import os
import random

from font import GLYPHS

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "build")


def grid(rows, width=8, height=8):
    px = [[0] * width for _ in range(height)]
    for y, row in enumerate(rows):
        for x, ch in enumerate(row):
            px[y][x] = 0 if ch in ". " else int(ch)
    return px


def encode(px):
    lo = bytes(sum((px[y][x] & 1) << (7 - x) for x in range(8)) for y in range(8))
    hi = bytes(sum((px[y][x] >> 1) << (7 - x) for x in range(8)) for y in range(8))
    return lo + hi


def split(px, cols, rows):
    """Cuts a picture into 8x8 tiles, left to right, top to bottom."""
    return [[r[tx * 8:tx * 8 + 8] for r in px[ty * 8:ty * 8 + 8]] for ty in range(rows) for tx in range(cols)]


bg, spr = {}, {}


def text_tile(glyph):
    px = [[0] * 8 for _ in range(8)]
    for y, row in enumerate(glyph):
        for x, ch in enumerate(row):
            if ch == "#":
                px[y][x] = 1
    for y, row in enumerate(glyph):
        for x, ch in enumerate(row):
            if ch == "#" and y + 1 < 8 and x + 1 < 8 and px[y + 1][x + 1] == 0:
                px[y + 1][x + 1] = 3
    return px


for ch, glyph in GLYPHS.items():
    bg[ord(ch)] = text_tile(glyph)

# Sky, stars, moon and ground (background pattern table).
bg[0x00] = grid([])
bg[0x01] = grid(["", "", "", "...1"])
bg[0x02] = grid(["", "", "...2", "..212", "...2"])
bg[0x03] = grid(["...2", "...2", "..212", "2211122", "..212", "...2", "...2"])
moon = [[0] * 16 for _ in range(16)]
for y in range(16):
    for x in range(16):
        if (x - 7.5) ** 2 + (y - 7.5) ** 2 <= 7.4 ** 2:
            moon[y][x] = 1 if (x - 6.3) ** 2 + (y - 6.3) ** 2 <= 7.0 ** 2 else 2
for x, y in [(4, 9), (5, 9), (4, 10), (9, 4), (10, 4), (10, 5), (8, 11), (11, 9)]:
    moon[y][x] = 3
for i, t in enumerate(split(moon, 2, 2)):
    bg[0x04 + i] = t
bg[0x08] = grid(["2...2...", "21.212.2", "11211121", "11111111", "11111111",
                 "13111311", "33133333", "33333333"])
bg[0x09] = grid(["33333333", "33303333", "33333303", "30333333", "33333333",
                 "33330333", "33333333", "03333033"])
bg[0x0A] = grid(["33333333", "33333033", "30333333", "33333333", "33303333",
                 "33333330", "03333333", "33330333"])
bg[0x60] = grid([".33.33", "3133333", "3333333", "3333333", ".33333", "..333", "...3"])
bg[0x61] = grid([".33.33", "3..3..3", "3.....3", "3.....3", ".3...3", "..3.3", "...3"])

# The big title letters: the text font at double size with a two-step shadow.
BIG = {}
next_big = 0x80
for ch in "STARBKE":
    glyph = GLYPHS[ch]
    w = len(glyph[0])
    px = [[0] * 16 for _ in range(16)]
    ox = 0 if w == 7 else 1
    for y, row in enumerate(glyph):
        for x, c in enumerate(row):
            if c == "#":
                for dy in (0, 1):
                    for dx in (0, 1):
                        yy = 2 * y + dy
                        px[yy][ox + 2 * x + dx] = 1 if yy < 6 else 2
    for step in (1, 2):
        for y in range(15, -1, -1):
            for x in range(15, -1, -1):
                if px[y][x] in (1, 2) and y + step < 16 and x + step < 16 and px[y + step][x + step] == 0:
                    px[y + step][x + step] = 3
    BIG[ch] = next_big
    for i, t in enumerate(split(px, 2, 2)):
        bg[next_big + i] = t
    next_big += 4

# The Chinese title, 接星星 ("catch the stars"), hand-drawn at 16x16.
HANZI = {
    "jie": ["..#.......#.....", "..#....########.", "..#.....#....#..", "..#......#..#...",
            "#####.##########", "..#.......#.....", "..#......#......", "..#.....#....#..",
            "..#.#.##########", "..##.....#..#...", ".##.......##....", "#.#.......##....",
            "..#......#..#...", "..#.....#....#..", ".##....#......#.", "......#........#"],
    "xing": ["................", "....#######.....", "....#.....#.....", "....#######.....",
             "....#.....#.....", "....#######.....", "................", "....#..#........",
             "...#...#........", "...#########....", ".......#........", "....#######.....",
             ".......#........", ".......#........", ".#############..", "................"],
}
HANZI_TILE = {}
for name, rows in HANZI.items():
    px = [[1 if ch == "#" else 0 for ch in row] for row in rows]
    HANZI_TILE[name] = next_big
    for i, t in enumerate(split(px, 2, 2)):
        bg[next_big + i] = t
    next_big += 4

# Sprites (sprite pattern table). The kid holds a basket over their head.
kid_top = [".33333333333333.", ".32323232323232.", "..232323232323..", "..333333333333..",
           "..2..333333..2..", "..2.33333333.2..", "..2.32222223.2..", "..2.22322322.2..",
           "..2.22233222.2..", "..2..222222..2..", "..111111111111..", "...1111111111...",
           "...1111111111..."]
kid_legs = [["....33333333....", "....333..333....", "...3333..3333..."],
            ["....33333333....", "...333....333...", "..333......333.."],
            ["....33333333....", ".....333333.....", ".....33..33....."]]
for f, legs in enumerate(kid_legs):
    for i, t in enumerate(split(grid(kid_top + legs, 16, 16), 2, 2)):
        spr[f * 4 + i] = t
spr[0x10] = grid(["...22", "...22", "22233222", ".223322", "..2222", ".22..22", ".2....2"])
spr[0x11] = grid(["...11", "..1221", "11222211", "12233221", ".123321", ".122221",
                  "12211221", "11....11"])
spr[0x12] = grid(["..2..2", ".2.32.2", "..2332", ".233332", ".311113", "31111113",
                  ".111111", "..1111"])
spr[0x16] = grid([".2..2..2", "..232.2", ".23332", ".233332", ".311113", "31111113",
                  ".111111", "..1111"])
spr[0x18] = grid(["...33", "...22", "32222223", ".223322", "..2222", ".22..22", ".3....3"])
spr[0x13] = grid([".11.11", "1321111", "1211111", "1111111", ".11111", "..111", "...1"])
spr[0x14] = grid(["...3", "...2", "", "32...23", "", "...2", "...3"])
spr[0x15] = grid([".3...3", "..2.2", "", "", "", "..2.2", ".3...3"])


class Screen:
    def __init__(self):
        self.tile = [[0] * 32 for _ in range(30)]
        self.pal = [[None] * 32 for _ in range(30)]

    def put(self, row, col, tile, pal):
        self.tile[row][col], self.pal[row][col] = tile, pal

    def text(self, row, col, s, pal=0):
        for i, ch in enumerate(s):
            if ch != " ":
                assert ord(ch) in bg, "no glyph for " + ch
                self.put(row, col + i, ord(ch), pal)
        return 0x2000 + row * 32 + col

    def big(self, row, col, word):
        for i, ch in enumerate(word):
            t = BIG[ch]
            for k, (dy, dx) in enumerate(((0, 0), (0, 1), (1, 0), (1, 1))):
                self.put(row + dy, col + 2 * i + dx, t + k, 2)

    def hanzi(self, row, col, names):
        for i, name in enumerate(names):
            t = HANZI_TILE[name]
            for k, (dy, dx) in enumerate(((0, 0), (0, 1), (1, 0), (1, 1))):
                self.put(row + dy, col + 2 * i + dx, t + k, 2)

    def ground(self):
        for c in range(32):
            self.put(26, c, 0x08, 1)
            for r in (27, 28, 29):
                self.put(r, c, 0x09 if (c * 7 + r * 3) % 5 else 0x0A, 1)

    def moon(self, row, col):
        for k, (dy, dx) in enumerate(((0, 0), (0, 1), (1, 0), (1, 1))):
            self.put(row + dy, col + dx, 0x04 + k, 3)

    def quad_pal(self, row, col):
        r0, c0 = row & ~1, col & ~1
        pals = {self.pal[r][c] for r in (r0, r0 + 1) for c in (c0, c0 + 1) if r < 30} - {None}
        assert len(pals) <= 1, "palette clash near row %d col %d: %s" % (row, col, pals)
        return pals.pop() if pals else None

    def stars(self, seed, count, rows, keep_out):
        rng = random.Random(seed)
        placed = 0
        while placed < count:
            r, c = rng.randrange(*rows), rng.randrange(1, 31)
            if any(r0 <= r <= r1 and c0 <= c <= c1 for r0, c0, r1, c1 in keep_out):
                continue
            if self.tile[r][c] or self.quad_pal(r, c) not in (None, 0):
                continue
            if any(self.tile[rr][cc] for rr in (r - 1, r, r + 1) for cc in (c - 1, c, c + 1)
                   if 0 <= rr < 30 and 0 <= cc < 32):
                continue
            roll = rng.random()
            self.put(r, c, 0x01 if roll < 0.55 else 0x02 if roll < 0.88 else 0x03, 0)
            placed += 1

    def nametable(self):
        out = bytearray(t for row in self.tile for t in row)
        for ar in range(8):
            for ac in range(8):
                v = 0
                for q, (dr, dc) in enumerate(((0, 0), (0, 1), (1, 0), (1, 1))):
                    r, c = ar * 4 + dr * 2, ac * 4 + dc * 2
                    p = self.quad_pal(r, c) if r < 30 else None
                    v |= (p or 0) << (2 * q)
                out.append(v)
        return bytes(out)


const = {}

title = Screen()
title.moon(2, 26)
title.hanzi(2, 13, ["jie", "xing", "xing"])
title.big(6, 12, "STAR")
title.big(9, 10, "BASKET")
legend = [(3, "10"), (9, "50"), (15, "LIFE"), (22, "AVOID")]
for col, label in legend:
    title.text(14, col + 2, label)
const["TITLE_PRESS_ADDR"] = title.text(17, 10, "PRESS START", 2)
title.text(19, 3, "D-PAD MOVE  HOLD B TO DASH")
const["TITLE_HI_ADDR"] = title.text(21, 8, "HI-SCORE 000000") + 9
title.text(23, 4, "GAME BY CLAUDE (AI) 2026")
title.ground()
title.stars(11, 26, (0, 13), [(0, 24, 4, 29), (5, 8, 12, 23)])
for i, (col, _) in enumerate(legend):
    const["LEGEND_X%d" % i] = col * 8

play = Screen()
play.text(2, 2, "SCORE")
const["PLAY_SCORE_ADDR"] = play.text(2, 8, "000000")
play.text(2, 17, "LV")
const["PLAY_LEVEL_ADDR"] = play.text(2, 20, "1")
for c in (26, 27, 28):
    play.put(2, c, 0x60, 2)
const["PLAY_HEARTS_ADDR"] = 0x2000 + 2 * 32 + 26
play.moon(6, 24)
play.ground()
play.stars(5, 34, (5, 22), [(10, 5, 18, 26)])
const["OVER_ADDR"] = 0x2000 + 12 * 32 + 11      # "GAME OVER"
const["NEWHI_ADDR"] = 0x2000 + 14 * 32 + 9      # "NEW HI-SCORE!"
const["PRESS_ADDR"] = 0x2000 + 16 * 32 + 10     # "PRESS START"
const["PAUSE_ADDR"] = 0x2000 + 14 * 32 + 13     # "PAUSE"
const["OVER_ATTR_ADDR"] = 0x23C0 + 3 * 8        # rows 12-15
const["PRESS_ATTR_ADDR"] = 0x23C0 + 4 * 8       # rows 16-19

# Note period tables, C2..B6. Index 0 is a rest.
NAMES = ["C", "CS", "D", "DS", "E", "F", "FS", "G", "GS", "A", "AS", "B"]
pulse, tri = [0], [0]
for i, midi in enumerate(range(36, 96), 1):
    f = 440.0 * 2 ** ((midi - 69) / 12)
    pulse.append(max(8, round(1789773 / (16 * f)) - 1))
    tri.append(round(1789773 / (32 * f)) - 1)
    const["N_%s%d" % (NAMES[midi % 12], midi // 12 - 1)] = i
assert max(pulse) < 0x800

chr_data = bytearray()
for table in (bg, spr):
    for i in range(256):
        chr_data += encode(table.get(i, grid([])))
for k, v in [("T_SKY", 0), ("T_HEART", 0x60), ("T_HEART_EMPTY", 0x61), ("S_STAR", 0x10),
             ("S_GOLD", 0x11), ("S_METEOR", 0x12), ("S_HEART", 0x13), ("S_SPARK0", 0x14),
             ("S_SPARK1", 0x15)]:
    const[k] = v

os.makedirs(OUT, exist_ok=True)
with open(os.path.join(OUT, "chr.bin"), "wb") as f:
    f.write(chr_data)
with open(os.path.join(OUT, "title.nam"), "wb") as f:
    f.write(title.nametable())
with open(os.path.join(OUT, "play.nam"), "wb") as f:
    f.write(play.nametable())
with open(os.path.join(OUT, "constants.inc"), "w") as f:
    f.write("; Generated by gen.py. Do not edit.\n")
    for k, v in const.items():
        f.write("%s = $%04X\n" % (k, v))
with open(os.path.join(OUT, "tables.inc"), "w") as f:
    f.write("; Generated by gen.py. Do not edit.\n")
    for name, table, part in [("pulse_lo", pulse, 0), ("pulse_hi", pulse, 1),
                              ("tri_lo", tri, 0), ("tri_hi", tri, 1)]:
        vals = [(v & 0xFF) if part == 0 else (v >> 8) for v in table]
        f.write("%s:\n" % name)
        for i in range(0, len(vals), 16):
            f.write("  .byte " + ", ".join("$%02X" % v for v in vals[i:i + 16]) + "\n")
