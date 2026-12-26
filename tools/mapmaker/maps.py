"""The layout of each map that comes with Rustbed, and the lobby."""

import math

from . import themes
from .parts import (EAST, FLOOR, NORTH, SOUTH, UP, WEST, base, diamond, emerald,
                    lamp, waiting)
from .themes import blob, disc
from .voxel import Blocks, Island


def corners(b, half_x, half_z):
    """The signs that bound where players can build."""
    b.sign(-half_x, 54, -half_z, SOUTH, "[corner]")
    b.sign(half_x, 92, half_z, SOUTH, "[corner]")


def finish(b, t, half_x, half_z):
    waiting(b, t)
    corners(b, half_x, half_z)
    b.sign(0, 93, 8, NORTH, "[center]")


def eight(t, middle, seed):
    """Two islands on each side, all the same distance from their neighbours,
    with a diamond island at each of the four corners."""
    b = Blocks()
    middle(b, t)
    island = base(t, seed)
    gem = diamond(t, seed + 100)
    team = 0
    for side in range(4):
        for offset in (-33, 33):
            x, z = offset, -80
            for _ in range(side):
                x, z = -z, x
            b.stamp(island, x, z, side, team)
            team += 1
        x, z = 53, -53
        for _ in range(side):
            x, z = -z, x
        b.stamp(gem, x, z, side)
    for x, z in ((0, -10), (10, 0), (0, 10), (-10, 0)):
        emerald(b, t, x, UP if t is themes.ORCHARD else FLOOR, z)
    finish(b, t, 100, 100)
    return b


def four(t, middle, seed, emeralds):
    b = Blocks()
    middle(b, t)
    island = base(t, seed)
    gem = diamond(t, seed + 100)
    for side in range(4):
        x, z, gx, gz = 0, -70, 47, -47
        for _ in range(side):
            x, z, gx, gz = -z, x, -gz, gx
        b.stamp(island, x, z, side, side)
        b.stamp(gem, gx, gz, side)
    for x, y, z in emeralds:
        emerald(b, t, x, y, z)
    finish(b, t, 90, 90)
    return b


def two(t, middle, seed):
    b = Blocks()
    middle(b, t)
    island = base(t, seed)
    gem = diamond(t, seed + 100)
    for index, side in enumerate((0, 2)):
        b.stamp(island, 0, -66 if side == 0 else 66, side, index)
    for side in (1, 3):
        b.stamp(gem, 42 if side == 1 else -42, 0, side)
    for x in (-13, 13):
        emerald(b, t, x, FLOOR, 0)
    finish(b, t, 56, 84)
    return b


def amber_orchard():
    return eight(themes.ORCHARD, themes.orchard_middle, 201)


def dune_ruins():
    return eight(themes.DUNES, themes.dunes_middle, 301)


def frost_harbor():
    spots = ((8, FLOOR, 8), (-8, FLOOR, -8), (8, FLOOR, -8), (-8, FLOOR, 8))
    return four(themes.FROST, themes.frost_middle, 401, spots)


def glowcap_hollow():
    spots = ((9, FLOOR, 0), (-9, FLOOR, 0), (0, FLOOR, 9), (0, FLOOR, -9))
    return four(themes.GLOW, themes.glow_middle, 501, spots)


def sky_temple():
    return two(themes.TEMPLE, themes.temple_middle, 601)


def neon_district():
    return two(themes.NEON, themes.neon_middle, 701)


def cinder_crater():
    """Four small diamond islands, and the emeralds inside the volcano."""
    t = themes.CINDER
    b = Blocks()
    themes.cinder_middle(b, t)
    island = base(t, 901)
    for index, side in enumerate((0, 2)):
        b.stamp(island, 0, -68 if side == 0 else 68, side, index)
    gem = diamond(t, 1001)
    for x, z, side in ((41, -23, 1), (41, 23, 1), (-41, -23, 3), (-41, 23, 3)):
        b.stamp(gem, x, z, side)
    for x in (-6, 6):
        emerald(b, t, x, UP, 0)
    finish(b, t, 56, 86)
    return b


def windmill_fields():
    """The emeralds are on two jetties in the canal of the middle."""
    t = themes.FIELDS
    b = Blocks()
    themes.fields_middle(b, t)
    island = base(t, 1101)
    for index, side in enumerate((0, 2)):
        b.stamp(island, 0, -65 if side == 0 else 65, side, index)
    gem = diamond(t, 1201)
    for side in (1, 3):
        b.stamp(gem, 47 if side == 1 else -47, 0, side)
    for x in (-9, 9):
        for z in (-3, -2, 2, 3):
            b.set(x, FLOOR, z, "birch_planks")
        emerald(b, t, x, FLOOR, 0)
    finish(b, t, 60, 84)
    return b


# --- Lobby -----------------------------------------------------------------

MODES = (("solo", "red"), ("doubles", "orange"), ("3v3v3v3", "lime"),
         ("4v4v4v4", "light_blue"), ("4v4", "magenta"))


def pavilion(b, x, z, color, mode):
    """Where a mode's guide stands, open to the plaza."""
    disc(b, x, FLOOR, z, 3.2, "polished_andesite")
    disc(b, x, FLOOR, z, 1.6, f"{color}_terracotta")
    for dx in (-2, 2):
        for dz in (-2, 1):
            b.fill(x + dx, UP, z + dz, x + dx, UP + 3, z + dz,
                   "stripped_dark_oak_log[axis=y]")
    for dx in range(-3, 4):
        for dz in range(-3, 3):
            rim = abs(dx) == 3 or dz in (-3, 2)
            if rim:
                b.set(x + dx, UP + 4, z + dz, "dark_oak_slab[type=bottom]")
            else:
                b.set(x + dx, UP + 4, z + dz, f"{color}_wool")
    for dx in range(-1, 2):
        for dz in range(-1, 1):
            b.set(x + dx, UP + 5, z + dz, f"{color}_wool")
    b.set(x, UP + 6, z - 1, "glowstone")
    b.fill(x - 1, UP, z - 2, x + 1, UP + 2, z - 2, f"{color}_stained_glass")
    b.set(x, UP + 1, z - 2, "sea_lantern")
    b.sign(x, UP, z, SOUTH, "[play]", mode)


def fountain(b, x, z):
    disc(b, x, UP, z, 5.2, "stone_bricks", 4.1)
    disc(b, x, FLOOR, z, 4.1, "prismarine_bricks")
    disc(b, x, UP, z, 4.1, "light_blue_stained_glass")
    b.fill(x, UP, z, x, UP + 3, z, "prismarine_bricks")
    disc(b, x, UP + 4, z, 2.2, "quartz_slab[type=top]")
    b.set(x, UP + 4, z, "sea_lantern")
    b.fill(x, UP + 5, z, x, UP + 6, z, "light_blue_stained_glass")
    for dx, dz in ((2, 0), (-2, 0), (0, 2), (0, -2)):
        b.fill(x + dx, UP + 1, z + dz, x + dx, UP + 3, z + dz,
               "light_blue_stained_glass")


def cherry(b, x, z, seed):
    b.fill(x, UP, z, x, UP + 4, z, "birch_log[axis=y]")
    blob(b, x, UP + 6, z, 3, 2, ("pink_wool", "pink_terracotta", "white_wool"), seed)


def parkour(b):
    """A climb of single blocks up to the lookout."""
    colors = ("red", "orange", "yellow", "lime", "light_blue", "blue", "purple", "magenta")
    x, z, y = 24, 6, UP
    steps = ((2, -2), (0, -3), (-1, -3), (-3, -1), (-2, -2), (0, -3), (2, -2),
             (3, 0), (2, -2), (0, -3), (-2, -2), (-3, 0), (-2, -2), (0, -3))
    for index, (dx, dz) in enumerate(steps):
        b.set(x, y, z, f"{colors[index % 8]}_wool")
        x, z, y = x + dx, z + dz, y + 1
    # The lookout at the top.
    disc(b, x, y - 1, z - 2, 4.3, "quartz_block")
    disc(b, x, y, z - 2, 4.3, "birch_fence", 3.2)
    for dz in (2, 3, 4):
        for dx in (-1, 0, 1):
            b.set(x + dx, y, z - 2 + dz, "air")
    b.set(x, y - 1, z, "gold_block")
    for dx, dz in ((-3, -2), (3, -2), (0, -5)):
        b.fill(x + dx, y, z - 2 + dz + 2, x + dx, y + 2, z - 2 + dz + 2, "birch_fence")
        b.set(x + dx, y + 3, z - 2 + dz + 2, "sea_lantern")


def lobby():
    b = Blocks()
    t = themes.ORCHARD

    def top(x, z, edge):
        return "grass_block" if edge < 0.86 else "smooth_stone"

    under = ((2.5, ("dirt",)), (8, ("stone", "andesite")),
             (99, ("stone", "cobblestone", "andesite")))
    island = Island(b, 801, 0, 0, FLOOR, 34, 32, 22, top, under,
                    wobble=0.1, fringe="cobblestone_wall")
    # The plaza and its paths.
    disc(b, 0, FLOOR, 2, 13, "stone_bricks")
    disc(b, 0, FLOOR, 2, 12, "polished_andesite", 10.5)
    disc(b, 0, FLOOR, 2, 7, "smooth_stone", 6)
    for z in range(8, 27):
        for x in range(-2, 3):
            b.set(x, FLOOR, z, "stone_bricks" if abs(x) == 2 else "smooth_stone")
    fountain(b, 0, 1)
    b.sign(0, UP, 16, NORTH, "[lobby]")
    spots = ((-18, -5), (-10, -13), (0, -16), (10, -13), (18, -5))
    for (x, z), (mode, color) in zip(spots, MODES):
        pavilion(b, x, z, color, mode)
    # Leaderboards on a wall to the west, and a player's own numbers near spawn.
    b.fill(-24, UP, 2, -24, UP + 5, 16, "quartz_bricks")
    b.fill(-24, UP + 6, 2, -24, UP + 6, 16, "quartz_slab[type=bottom]")
    for z in (2, 16):
        b.fill(-24, UP, z, -24, UP + 7, z, "quartz_pillar[axis=y]")
        b.set(-24, UP + 8, z, "sea_lantern")
    for z in (4, 9, 14):
        b.fill(-24, UP + 1, z - 1, -24, UP + 4, z + 1, "black_concrete")
        b.sign(-22, UP, z, EAST, "[board]")
    b.sign(-6, UP, 14, EAST, "[stats]")
    b.fill(-7, UP, 13, -7, UP + 1, 15, "bookshelf")
    parkour(b)
    for index, (x, z) in enumerate(((-12, 20), (12, 20), (-18, -18), (18, -18),
                                    (-6, 24), (17, 9), (-27, -8), (-20, 22))):
        cherry(b, x, z, 810 + index)
    for x, z in ((-4, 10), (4, 10), (-4, 20), (4, 20), (-13, 4), (13, 4),
                 (-6, -10), (6, -10)):
        lamp(b, t, x, UP, z, 3)
    # An arch over the way in.
    for x in (-3, 3):
        b.fill(x, UP, 23, x, UP + 5, 23, "stripped_dark_oak_log[axis=y]")
    for x in range(-4, 5):
        b.set(x, UP + 6, 23, "dark_oak_planks")
        if abs(x) < 3:
            b.set(x, UP + 7, 23, "red_wool" if x % 2 else "white_wool")
    b.set(0, UP + 5, 23, "glowstone")
    for (x, z), edge in island.columns.items():
        from .voxel import chance
        if edge < 0.85 and b.get(x, FLOOR, z) == "grass_block" and b.get(x, UP, z) == "air":
            roll = chance(820, x, 1, z)
            if roll < 0.1:
                flowers = ("grass", "grass", "grass", "dandelion", "poppy", "allium")
                b.set(x, UP, z, flowers[int(roll * 10 * len(flowers)) % len(flowers)])
    return b


# Name, title, builder and where the world's spawn is.
ALL = (
    ("lobby", "Rustbed Commons", lobby),
    ("amber_orchard", "Amber Orchard", amber_orchard),
    ("dune_ruins", "Dune Ruins", dune_ruins),
    ("frost_harbor", "Frost Harbor", frost_harbor),
    ("glowcap_hollow", "Glowcap Hollow", glowcap_hollow),
    ("sky_temple", "Sky Temple", sky_temple),
    ("neon_district", "Neon District", neon_district),
    ("cinder_crater", "Cinder Crater", cinder_crater),
    ("windmill_fields", "Windmill Fields", windmill_fields),
)
