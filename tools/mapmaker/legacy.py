"""Reads the blocks of a Minecraft 1.8 world, whose blocks are numbers, as the
named block states of 1.20.1. The files may come from strangers: sizes are
limited and what is not understood is an error."""

import json
import re
import struct
import zlib

from .java import Byte, Ints
from .voxel import Blocks

MAX_NBT = 32 << 20
MAX_REGION = 16 << 20

DYES = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
        "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black")
WOODS = ("oak", "spruce", "birch", "jungle", "acacia", "dark_oak")
# The directions as chests, ladders, signs and droppers count them.
SIX = ("down", "up", "north", "south", "west", "east")
# Clockwise from the south, as beds, gates and cocoa count them.
AROUND = ("south", "west", "north", "east")
STEP = {"north": (0, -1), "east": (1, 0), "south": (0, 1), "west": (-1, 0)}
OPPOSITE = {"north": "south", "south": "north", "east": "west", "west": "east",
            "up": "down", "down": "up"}
CLOCKWISE = {"north": "east", "east": "south", "south": "west", "west": "north"}


# --- NBT and region files --------------------------------------------------

class _Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, length):
        if length < 0 or self.at + length > len(self.data):
            raise ValueError("the data ends early")
        self.at += length
        return self.data[self.at - length:self.at]

    def number(self, form):
        return struct.unpack(form, self.take(struct.calcsize(form)))[0]

    def text(self):
        return self.take(self.number(">H")).decode("utf-8", "replace")

    def value(self, kind, depth=0):
        if depth > 48:
            raise ValueError("the data is nested too deep")
        if kind in (1, 2, 3, 4, 5, 6):
            return self.number(">" + "bhiqfd"[kind - 1])
        if kind == 7:
            return self.take(self.number(">i"))
        if kind == 8:
            return self.text()
        if kind == 9:
            inner, length = self.number(">b"), self.number(">i")
            if length > len(self.data):
                raise ValueError("a list is too long")
            return [self.value(inner, depth + 1) for _ in range(length)] if inner else []
        if kind == 10:
            found = {}
            while inner := self.number(">b"):
                name = self.text()
                found[name] = self.value(inner, depth + 1)
            return found
        if kind == 11:
            length = self.number(">i")
            return list(struct.unpack(f">{length}i", self.take(length * 4)))
        raise ValueError(f"unknown kind of data {kind}")


def read_nbt(data):
    reader = _Reader(data)
    if reader.number(">b") != 10:
        raise ValueError("not NBT data")
    reader.text()
    return reader.value(10)


def _unpack(data, kind):
    # 1 is gzip and 2 is zlib.
    unpacker = zlib.decompressobj(31 if kind == 1 else 15)
    plain = unpacker.decompress(data, MAX_NBT)
    if unpacker.unconsumed_tail:
        raise ValueError("a chunk unpacks to too much")
    return plain


def chunks(folder):
    """The `Level` of every chunk of the overworld."""
    for path in sorted((folder / "region").iterdir()):
        if path.is_symlink() or not re.fullmatch(r"r\.-?\d+\.-?\d+\.mca", path.name):
            continue
        if path.stat().st_size > MAX_REGION:
            raise ValueError(f"{path.name} is too large")
        data = path.read_bytes()
        for index in range(1024):
            sector = int.from_bytes(data[index * 4:index * 4 + 3], "big")
            if not sector:
                continue
            start = sector * 4096
            length = int.from_bytes(data[start:start + 4], "big")
            packed = data[start + 5:start + 4 + length]
            yield read_nbt(_unpack(packed, data[start + 4]))["Level"]


# --- Numbers to names ------------------------------------------------------

SIMPLE = {
    4: "cobblestone", 7: "bedrock", 13: "gravel", 14: "gold_ore", 15: "iron_ore",
    16: "coal_ore", 20: "glass", 21: "lapis_ore", 22: "lapis_block", 25: "note_block",
    30: "cobweb", 32: "dead_bush", 37: "dandelion", 39: "brown_mushroom",
    40: "red_mushroom", 41: "gold_block", 42: "iron_block", 45: "bricks", 46: "tnt",
    47: "bookshelf", 48: "mossy_cobblestone", 49: "obsidian", 51: "fire", 52: "spawner",
    56: "diamond_ore", 57: "diamond_block", 58: "crafting_table", 70: "stone_pressure_plate",
    72: "oak_pressure_plate", 73: "redstone_ore", 79: "ice", 80: "snow_block",
    81: "cactus", 82: "clay", 83: "sugar_cane", 87: "netherrack", 88: "soul_sand",
    89: "glowstone", 103: "melon", 111: "lily_pad", 112: "nether_bricks",
    116: "enchanting_table", 121: "end_stone", 122: "dragon_egg", 123: "redstone_lamp",
    129: "emerald_ore", 133: "emerald_block", 138: "beacon", 152: "redstone_block",
    153: "nether_quartz_ore", 165: "slime_block", 166: "barrier", 169: "sea_lantern",
    172: "terracotta", 173: "coal_block", 174: "packed_ice", 147: "light_weighted_pressure_plate",
    148: "heavy_weighted_pressure_plate", 84: "jukebox", 137: "command_block",
}
VARIANT = {
    1: ("stone", "granite", "polished_granite", "diorite", "polished_diorite", "andesite",
        "polished_andesite"),
    3: ("dirt", "coarse_dirt", "podzol"),
    5: tuple(f"{wood}_planks" for wood in WOODS),
    12: ("sand", "red_sand"),
    19: ("sponge", "wet_sponge"),
    24: ("sandstone", "chiseled_sandstone", "cut_sandstone"),
    31: ("dead_bush", "grass", "fern"),
    35: tuple(f"{dye}_wool" for dye in DYES),
    38: ("poppy", "blue_orchid", "allium", "azure_bluet", "red_tulip", "orange_tulip",
         "white_tulip", "pink_tulip", "oxeye_daisy"),
    95: tuple(f"{dye}_stained_glass" for dye in DYES),
    97: ("stone", "cobblestone", "stone_bricks", "mossy_stone_bricks",
         "cracked_stone_bricks", "chiseled_stone_bricks"),
    98: ("stone_bricks", "mossy_stone_bricks", "cracked_stone_bricks",
         "chiseled_stone_bricks"),
    159: tuple(f"{dye}_terracotta" for dye in DYES),
    168: ("prismarine", "prismarine_bricks", "dark_prismarine"),
    171: tuple(f"{dye}_carpet" for dye in DYES),
    179: ("red_sandstone", "chiseled_red_sandstone", "cut_red_sandstone"),
}
STAIRS = {53: "oak", 67: "cobblestone", 108: "brick", 109: "stone_brick",
          114: "nether_brick", 128: "sandstone", 134: "spruce", 135: "birch",
          136: "jungle", 156: "quartz", 163: "acacia", 164: "dark_oak",
          180: "red_sandstone"}
SLABS = ("smooth_stone", "sandstone", "petrified_oak", "cobblestone", "brick",
         "stone_brick", "nether_brick", "quartz")
# Blocks that join their neighbours. The sides are filled in by `join`.
JOINING = {85: "oak_fence", 113: "nether_brick_fence", 188: "spruce_fence",
           189: "birch_fence", 190: "jungle_fence", 191: "dark_oak_fence",
           192: "acacia_fence", 101: "iron_bars", 102: "glass_pane"}
GATES = {107: "oak", 183: "spruce", 184: "birch", 185: "jungle", 186: "dark_oak",
         187: "acacia"}
DOORS = {64: "oak", 71: "iron", 193: "spruce", 194: "birch", 195: "jungle",
         196: "acacia", 197: "dark_oak"}
RAIL_SHAPES = ("north_south", "east_west", "ascending_east", "ascending_west",
               "ascending_north", "ascending_south", "south_east", "south_west",
               "north_west", "north_east")
TALL_PLANTS = ("sunflower", "lilac", "tall_grass", "large_fern", "rose_bush", "peony")
MUSHROOM_SIDES = {
    1: "up north west", 2: "up north", 3: "up north east", 4: "up west", 5: "up",
    6: "up east", 7: "up south west", 8: "up south", 9: "up south east",
    14: "up down north south east west",
}
SKULLS = ("skeleton_skull", "wither_skeleton_skull", "zombie_head", "player_head",
          "creeper_head")
POTTED = {
    "red_flower": VARIANT[38], "yellow_flower": ("dandelion",),
    "sapling": tuple(f"{wood}_sapling" for wood in WOODS),
    "red_mushroom": ("red_mushroom",), "brown_mushroom": ("brown_mushroom",),
    "cactus": ("cactus",), "deadbush": ("dead_bush",), "tallgrass": ("", "", "fern"),
    6: tuple(f"{wood}_sapling" for wood in WOODS), 31: ("", "", "fern"),
    32: ("dead_bush",), 37: ("dandelion",), 38: VARIANT[38], 39: ("brown_mushroom",),
    40: ("red_mushroom",), 81: ("cactus",),
}


def _yes(flag):
    return "true" if flag else "false"


def _axis(data):
    return ("y", "x", "z")[data >> 2 & 3]


def state(number, data):
    """A block's name and properties, as far as it can be told alone."""
    if number in SIMPLE:
        return SIMPLE[number], {}
    if number in VARIANT:
        return VARIANT[number][data], {}
    if number in STAIRS:
        return f"{STAIRS[number]}_stairs", {
            "facing": ("east", "west", "south", "north")[data & 3],
            "half": "top" if data & 4 else "bottom", "shape": "straight"}
    if number in (43, 181, 125, 44, 182, 126):
        if number in (43, 44):
            whole = {8: "smooth_stone", 9: "smooth_sandstone", 15: "smooth_quartz"}
            if number == 43 and data in whole:
                return whole[data], {}
            name = SLABS[data & 7]
        elif number in (181, 182):
            if number == 181 and data == 8:
                return "smooth_red_sandstone", {}
            name = "red_sandstone"
        else:
            name = WOODS[data & 7]
        full = number in (43, 181, 125)
        return f"{name}_slab", {
            "type": "double" if full else "top" if data & 8 else "bottom"}
    if number in JOINING:
        return JOINING[number], {}
    if number == 160:
        return f"{DYES[data]}_stained_glass_pane", {}
    if number == 139:
        return ("cobblestone_wall", "mossy_cobblestone_wall")[data], {}
    if number in GATES:
        return f"{GATES[number]}_fence_gate", {
            "facing": AROUND[data & 3], "open": _yes(data & 4), "in_wall": "false",
            "powered": "false"}
    if number in DOORS:
        # The other half completes it, in `_finish`.
        if data & 8:
            return f"{DOORS[number]}_door", {
                "half": "upper", "hinge": "right" if data & 1 else "left",
                "powered": _yes(data & 2)}
        return f"{DOORS[number]}_door", {
            "half": "lower", "facing": ("east", "south", "west", "north")[data & 3],
            "open": _yes(data & 4)}
    if number == 2:
        return "grass_block", {"snowy": "false"}
    if number == 110:
        return "mycelium", {"snowy": "false"}
    if number == 6:
        return f"{WOODS[data & 7]}_sapling", {}
    if number in (8, 9, 10, 11):
        return "water" if number < 10 else "lava", {"level": str(data)}
    if number in (17, 162):
        wood = WOODS[(data & 3) + (4 if number == 162 else 0)]
        if data >= 12:
            return f"{wood}_wood", {"axis": "y"}
        return f"{wood}_log", {"axis": _axis(data)}
    if number in (18, 161):
        wood = WOODS[(data & 3) + (4 if number == 161 else 0)]
        return f"{wood}_leaves", {"persistent": "true", "distance": "7"}
    if number in (23, 158):
        return "dispenser" if number == 23 else "dropper", {
            "facing": SIX[data & 7], "triggered": "false"}
    if number == 26:
        return "bed", {"facing": AROUND[data & 3], "part": "head" if data & 8 else "foot",
                       "occupied": "false"}
    if number in (27, 28, 157):
        name = {27: "powered_rail", 28: "detector_rail", 157: "activator_rail"}[number]
        return name, {"shape": RAIL_SHAPES[data & 7], "powered": _yes(data & 8)}
    if number == 66:
        return "rail", {"shape": RAIL_SHAPES[data]}
    if number in (29, 33):
        return "piston" if number == 33 else "sticky_piston", {
            "facing": SIX[data & 7], "extended": _yes(data & 8)}
    if number == 34:
        return "piston_head", {"facing": SIX[data & 7], "short": "false",
                               "type": "sticky" if data & 8 else "normal"}
    if number in (50, 75, 76):
        name = "torch" if number == 50 else "redstone_torch"
        lit = {} if number == 50 else {"lit": _yes(number == 76)}
        if data in (1, 2, 3, 4):
            side = ("east", "west", "south", "north")[data - 1]
            return name.replace("torch", "wall_torch"), {"facing": side, **lit}
        return name, lit
    if number in (54, 146, 130, 61, 62):
        name = {54: "chest", 146: "trapped_chest", 130: "ender_chest"}.get(number, "furnace")
        props = {"facing": SIX[data] if data > 1 else "north"}
        if number in (54, 146):
            props["type"] = "single"
        if number in (61, 62):
            props["lit"] = _yes(number == 62)
        return name, props
    if number == 59:
        return "wheat", {"age": str(data)}
    if number == 60:
        return "farmland", {"moisture": str(data)}
    if number == 63:
        return "oak_sign", {"rotation": str(data)}
    if number == 68:
        return "oak_wall_sign", {"facing": SIX[data]}
    if number == 65:
        return "ladder", {"facing": SIX[data]}
    if number == 69:
        face, side = (("ceiling", "west"), ("wall", "east"), ("wall", "west"),
                      ("wall", "south"), ("wall", "north"), ("floor", "north"),
                      ("floor", "west"), ("ceiling", "north"))[data & 7]
        return "lever", {"face": face, "facing": side, "powered": _yes(data & 8)}
    if number in (77, 143):
        face, side = (("ceiling", "north"), ("wall", "east"), ("wall", "west"),
                      ("wall", "south"), ("wall", "north"), ("floor", "north"))[data & 7]
        return "stone_button" if number == 77 else "oak_button", {
            "face": face, "facing": side, "powered": "false"}
    if number == 78:
        return "snow", {"layers": str((data & 7) + 1)}
    if number in (86, 91):
        return "carved_pumpkin" if number == 86 else "jack_o_lantern", {
            "facing": AROUND[data & 3]}
    if number in (96, 167):
        return "oak_trapdoor" if number == 96 else "iron_trapdoor", {
            "facing": ("north", "south", "west", "east")[data & 3],
            "open": _yes(data & 4), "half": "top" if data & 8 else "bottom"}
    if number in (99, 100):
        if data in (10, 15):
            sides = "north south east west" + (" up down" if data == 15 else "")
            name = "mushroom_stem"
        else:
            sides = MUSHROOM_SIDES.get(data, "")
            name = "brown_mushroom_block" if number == 99 else "red_mushroom_block"
        return name, {side: _yes(side in sides.split()) for side in SIX}
    if number in (104, 105):
        return "pumpkin_stem" if number == 104 else "melon_stem", {"age": str(data)}
    if number == 106:
        return "vine", {side: _yes(data & bit) for side, bit in
                        (("south", 1), ("west", 2), ("north", 4), ("east", 8))}
    if number == 117:
        return "brewing_stand", {f"has_bottle_{i}": _yes(data >> i & 1) for i in range(3)}
    if number == 118:
        return ("water_cauldron", {"level": str(data)}) if data else ("cauldron", {})
    if number == 124:
        return "redstone_lamp", {"lit": "true"}
    if number == 127:
        return "cocoa", {"facing": AROUND[data & 3], "age": str(data >> 2)}
    if number == 132:
        return "tripwire", {}
    if number == 140:
        return "flower_pot", {}
    if number == 144:
        # The floor's skulls get their turn and all their kind from their data.
        return "skull", {"facing": SIX[data & 7]} if data & 7 > 1 else {}
    if number == 145:
        return ("anvil", "chipped_anvil", "damaged_anvil")[data >> 2], {
            "facing": AROUND[data & 3]}
    if number in (151, 178):
        return "daylight_detector", {"inverted": _yes(number == 178), "power": str(data)}
    if number == 154:
        return "hopper", {"facing": SIX[data & 7], "enabled": _yes(not data & 8)}
    if number == 155:
        if data > 1:
            return "quartz_pillar", {"axis": "yxz"[data - 2]}
        return ("quartz_block", "chiseled_quartz_block")[data], {}
    if number == 170:
        return "hay_block", {"axis": _axis(data)}
    if number == 175:
        if data & 8:
            return "tall_plant", {"half": "upper"}
        return TALL_PLANTS[data], {"half": "lower"}
    if number == 176:
        return "banner", {"rotation": str(data)}
    if number == 177:
        return "wall_banner", {"facing": SIX[data]}
    raise ValueError(f"unknown block {number}:{data}")


# --- What blocks are like --------------------------------------------------

_THIN = {
    "barrier", "beacon", "brewing_stand", "brown_mushroom", "cactus", "cauldron",
    "chest", "cobweb", "cocoa", "daylight_detector", "dead_bush", "dragon_egg",
    "enchanting_table", "ender_chest", "farmland", "fern", "fire", "flower_pot",
    "glass", "glass_pane", "grass", "hopper", "ice", "iron_bars", "ladder", "large_fern",
    "lava", "lever", "lilac", "lily_pad", "melon", "melon_stem", "peony", "piston",
    "carved_pumpkin", "jack_o_lantern", "pumpkin_stem", "rail", "red_mushroom",
    "rose_bush", "slime_block", "snow", "spawner", "sugar_cane", "sunflower",
    "sticky_piston", "piston_head", "tall_grass", "trapped_chest", "tripwire", "vine",
    "water", "water_cauldron", "wheat", *VARIANT[38], "dandelion",
}
_THIN_ENDS = (
    "_anvil", "anvil", "_banner", "_bed", "_button", "_carpet", "_door", "_fence",
    "_fence_gate", "_glass", "_glass_pane", "_head", "_leaves", "_plate", "_rail",
    "_sapling", "_sign", "_skull", "_slab", "_stairs", "_trapdoor", "torch", "_wall",
)
_OPEN = {
    "air", "brown_mushroom", "cobweb", "dead_bush", "fern", "fire", "grass",
    "large_fern", "lava", "lever", "lilac", "melon_stem", "peony", "pumpkin_stem", "rail",
    "red_mushroom", "rose_bush", "sugar_cane", "sunflower", "tall_grass", "tripwire",
    "vine", "water", "wheat", "dandelion", *VARIANT[38],
}
_OPEN_ENDS = ("_banner", "_button", "_plate", "_rail", "_sapling", "_sign", "torch")


def full(cell):
    """Whether a block is an opaque cube, which fences and panes join to."""
    if cell is None:
        return False
    name, props = cell
    return props.get("type") == "double" or not (
        name in _THIN or name.endswith(_THIN_ENDS) or name.startswith("potted_"))


def passable(cell):
    """Whether a player can be where this block is."""
    if cell is None:
        return True
    name, props = cell
    if name.endswith("_fence_gate"):
        return props["open"] == "true"
    if name == "snow":
        return props["layers"] == "1"
    return name in _OPEN or name.endswith(_OPEN_ENDS)


def join(cells):
    """Fills in the states that 1.8 worked out from the neighbours: joined
    fences, panes, walls and vines, the corners of stairs, gates in walls."""
    changed = {}
    for (x, y, z), (name, props) in cells.items():
        def beside(side, x=x, y=y, z=z):
            return cells.get((x + STEP[side][0], y, z + STEP[side][1]))

        above = cells.get((x, y + 1, z))
        if name.endswith("_stairs"):
            shape = _corner(name, props, beside)
            if shape != "straight":
                changed[(x, y, z)] = (name, {**props, "shape": shape})
        elif name.endswith("_fence"):
            wooden = name != "nether_brick_fence"
            changed[(x, y, z)] = (name, {
                side: _yes(_fence_joins(beside(side), wooden)) for side in STEP})
        elif name == "iron_bars" or name.endswith("_pane"):
            changed[(x, y, z)] = (name, {
                side: _yes(_pane_joins(beside(side))) for side in STEP})
        elif name.endswith("_wall"):
            joined = {side: _wall_joins(beside(side)) for side in STEP}
            tall = full(above)
            over = above and above[0].endswith("_wall")
            new = {side: "none" if not joined[side] else
                   "tall" if tall or (over and _wall_joins(cells.get(
                       (x + STEP[side][0], y + 1, z + STEP[side][1])))) else "low"
                   for side in STEP}
            line = tuple(joined[side] for side in ("north", "east", "south", "west"))
            straight = line in ((True, False, True, False), (False, True, False, True))
            new["up"] = _yes(not straight or above is not None)
            changed[(x, y, z)] = (name, new)
        elif name.endswith("_fence_gate"):
            side = CLOCKWISE[props["facing"]]
            if any((beside(s) or ("",))[0].endswith("_wall") for s in (side, OPPOSITE[side])):
                changed[(x, y, z)] = (name, {**props, "in_wall": "true"})
        elif name == "vine":
            changed[(x, y, z)] = (name, {**props, "up": _yes(full(above))})
        elif name in ("chest", "trapped_chest"):
            for side, kind in ((CLOCKWISE[props["facing"]], "left"),
                               (OPPOSITE[CLOCKWISE[props["facing"]]], "right")):
                other = beside(side)
                if other and other[0] == name and other[1]["facing"] == props["facing"]:
                    changed[(x, y, z)] = (name, {**props, "type": kind})
    cells.update(changed)


def _fence_joins(cell, wooden):
    if cell is None:
        return False
    name = cell[0]
    if name.endswith("_fence"):
        return (name != "nether_brick_fence") == wooden
    return name.endswith("_fence_gate") or full(cell)


def _pane_joins(cell):
    return cell is not None and (
        cell[0] in ("iron_bars", "glass") or cell[0].endswith(("_pane", "_glass"))
        or full(cell))


def _wall_joins(cell):
    return cell is not None and (cell[0].endswith(("_wall", "_fence_gate")) or full(cell))


def _corner(name, props, beside):
    """The shape of a stair, by the rule of the game."""
    facing, half = props["facing"], props["half"]
    left = OPPOSITE[CLOCKWISE[facing]]

    def stair(side):
        cell = beside(side)
        if cell and cell[0].endswith("_stairs") and cell[1]["half"] == half:
            return cell[1]["facing"]
        return None

    behind = stair(facing)
    if behind and behind not in (facing, OPPOSITE[facing]):
        if stair(OPPOSITE[behind]) != facing:
            return "outer_left" if behind == left else "outer_right"
    front = stair(OPPOSITE[facing])
    if front and front not in (facing, OPPOSITE[facing]):
        if stair(front) != facing:
            return "inner_left" if front == left else "inner_right"
    return "straight"


# --- Block entities --------------------------------------------------------

def _plain(text, depth=0):
    """The words of a sign's line, which is JSON, without colors."""
    if depth == 0:
        try:
            text = json.loads(text)
        except ValueError:
            pass
    if depth > 8 or text is None:
        return ""
    if isinstance(text, dict):
        return _plain(text.get("text", ""), depth + 1) + "".join(
            _plain(part, depth + 1) for part in text.get("extra", ()))
    if isinstance(text, list):
        return "".join(_plain(part, depth + 1) for part in text)
    return re.sub("§.", "", str(text))


def _owner(data):
    """The face of a player's head, with its number as 1.16 and later write it."""
    owner = data.get("Owner")
    if not isinstance(owner, dict):
        return None
    new = {}
    digits = str(owner.get("Id", "")).replace("-", "")
    if re.fullmatch("[0-9a-fA-F]{32}", digits):
        new["Id"] = Ints(struct.unpack(">4i", bytes.fromhex(digits)))
    if owner.get("Name"):
        new["Name"] = owner["Name"]
    textures = owner.get("Properties", {}).get("textures", [])
    if textures:
        new["Properties"] = {"textures": [
            {key: value for key, value in textures[0].items()
             if key in ("Value", "Signature")}]}
    return new or None


def _finish(blocks, found, bed_color):
    """Completes the blocks that need their other half or their data."""
    cells = blocks.cells
    for (x, y, z), (name, props) in list(cells.items()):
        at = (x, y, z)
        data = found.get(at, {})
        if name == "bed":
            color = bed_color(at)
            cells[at] = (f"{color}_bed", props)
        elif name.endswith("_door"):
            other = cells.get((x, y + (1 if props["half"] == "lower" else -1), z))
            if other is None or other[0] != name or other[1]["half"] == props["half"]:
                # Half a door is nothing in the game either.
                del cells[at]
            elif props["half"] == "lower":
                whole = {**other[1], **props}
                cells[at] = (name, whole)
                cells[(x, y + 1, z)] = (name, {**whole, "half": "upper"})
        elif name == "tall_plant":
            below = cells.get((x, y - 1, z))
            if below and below[1].get("half") == "lower":
                cells[at] = (below[0], props)
            else:
                del cells[at]
        elif name == "skull":
            kind = SKULLS[data.get("SkullType", 0)]
            if props:
                kind = kind.replace("_skull", "_wall_skull").replace("_head", "_wall_head")
            else:
                props = {"rotation": str(data.get("Rot", 0) & 15)}
            cells[at] = (kind, props)
            entity = {"id": "minecraft:skull", "keepPacked": Byte(0)}
            owner = _owner(data) if "player" in kind else None
            if owner:
                entity["SkullOwner"] = owner
            blocks.entities[at] = entity
        elif name in ("banner", "wall_banner"):
            # 1.8 counts these colors from black.
            cells[at] = (f"{DYES[15 - (data.get('Base', 0) & 15)]}_{name}", props)
            blocks.entities[at] = {
                "id": "minecraft:banner", "keepPacked": Byte(0),
                "Patterns": [{"Pattern": str(p["Pattern"]), "Color": 15 - (p["Color"] & 15)}
                             for p in data.get("Patterns", [])[:16]]}
        elif name == "flower_pot":
            item = data.get("Item", 0)
            item = item.removeprefix("minecraft:") if isinstance(item, str) else item
            kinds, number = POTTED.get(item, ()), data.get("Data", 0)
            if number < len(kinds) and kinds[number]:
                cells[at] = (f"potted_{kinds[number]}", {})
        elif name in ("oak_sign", "oak_wall_sign"):
            blocks.signs[at] = [_plain(data.get(f"Text{line}", "")) for line in range(1, 5)]
        elif name in ("beacon", "hopper", "dropper", "dispenser", "daylight_detector",
                      "brewing_stand", "jukebox"):
            blocks.entities[at] = {"id": f"minecraft:{name}", "keepPacked": Byte(0)}


def read(folder, bed_color):
    """The blocks of a world. `bed_color` names the color of the bed at a
    place, as 1.8 only knows red ones. Entities are left out."""
    blocks = Blocks()
    known, found, unknown = {}, {}, {}
    for level in chunks(folder):
        for data in level.get("TileEntities", []):
            found[(data["x"], data["y"], data["z"])] = data
        for section in level["Sections"]:
            numbers, more = section["Blocks"], section["Data"]
            if section.get("Add") and any(section["Add"]):
                raise ValueError("blocks with numbers above 255")
            if not any(numbers):
                continue
            left, low, near = level["xPos"] * 16, section["Y"] * 16, level["zPos"] * 16
            for index, number in enumerate(numbers):
                if not number:
                    continue
                key = number, more[index >> 1] >> (index & 1) * 4 & 15
                if key not in known:
                    try:
                        known[key] = state(*key)
                    except (ValueError, KeyError, IndexError):
                        unknown[key] = known[key] = None
                at = left + (index & 15), low + (index >> 8), near + (index >> 4 & 15)
                blocks.cells[at] = known[key]
    if unknown:
        raise ValueError(f"unknown blocks: {sorted(unknown)}")
    _finish(blocks, found, bed_color)
    join(blocks.cells)
    return blocks
