# AI disclosure: the creation of file was assisted by AI

# Generates font.tasm from font sheet `large.png`

import itertools
from pathlib import Path

from PIL import Image

# 1. setup data

HERE = Path(__file__).parent
PIXEL = 2  # units per pixel
CURSOR = 9909
CURSOR_ORIGIN = 9908        # for alignment groups
CURSOR_START = (485, 955)   # starting position of cursor in the level
BACKGROUND = (255, 255, 255)
FIRST_CHAR = 0x20  # the first character in the sheets. the last one depends on how many rows a sheet has
# note on encoding: chars 0x00-0x1f are treated as ASCII nonprintables, and chars 0x20-0xaf are from code page 437.

# colour -> (width, height) in pixels, from the legends right of the sheets.
# black pixels are 1x1 (left uncoloured)
FONT = {
    "sheet": "large.png", 
    "origin": (1, 2),   # there is some padding in it
    "charsize": (8, 12),
    "sizes": {
        (181, 230, 29): (2, 9), (153, 217, 234): (2, 7), (255, 201, 14): (2, 6), (200, 191, 231): (2, 5),
        (255, 127, 39): (2, 3), (127, 127, 127): (2, 2), (34, 177, 76): (2, 1),
        (255, 174, 201): (7, 1), (0, 162, 232): (5, 1), (237, 28, 36): (4, 1), (185, 122, 87): (3, 1),
        (0, 0, 0): (1, 1), (136, 0, 21): (6, 1), (63, 72, 204): (1, 3), (195, 195, 195): (2, 4)
    },
}

# each size gets its own particle
SIZES = sorted({s for s in FONT["sizes"].values()}, key=lambda s: (s[0] * s[1], s))
GROUPS = {size: CURSOR + 1 + i for i, size in enumerate(SIZES)}

DURATION = 99999
LIFETIME = 999999

PARTICLE = f"1a{DURATION}a{LIFETIME}a0a200a90a0a0a0a0a0a0a0a0a0a0a0a{PIXEL}a0a0a0a1a0a1a0a1a0a1a0a{PIXEL}a0a0a0a1a0a1a0a1a0a1a0a0a0a0a0a0a0a0a0a0a0a0a2a1a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0"

def particle_object(i, size):
    return f"1,2065,2,{-100 - 30 * i},3,100,57,{GROUPS[size]},128,{size[0]},129,{size[1]},155,1,156,3,145,{PARTICLE};"

def move_cursor(dx, dy):
    return f"1,901,2,0,3,0,10,0.0,28,{float(dx)},29,{float(dy)},30,0,51,{CURSOR},85,0.0,393,1,397,0,544,0;"

# spawn particle trigger for a particle (given the particle as a rectangle)
def spawn_particle(x, y, w, h):
    dx, dy = (2 * x + w - 1) * PIXEL // 2, -(2 * y + h - 1) * PIXEL // 2
    return f"1,3608,2,0,3,0,51,{GROUPS[w, h]},71,{CURSOR},547,{dx},548,{dy},551,0;"

def cells(rect):
    x, y, w, h = rect
    return {(a, b) for a in range(x, x + w) for b in range(y, y + h)}

# all charcodes in this sheet (16 per row)
def char_codes(image):
    rows = (image.height - FONT["origin"][1]) // FONT["charsize"][1]
    return range(FIRST_CHAR, FIRST_CHAR + 16 * rows)

# map of position => colour for pixels of a char
def read_glyph(image, code):
    (ox, oy), (cw, ch) = FONT["origin"], FONT["charsize"]
    col, row = code % 16, (code - FIRST_CHAR) // 16
    pixels = {(x, y): image.getpixel((ox + col * cw + x, oy + row * ch + y)) for x in range(cw) for y in range(ch)}
    return {p: c for p, c in pixels.items() if c != BACKGROUND}

# finds all sets of candidate rectangles that cover the targets in as little rectangles as possible
def smallest_covers(targets, candidates):
    for n in range(1, len(targets) + 1):
        found = set()

        def search(left, chosen):
            if not left:
                found.add(tuple(sorted(chosen)))
            elif len(chosen) < n:
                for rect in candidates:
                    if min(left) in cells(rect):
                        search(left - cells(rect), chosen + [rect])

        search(targets, [])
        if found:
            return found
    return set()

# whether the rects have an order that shows the colour of the char
def can_stack(rects, glyph, sizes):
    def sizes_inv(sizes, rect):
        return next(colour for colour, size in sizes.items() if size == rect[2:])

    left = list(rects)
    visible = dict(glyph)
    while left:  # take rects off the top
        top = next((r for r in left if all(visible.get(p) in (None, sizes_inv(sizes, r)) for p in cells(r))), None)
        if top is None:
            return False
        left.remove(top)
        for p in cells(top):
            visible[p] = None  # whatever is below can't be seen
    return True

def solve(name, font, code, glyph):
    per_colour = []
    for colour, (w, h) in font["sizes"].items():
        targets = frozenset(p for p, c in glyph.items() if c == colour)
        if targets:
            rects = [(x, y, w, h) for x in range(font["charsize"][0]) for y in range(font["charsize"][1])]
            rects = [r for r in rects if cells(r) <= glyph.keys() and cells(r) & targets]
            per_colour.append(smallest_covers(targets, rects))
    solutions = [sum(map(list, s), []) for s in itertools.product(*per_colour)]
    solutions = [s for s in solutions if can_stack(s, glyph, font["sizes"])]
    if len(solutions) != 1:
        raise SystemExit(f"{name}: {char_name(code)!r} has {len(solutions)} solutions: {solutions}")
    return solutions[0]

def char_name(code):
    char = bytes([code]).decode("cp437")
    return char if char.isprintable() else f"U+{code:04X}"

def main():
    name = "font"
    image = Image.open(HERE / FONT["sheet"]).convert("RGB")
    glyphs = {}
    for code in char_codes(image):
        glyph = read_glyph(image, code)
        if unknown := set(glyph.values()) - FONT["sizes"].keys():
            raise SystemExit(f"{name}: {char_name(code)!r} has colours that aren't in the legend: {unknown}")
        if not glyph and chr(code) != " ":
            continue
        rects = sorted(solve(name, FONT, code, glyph), key=lambda r: (r[1], r[0]))
        # the particles have to make exactly the pixels of the sheet
        assert set().union(*map(cells, rects)) == glyph.keys(), (name, chr(code))
        glyphs[code] = rects

    cw, ch = FONT["charsize"]
    used = sorted({r[2:] for rects in glyphs.values() for r in rects}, key=GROUPS.get)
    out = [
        f"""\
        ; {cw}x{ch} bitmap font rendered with particles.
        ;
        ; This library is rather clunky to use due to the amount of work needed to produce anything meaningful.
        ; It is not really meant to be used by itself; `print` is a better choice for printing things.
        ;
        ; `print_char_XX` prints the character with the hex code XX at the cursor, and `cursor_forward` moves the
        ; cursor to the next character. 
        ;
        ; Note: To ensure correct placement of characters, *always* wait at least TWO ticks if you are printing right after moving the cursor.
        ;       Moving a cursor multiple times in a single tick is fine (but calling the same routine produces unreliable results).
        ; Note 2: A new line is acheived by printing \r\n - `reset_cursor_x` and `cursor_down` respectively.
        ;       You can call these directly after one another for optimal speed, but wait 2+ ticks before printing another character.
        ;
        ; Footnote: this file was generated automatically using a script located in `scripts/generate_bitmap_font.py`.
        ;
        """,
        "_init:",
        f"    alias cursor, g{CURSOR}",
        f"    alias cursor_origin, g{CURSOR_ORIGIN}",
        *(f"    include {particle_object(SIZES.index(s), s)}" for s in used),
        f"    include {cursor_object()}",
        f"    include {cursor_object(CURSOR_ORIGIN)}",
        "",
        "; Moves the cursor to the next character.",
        "; @mustwait at least 2",
        "; @0tick",
        "cursor_forward:",
        f"    RAWTRG {move_cursor(cw * PIXEL, 0)}",
        "; Moves the cursor to the next line.",
        "; @mustwait at least 2",
        "; @0tick",
        "cursor_down:",
        f"    RAWTRG {move_cursor(0, ch * PIXEL * -1)}",
        "; Moves the cursor to the start of this line.",
        "; @mustwait at least 2",
        "; @0tick",
        "reset_cursor_x:",
        f"    RAWTRG 1,901,2,585,3,375,36,1,51,{CURSOR},28,0,29,0,10,0,30,0,85,2,71,{CURSOR_ORIGIN},100,1,101,1;",
        "; Moves the cursor to the top of the screen.",
        "; @mustwait at least 2",
        "; @0tick",
        "reset_cursor_y:",
        f"    RAWTRG 1,901,2,585,3,375,36,1,51,{CURSOR},28,0,29,0,10,0,30,0,85,2,71,{CURSOR_ORIGIN},100,1,101,2;",
    ]
    for code, rects in glyphs.items():
        n = len(rects)
        out += ["", f"; Prints the character `{char_name(code)}` ({n} particle{'s' * (n != 1)}).", "; @0tick",
                f"print_char_{code:02x}:"]
        # an empty routine can't be spawned (E0035)
        out += [f"    RAWTRG {spawn_particle(*r)}" for r in rects] or ["    nop"]
    (HERE / f"{name}.tasm").write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
    pixels = sum(len(set().union(*map(cells, r))) for r in glyphs.values())
    print(f"{name}: {len(glyphs)} characters, {sum(map(len, glyphs.values()))} particles for {pixels} pixels")
    return glyphs

def cursor_object(group=CURSOR):
    return f"1,1816,2,{CURSOR_START[0]},3,{CURSOR_START[1]},57,{group},155,2,128,0.25,129,0.25,36,1,80,0;"

if __name__ == "__main__":
    main()