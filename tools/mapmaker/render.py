"""Pictures of a map, to look at while building it: from above and at a slant."""

import struct
import zlib

COLORS = {
    "grass_block": (105, 150, 60), "podzol": (105, 75, 40), "coarse_dirt": (120, 90, 60),
    "dirt": (134, 96, 67), "stone": (125, 125, 125), "cobblestone": (110, 110, 110),
    "andesite": (135, 137, 137), "diorite": (190, 190, 192), "gravel": (135, 128, 125),
    "sand": (219, 207, 163), "red_sand": (190, 102, 33), "sandstone": (210, 196, 140),
    "smooth_sandstone": (224, 214, 165), "cut_sandstone": (217, 201, 147),
    "red_sandstone": (181, 97, 30), "cut_red_sandstone": (189, 101, 31),
    "chiseled_sandstone": (200, 185, 130), "chiseled_red_sandstone": (170, 85, 25),
    "snow_block": (240, 250, 252), "snow": (245, 252, 255), "packed_ice": (140, 180, 240),
    "blue_ice": (115, 168, 250), "mycelium": (115, 98, 110), "soul_soil": (75, 58, 46),
    "soul_sand": (80, 62, 50), "moss_block": (90, 110, 45), "gold_block": (248, 208, 62),
    "iron_block": (220, 220, 220), "diamond_block": (100, 230, 225),
    "emerald_block": (45, 210, 90), "glowstone": (255, 216, 130),
    "sea_lantern": (200, 235, 225), "bricks": (150, 97, 83),
    "obsidian": (20, 15, 30), "coal_block": (25, 25, 25), "bookshelf": (150, 120, 75),
    "mushroom_stem": (220, 213, 195), "red_mushroom_block": (200, 45, 40),
    "brown_mushroom_block": (150, 112, 80), "pumpkin": (200, 120, 25),
    "hay_block": (180, 150, 15), "iron_bars": (150, 150, 150), "chest": (170, 120, 40),
    "ender_chest": (40, 70, 70), "furnace": (100, 100, 100), "crafting_table": (140, 100, 60),
    "enchanting_table": (140, 40, 60), "poppy": (200, 30, 30), "dandelion": (250, 230, 50),
    "grass": (90, 135, 50), "fern": (80, 125, 45), "dead_bush": (140, 100, 50),
    "red_tulip": (200, 40, 30), "orange_tulip": (230, 130, 30), "allium": (180, 120, 220),
    "azure_bluet": (220, 225, 220), "oxeye_daisy": (235, 235, 215),
    "red_mushroom": (200, 45, 40), "brown_mushroom": (150, 112, 80),
    "magma_block": (205, 85, 25), "water": (50, 90, 200), "lava": (230, 110, 20), "vine": (60, 110, 40),
    "clay": (160, 166, 178), "ice": (160, 195, 250), "granite": (150, 105, 87),
    "polished_granite": (155, 108, 90), "end_stone": (220, 223, 160),
    "netherrack": (100, 40, 40), "melon": (110, 145, 30), "glass": (210, 235, 240),
    "redstone_lamp": (240, 180, 90), "lapis_block": (35, 70, 140),
    "redstone_block": (175, 25, 5), "sponge": (195, 192, 75), "torch": (255, 220, 120),
    "beacon": (120, 230, 225), "tall_grass": (90, 135, 50), "large_fern": (80, 125, 45),
    "rose_bush": (170, 40, 40), "peony": (220, 170, 200), "lilac": (200, 160, 200),
    "sunflower": (245, 210, 60), "ladder": (150, 115, 65), "cobweb": (230, 230, 230),
    "blue_orchid": (45, 165, 230), "lily_pad": (35, 100, 30), "hopper": (75, 75, 75),
    "anvil": (70, 70, 70), "white_tulip": (225, 235, 225), "pink_tulip": (230, 180, 220),
    "note_block": (100, 65, 45), "cauldron": (65, 65, 65), "bedrock": (85, 85, 85),
    "daylight_detector": (130, 115, 95), "rail": (125, 110, 90), "fire": (240, 140, 30),
    "dropper": (120, 120, 120), "cocoa": (150, 85, 35), "melon_stem": (90, 130, 40),
}
FAMILY = (
    ("dark_oak", (66, 43, 21)), ("spruce", (110, 82, 48)), ("birch", (195, 176, 123)),
    ("jungle", (150, 108, 76)), ("oak", (162, 131, 79)), ("quartz", (235, 229, 222)),
    ("dark_prismarine", (52, 92, 76)), ("prismarine", (100, 165, 150)),
    ("purpur", (170, 125, 170)), ("nether_brick", (44, 22, 26)),
    ("blackstone", (42, 36, 42)), ("mossy", (105, 120, 90)), ("stone_brick", (122, 122, 122)),
    ("polished_diorite", (195, 195, 197)), ("sandstone", (210, 196, 140)),
    ("smooth_stone", (160, 160, 160)), ("polished_andesite", (132, 135, 134)),
    ("acacia", (168, 90, 50)), ("iron", (200, 200, 200)), ("stone", (125, 125, 125)),
    ("_ore", (120, 120, 120)), ("brick", (150, 97, 83)), ("rail", (125, 110, 90)),
    ("torch", (255, 220, 120)), ("lever", (110, 90, 70)), ("piston", (150, 130, 95)),
    ("diorite", (190, 190, 192)), ("cobblestone", (110, 110, 110)),
)
DYES = {
    "white": (230, 235, 236), "orange": (234, 118, 20), "magenta": (190, 70, 180),
    "light_blue": (58, 175, 217), "yellow": (248, 198, 39), "lime": (112, 185, 25),
    "pink": (237, 141, 172), "gray": (70, 75, 80), "light_gray": (142, 142, 134),
    "cyan": (21, 137, 145), "purple": (121, 42, 172), "blue": (53, 57, 157),
    "brown": (114, 71, 40), "green": (84, 109, 27), "red": (160, 39, 34),
    "black": (25, 26, 30),
}


def color(name):
    if name in COLORS:
        return COLORS[name]
    for dye in sorted(DYES, key=len, reverse=True):
        if name.startswith(dye + "_"):
            r, g, b = DYES[dye]
            if name.endswith("terracotta"):
                return ((r + 150) // 2, (g + 95) // 2, (b + 70) // 2)
            return r, g, b
    if name.endswith("leaves"):
        return (55, 110, 40)
    if name == "terracotta":
        return (152, 94, 68)
    for part, found in FAMILY:
        if part in name:
            return found
    return (200, 80, 200)


def png(path, width, height, pixels):
    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data
                + struct.pack(">I", zlib.crc32(kind + data)))

    rows = b"".join(b"\0" + bytes(pixels[y * width * 3:(y + 1) * width * 3])
                    for y in range(height))
    with open(path, "wb") as out:
        out.write(b"\x89PNG\r\n\x1a\n"
                  + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                  + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))


class Canvas:
    def __init__(self, width, height):
        self.width, self.height = width, height
        self.pixels = bytearray((150, 190, 230) * (width * height))

    def span(self, x1, x2, y, rgb):
        if 0 <= y < self.height:
            x1, x2 = max(0, x1), min(self.width, x2)
            if x2 > x1:
                start = y * self.width * 3
                self.pixels[start + x1 * 3:start + x2 * 3] = bytes(rgb) * (x2 - x1)


def shade(rgb, by):
    return tuple(max(0, min(255, int(c * by))) for c in rgb)


def top(blocks, path, ceiling=96, scale=4, level=60):
    """From above, lighter where higher. Signs and the platform are left out.
    `level` is about the height of the ground."""
    highest = {}
    for (x, y, z), (name, _) in blocks.cells.items():
        if y < ceiling and "sign" not in name and name != "barrier" and y > highest.get((x, z), (-999,))[0]:
            highest[(x, z)] = (y, name)
    xs, zs = [x for x, _ in highest], [z for _, z in highest]
    left, up = min(xs) - 3, min(zs) - 3
    canvas = Canvas((max(xs) - left + 4) * scale, (max(zs) - up + 4) * scale)
    for (x, z), (y, name) in highest.items():
        rgb = shade(color(name), 0.75 + (y - level) * 0.018)
        for row in range(scale):
            canvas.span((x - left) * scale, (x - left + 1) * scale,
                        (z - up) * scale + row, rgb)
    png(path, canvas.width, canvas.height, canvas.pixels)


def slim(name):
    """Whether a block is drawn as a stalk, and hides nothing behind it."""
    return name.endswith(("_fence", "_wall", "iron_bars", "_tulip", "torch")) or name in (
        "grass", "fern", "dead_bush", "poppy", "dandelion", "allium", "azure_bluet",
        "oxeye_daisy", "red_mushroom", "brown_mushroom", "tall_grass", "large_fern",
        "blue_orchid", "rose_bush", "peony", "lilac", "sunflower", "ladder", "vine",
        "lever", "cobweb")


def slant(blocks, path, keep=lambda x, y, z: True, scale=4):
    """Seen from the south-east and above."""
    cells = {pos: state for pos, state in blocks.cells.items()
             if keep(*pos) and "sign" not in state[0] and state[0] != "barrier"}
    whole = {pos for pos, state in cells.items() if not slim(state[0])}
    half, quarter = scale, scale // 2 or 1

    def at(x, y, z):
        return (x - z) * half, (x + z) * quarter - y * scale

    points = [at(*pos) for pos in cells]
    left = min(p[0] for p in points) - half * 3
    up = min(p[1] for p in points) - scale * 3
    canvas = Canvas(max(p[0] for p in points) - left + half * 3,
                    max(p[1] for p in points) - up + scale * 4)
    for x, y, z in sorted(cells, key=lambda p: (p[0] + p[2] + p[1], p[1])):
        hidden = ((x + 1, y, z) in whole and (x, y + 1, z) in whole
                  and (x, y, z + 1) in whole)
        if hidden:
            continue
        name = cells[(x, y, z)][0]
        rgb = color(name)
        px, py = at(x, y, z)
        px, py = px - left, py - up
        if slim(name):
            for row in range(quarter, scale + quarter):
                canvas.span(px - 1, px + 1, py + row, shade(rgb, 0.8))
            continue
        # Top face as a flat diamond, then the two sides.
        for row in range(-quarter, quarter):
            width = half - abs(row) * half // (quarter + 1)
            canvas.span(px - width, px + width, py + row, shade(rgb, 1.12))
        for column in range(half):
            drop = column * quarter // half
            for row in range(scale):
                canvas.span(px - half + column, px - half + column + 1,
                            py + drop + row, shade(rgb, 0.82))
                canvas.span(px + half - 1 - column, px + half - column,
                            py + drop + row, shade(rgb, 0.64))
    png(path, canvas.width, canvas.height, canvas.pixels)
