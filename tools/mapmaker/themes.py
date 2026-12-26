"""The look of each map: its blocks, its trees and its middle."""

import math

from .parts import FLOOR, UP, Theme, lamp, path
from .voxel import Island, chance, noise


def disc(b, cx, y, cz, radius, block, inner=-1.0):
    """A filled circle, or a ring if `inner` is given."""
    reach = int(radius) + 1
    for x in range(-reach, reach + 1):
        for z in range(-reach, reach + 1):
            if inner < math.hypot(x, z) <= radius:
                b.set(cx + x, y, cz + z, block if isinstance(block, str)
                      else block[int(chance(9, cx + x, y, cz + z) * len(block))])


def blob(b, cx, cy, cz, rx, ry, blocks, seed, holes=0.1):
    """A lumpy ball, such as the crown of a tree."""
    for x in range(-rx - 1, rx + 2):
        for y in range(-ry - 1, ry + 2):
            for z in range(-rx - 1, rx + 2):
                far = math.sqrt((x / rx) ** 2 + (y / ry) ** 2 + (z / rx) ** 2)
                if far + 0.25 * noise(seed, x * 0.5 + y, z * 0.5) > 1:
                    continue
                if far > 0.7 and chance(seed, x, y, z) < holes:
                    continue
                pick = blocks[int(chance(seed + 1, x, y, z) * len(blocks))]
                b.put(cx + x, cy + y, cz + z, pick)


# --- Amber Orchard ---------------------------------------------------------

AUTUMN = ("orange_terracotta", "orange_wool", "red_terracotta",
          "yellow_terracotta", "orange_terracotta")


def maple(b, x, y, z, seed):
    for up in range(5):
        b.set(x, y + up, z, "dark_oak_log[axis=y]")
    colors = (AUTUMN, ("red_terracotta", "red_wool"),
              ("yellow_terracotta", "yellow_wool", "orange_wool"))[seed % 3]
    blob(b, x, y + 6, z, 3, 2, colors, seed)


def orchard_top(x, z, edge):
    spot = noise(21, x * 0.14, z * 0.14)
    if spot > 0.35:
        return "podzol"
    if spot < -0.45:
        return "coarse_dirt"
    return "grass_block"


ORCHARD = Theme(
    surface=orchard_top,
    under=((2.5, ("dirt",)), (3.5, ("dirt", "coarse_dirt")),
           (8, ("stone", "stone", "andesite")),
           (99, ("stone", "cobblestone", "andesite", "andesite"))),
    fringe="oak_fence", path=("gravel", "coarse_dirt", "oak_planks"),
    dais="spruce_planks", pillar="stripped_spruce_log[axis=y]",
    beam="spruce_log[axis=y]", slab="spruce_slab", stairs="spruce_stairs",
    post="spruce_fence", light="glowstone", wall="cobblestone_wall",
    wall_block="cobblestone", roof="dark_oak_planks", chimney="bricks",
    forge_floor="stone_bricks", tree=maple, base_depth=15,
    decor={"grass_block": ("grass", "grass", "fern", "red_tulip", "orange_tulip"),
           "podzol": ("brown_mushroom", "red_mushroom", "fern"),
           "coarse_dirt": ("dead_bush", "pumpkin")},
    platform=("spruce_planks", "oak_planks", "oak_planks", "spruce_planks"),
    platform_under="dark_oak_planks", rail="orange_stained_glass",
)


def orchard_middle(b, t):
    """A giant maple on a round island, ringed by a path and hay."""
    island = Island(b, 31, 0, 0, FLOOR, 22, 22, 17, t.surface, t.under,
                    wobble=0.1, fringe=t.fringe)
    disc(b, 0, FLOOR, 0, 15.5, ("gravel", "coarse_dirt"), 12.5)
    disc(b, 0, UP, 0, 6.5, ("podzol", "coarse_dirt", "dirt"))
    disc(b, 0, UP, 0, 7.5, "cobblestone_wall", 6.5)
    # Trunk, with roots.
    for y in range(UP + 1, UP + 15):
        wide = 2 if y < UP + 4 else 1
        for x in range(-wide, wide + 1):
            for z in range(-wide, wide + 1):
                if abs(x) + abs(z) <= wide + (1 if wide > 1 else 0):
                    b.set(x, y, z, "dark_oak_log[axis=y]")
    for dx, dz in ((1, 0), (0, 1), (-1, 0), (0, -1)):
        for step in range(3, 7):
            b.set(dx * step, UP + (1 if step < 5 else 0), dz * step,
                  "dark_oak_log[axis=%s]" % ("x" if dx else "z"))
        for step in range(1, 7):
            b.set(dx * step, UP + 8 + step // 2, dz * step,
                  "dark_oak_log[axis=%s]" % ("x" if dx else "z"))
        blob(b, dx * 8, UP + 13, dz * 8, 5, 3, AUTUMN, 40 + dx * 3 + dz)
        b.set(dx * 6, UP + 9, dz * 6, "spruce_fence")
        b.set(dx * 6, UP + 8, dz * 6, "glowstone")
    blob(b, 0, UP + 17, 0, 9, 5, AUTUMN, 51)
    for x, z in ((8, 8), (-8, 8), (8, -8), (-8, -8)):
        maple(b, x * 2 - x // 2, UP, z * 2 - z // 2, 3 + x + z)
        lamp(b, t, x + (2 if x < 0 else -2), UP, z + (2 if z < 0 else -2), 3)
    for x, z in ((17, 3), (-17, -3), (-3, 17), (3, -17)):
        b.set(x, UP, z, "hay_block[axis=y]")
        b.set(x, UP + 1, z, "hay_block[axis=x]")
        b.set(x + (1 if z else 0), UP, z + (1 if x else 0), "pumpkin")
    return island


# --- Dune Ruins ------------------------------------------------------------

def palm(b, x, y, z, seed):
    lean = 1 if x >= 0 else -1
    for up in range(7):
        b.set(x + (lean if up > 3 else 0), y + up, z, "jungle_log[axis=y]")
    top = (x + lean, y + 7, z)
    b.set(*top, "jungle_leaves[persistent=true]")
    for dx, dz in ((1, 0), (0, 1), (-1, 0), (0, -1)):
        for step in range(1, 4):
            b.set(top[0] + dx * step, top[1] - (1 if step == 3 else 0),
                  top[2] + dz * step, "jungle_leaves[persistent=true]")
    b.set(top[0], top[1] + 1, top[2], "jungle_leaves[persistent=true]")


def dune_top(x, z, edge):
    wave = math.sin(x * 0.42 + noise(61, x * 0.1, z * 0.1) * 3 + z * 0.11)
    if wave > 0.55:
        return "smooth_sandstone"
    if noise(62, x * 0.16, z * 0.16) > 0.45:
        return "red_sand"
    return "sand"


DUNES = Theme(
    surface=dune_top,
    under=((2.5, ("sandstone",)), (4, ("smooth_sandstone", "sandstone")),
           (6, ("orange_terracotta",)), (8, ("red_sandstone",)),
           (10, ("white_terracotta", "yellow_terracotta")),
           (99, ("brown_terracotta", "terracotta", "red_sandstone"))),
    fringe=None, path=("cut_sandstone", "smooth_sandstone", "sandstone"),
    dais="cut_sandstone", pillar="quartz_pillar[axis=y]",
    beam="chiseled_sandstone", slab="sandstone_slab", stairs="sandstone_stairs",
    post="birch_fence", light="glowstone", wall="sandstone_wall",
    wall_block="cut_sandstone", roof="red_sandstone",
    chimney="chiseled_red_sandstone", forge_floor="smooth_stone",
    tree=palm, base_depth=15,
    decor={"sand": ("dead_bush",), "red_sand": ("dead_bush",)},
    platform=("cut_sandstone", "smooth_sandstone", "cut_red_sandstone"),
    platform_under="sandstone", rail="yellow_stained_glass",
)


def column(b, x, z, height, broken):
    b.fill(x - 1, UP, z - 1, x + 1, UP, z + 1, "smooth_sandstone")
    b.fill(x, UP + 1, z, x, UP + height, z, "quartz_pillar[axis=y]")
    if not broken:
        b.fill(x - 1, UP + height + 1, z - 1, x + 1, UP + height + 1, z + 1,
               "sandstone_slab[type=bottom]")
        b.set(x, UP + height + 1, z, "chiseled_sandstone")


def dunes_middle(b, t):
    """A stepped pyramid with an open shrine, among fallen columns."""
    island = Island(b, 71, 0, 0, FLOOR, 23, 23, 18, t.surface, t.under,
                    wobble=0.12)
    for level, half in enumerate((7, 6, 5, 4)):
        y = UP + level * 2
        for x in range(-half, half + 1):
            for z in range(-half, half + 1):
                rim = max(abs(x), abs(z)) == half
                b.set(x, y, z, "cut_sandstone" if rim else "sandstone")
                b.set(x, y + 1, z, "smooth_sandstone" if rim else "sandstone")
        for a in (-1, 0, 1):
            b.set(a, y + 1, half, "chiseled_sandstone" if a == 0 else "orange_terracotta")
            b.set(a, y + 1, -half, "chiseled_sandstone" if a == 0 else "orange_terracotta")
            b.set(half, y + 1, a, "chiseled_sandstone" if a == 0 else "blue_terracotta")
            b.set(-half, y + 1, a, "chiseled_sandstone" if a == 0 else "blue_terracotta")
    top = UP + 8
    for x in (-3, 3):
        for z in (-3, 3):
            b.fill(x, top, z, x, top + 4, z, "quartz_pillar[axis=y]")
    for x in range(-3, 4):
        for z in range(-3, 4):
            if max(abs(x), abs(z)) == 3:
                b.set(x, top + 5, z, "chiseled_sandstone")
            elif max(abs(x), abs(z)) == 2:
                b.set(x, top + 6, z, "red_sandstone")
            elif max(abs(x), abs(z)) == 1:
                b.set(x, top + 7, z, "cut_red_sandstone")
    b.set(0, top + 8, 0, "gold_block")
    b.set(0, top + 9, 0, "gold_block")
    b.set(0, top + 10, 0, "glowstone")
    b.set(0, top, 0, "chiseled_red_sandstone")
    b.set(0, top + 1, 0, "glowstone")
    for index, (x, z) in enumerate(((13, 13), (-13, 13), (-13, -13), (13, -13))):
        column(b, x, z, 9, False)
        column(b, x + (-4 if x > 0 else 4), z + (2 if z > 0 else -2), 3 + index % 2, True)
        b.set(x - (2 if x > 0 else -2), UP, z, "glowstone")
    for x, z, axis in ((17, 4, "z"), (-17, -4, "z"), (-4, 17, "x"), (4, -17, "x")):
        for step in range(5):
            b.set(x + (step if axis == "x" else 0) - (2 if axis == "x" else 0), UP,
                  z + (step if axis == "z" else 0) - (2 if axis == "z" else 0),
                  f"quartz_pillar[axis={axis}]")
    for index, (x, z) in enumerate(((17, 12), (-17, -12), (-12, 17), (12, -17))):
        b.set(x, FLOOR, z, "grass_block")
        palm(b, x, UP, z, index)
    for x, z in ((6, 19), (-19, 6), (-6, -19), (19, -6)):
        b.set(x, UP, z, "sandstone_wall")
        b.set(x + 1, UP, z + 1, "sandstone_slab[type=bottom]")
    return island


# --- Frost Harbor ----------------------------------------------------------

def pine(b, x, y, z, seed):
    height = 8 + seed % 2
    for up in range(height):
        b.set(x, y + up, z, "spruce_log[axis=y]")
    for level, radius in enumerate((3.0, 2.0, 2.6, 1.6, 1.6, 0.9)):
        height_at = y + 3 + level
        for dx in range(-3, 4):
            for dz in range(-3, 4):
                if 0 < math.hypot(dx, dz) <= radius:
                    b.put(x + dx, height_at, z + dz, "spruce_leaves[persistent=true]")
    b.set(x, y + height, z, "spruce_leaves[persistent=true]")
    b.set(x, y + height + 1, z, "snow[layers=1]")


def frost_top(x, z, edge):
    spot = noise(81, x * 0.13, z * 0.13)
    if edge > 0.82 or spot < -0.5:
        return "packed_ice"
    return "snow_block"


FROST = Theme(
    surface=frost_top,
    under=((1.5, ("snow_block", "packed_ice")), (4, ("packed_ice",)),
           (6, ("blue_ice", "packed_ice")), (9, ("stone", "andesite")),
           (99, ("stone", "cobblestone", "andesite"))),
    fringe="packed_ice", path=("spruce_planks", "spruce_planks", "gravel"),
    dais="dark_oak_planks", pillar="stripped_dark_oak_log[axis=y]",
    beam="dark_oak_log[axis=y]", slab="dark_oak_slab", stairs="dark_oak_stairs",
    post="dark_oak_fence", light="sea_lantern", wall="stone_brick_wall",
    wall_block="stone_bricks", roof="spruce_planks", chimney="bricks",
    forge_floor="smooth_stone", tree=pine, base_depth=15,
    decor={"snow_block": ("snow[layers=1]", "snow[layers=1]", "snow[layers=2]",
                          "dead_bush")},
    platform=("dark_oak_planks", "spruce_planks", "spruce_planks"),
    platform_under="spruce_planks", rail="light_blue_stained_glass",
)


def frost_middle(b, t):
    """A lighthouse on a rock, with four jetties and wrecks in the ice."""
    island = Island(b, 91, 0, 0, FLOOR, 21, 21, 18, t.surface, t.under,
                    wobble=0.2, fringe=t.fringe)
    disc(b, 0, FLOOR, 0, 12, ("stone_bricks", "cobblestone", "stone_bricks"))
    disc(b, 0, UP, 0, 6, "stone_bricks")
    for y in range(UP + 1, UP + 19):
        radius = 4.4 - (y - UP) * 0.09
        band = "red_terracotta" if (y - UP - 1) // 4 % 2 else "white_terracotta"
        disc(b, 0, y, 0, radius, band, radius - 1.3)
    for y in range(UP + 3, UP + 17, 5):
        for x, z in ((0, 3), (0, -3), (3, 0), (-3, 0)):
            if b.get(x, y, z) != "air":
                b.set(x, y, z, "glowstone")
    disc(b, 0, UP + 19, 0, 4.6, "dark_oak_planks")
    disc(b, 0, UP + 20, 0, 4.6, "dark_oak_fence", 3.6)
    for y in (UP + 20, UP + 21, UP + 22):
        disc(b, 0, y, 0, 2.6, "light_blue_stained_glass", 1.5)
        b.set(0, y, 0, "sea_lantern")
    for step, radius in enumerate((3.4, 2.4, 1.4)):
        disc(b, 0, UP + 23 + step, 0, radius, "red_terracotta")
    b.set(0, UP + 26, 0, "iron_bars")
    for turns, (dx, dz) in enumerate(((1, 0), (0, 1), (-1, 0), (0, -1))):
        side = (-dz, dx)
        for step in range(12, 27):
            for across in (-1, 0, 1):
                b.set(dx * step + side[0] * across, FLOOR, dz * step + side[1] * across,
                      "spruce_planks")
        for step in (17, 22, 26):
            for across in (-2, 2):
                x, z = dx * step + side[0] * across, dz * step + side[1] * across
                b.fill(x, FLOOR - 4, z, x, FLOOR, z, "spruce_log[axis=y]")
                b.set(x, UP, z, "spruce_fence")
                if step == 26:
                    b.set(x, UP + 1, z, "glowstone")
        x, z = (dx + side[0]) * 11, (dz + side[1]) * 11
        pine(b, x, UP, z, turns)
        # A broken mast.
        x, z = dx * 9 + side[0] * -8, dz * 9 + side[1] * -8
        b.fill(x, UP, z, x, UP + 6, z, "dark_oak_log[axis=y]")
        for a in (-2, -1, 1, 2):
            b.set(x + side[0] * a, UP + 5, z + side[1] * a, "dark_oak_fence")
            b.set(x + side[0] * a, UP + 4, z + side[1] * a, "white_wool")
    return island


# --- Glowcap Hollow --------------------------------------------------------

def mushroom(b, x, y, z, seed, height=None, radius=3):
    red = seed % 2 == 0
    height = height or 6 + seed % 3
    for up in range(height):
        b.set(x, y + up, z, "mushroom_stem")
    cap = "red_mushroom_block" if red else "brown_mushroom_block"
    top = y + height
    if red:
        disc(b, x, top - 1, z, radius + 0.3, cap, radius - 1.2)
        disc(b, x, top, z, radius - 0.4, cap)
        disc(b, x, top + 1, z, radius - 1.8, cap)
    else:
        disc(b, x, top, z, radius + 0.5, cap)
        disc(b, x, top + 1, z, radius - 1.0, cap)
    b.set(x + radius - 1, top - (2 if red else 1), z, "glowstone")
    b.set(x - radius + 1, top - (2 if red else 1), z, "glowstone")


def glow_top(x, z, edge):
    spot = noise(101, x * 0.15, z * 0.15)
    if spot > 0.4:
        return "podzol"
    if spot < -0.5:
        return "coarse_dirt"
    return "mycelium"


GLOW = Theme(
    surface=glow_top,
    under=((2.5, ("dirt",)), (4, ("soul_soil", "soul_sand")),
           (8, ("stone", "cobblestone", "mossy_cobblestone")),
           (99, ("stone", "andesite", "cobblestone"))),
    fringe="mushroom_stem", path=("gravel", "cobblestone", "mossy_cobblestone"),
    dais="purpur_block", pillar="purpur_pillar[axis=y]",
    beam="purpur_pillar[axis=y]", slab="purpur_slab", stairs="purpur_stairs",
    post="nether_brick_fence", light="glowstone",
    wall="mossy_cobblestone_wall", wall_block="mossy_stone_bricks",
    roof="nether_bricks", chimney="nether_bricks", forge_floor="stone_bricks",
    tree=mushroom, base_depth=16,
    decor={"mycelium": ("red_mushroom", "brown_mushroom"),
           "podzol": ("brown_mushroom", "fern"),
           "coarse_dirt": ("dead_bush",)},
    platform=("purpur_block", "purple_terracotta", "magenta_terracotta"),
    platform_under="purpur_block", rail="magenta_stained_glass",
)


def glow_middle(b, t):
    """One colossal mushroom, lit from below, among smaller ones."""
    island = Island(b, 111, 0, 0, FLOOR, 22, 22, 19, t.surface, t.under,
                    wobble=0.2, fringe=t.fringe)
    disc(b, 0, FLOOR, 0, 12, ("mossy_cobblestone", "cobblestone", "gravel"), 7)
    for y in range(UP, UP + 17):
        radius = 2.8 if y < UP + 3 else 1.6 if y > UP + 6 else 2.2
        disc(b, 0, y, 0, radius, "mushroom_stem")
    for up, radius, inner in ((15, 13.2, 10.6), (16, 12.4, 9.6), (17, 11, -1),
                              (18, 9, -1), (19, 6, -1), (20, 3, -1)):
        disc(b, 0, UP + up, 0, radius, "red_mushroom_block", inner)
    for index in range(28):
        angle = index * 2.399
        reach = 3 + (index % 7) * 1.2
        x, z = int(round(math.cos(angle) * reach)), int(round(math.sin(angle) * reach))
        for y in range(UP + 21, UP + 14, -1):
            if b.get(x, y, z) != "air":
                b.set(x, y, z, "mushroom_stem")
                break
    disc(b, 0, UP + 16, 0, 7, "glowstone", 6)
    for x, z in ((12, 0), (-12, 0), (0, 12), (0, -12)):
        b.set(x, UP + 13, z, "nether_brick_fence")
        b.set(x, UP + 12, z, "glowstone")
    for index, (x, z) in enumerate(((14, 14), (-14, 14), (-14, -14), (14, -14))):
        mushroom(b, x, UP, z, index, 7 + index % 2 * 2, 4)
        mushroom(b, x + (-5 if x > 0 else 5), UP, z + (3 if z > 0 else -3), index + 1, 3, 2)
        b.set(x, FLOOR, z + (-4 if z > 0 else 4), "glowstone")
    return island


# --- Sky Temple ------------------------------------------------------------

def cypress(b, x, y, z, seed):
    b.fill(x, y, z, x, y + 2, z, "birch_log[axis=y]")
    for up, radius in enumerate((1.5, 1.5, 1.5, 1.0, 1.0, 0.0, 0.0)):
        disc(b, x, y + 2 + up, z, radius + 0.01, "birch_leaves[persistent=true]")


def temple_top(x, z, edge):
    if edge > 0.8:
        return "smooth_quartz"
    spot = noise(121, x * 0.13, z * 0.13)
    return "grass_block" if spot > -0.1 else "moss_block"


TEMPLE = Theme(
    surface=temple_top,
    under=((1.5, ("quartz_block",)), (3, ("diorite", "polished_diorite")),
           (7, ("diorite", "stone")), (10, ("andesite", "stone")),
           (99, ("stone", "andesite"))),
    fringe="diorite_wall", path=("smooth_quartz", "polished_diorite"),
    dais="quartz_block", pillar="quartz_pillar[axis=y]",
    beam="chiseled_quartz_block", slab="quartz_slab", stairs="quartz_stairs",
    post="birch_fence", light="sea_lantern", wall="diorite_wall",
    wall_block="quartz_bricks", roof="prismarine_bricks",
    chimney="chiseled_quartz_block", forge_floor="polished_diorite",
    tree=cypress, base_depth=16,
    decor={"grass_block": ("grass", "dandelion", "azure_bluet", "oxeye_daisy"),
           "moss_block": ("grass", "fern")},
    platform=("quartz_block", "prismarine_bricks", "quartz_block"),
    platform_under="quartz_block", rail="white_stained_glass",
)


def cloud(b, cx, y, cz, seed):
    for x in range(-7, 8):
        for z in range(-5, 6):
            far = math.hypot(x / 7, z / 5) + 0.3 * noise(seed, x * 0.4, z * 0.4)
            if far < 0.9:
                b.put(cx + x, y, cz + z, "white_wool")
            if far < 0.5:
                b.put(cx + x, y + 1, cz + z, "white_wool")


def temple_middle(b, t):
    """A domed temple open to all sides, with gold at its top."""
    island = Island(b, 131, 0, 0, FLOOR, 20, 24, 18, t.surface, t.under,
                    fringe=t.fringe)
    disc(b, 0, FLOOR, 0, 13, "quartz_bricks")
    disc(b, 0, FLOOR, 0, 11, "polished_diorite", 9)
    disc(b, 0, FLOOR, 0, 5, "prismarine_bricks", 3)
    disc(b, 0, UP, 0, 8.6, "quartz_slab[type=bottom]", 7.6)
    for index in range(8):
        angle = index * math.pi / 4 + math.pi / 8
        x, z = int(round(math.cos(angle) * 9)), int(round(math.sin(angle) * 9))
        b.fill(x, UP, z, x, UP + 8, z, "quartz_pillar[axis=y]")
        b.set(x, UP, z, "chiseled_quartz_block")
        b.set(x, UP + 8, z, "chiseled_quartz_block")
    disc(b, 0, UP + 9, 0, 10.4, "quartz_block", 7.6)
    disc(b, 0, UP + 10, 0, 10.4, "quartz_slab[type=bottom]", 9.4)
    for step, (radius, inner) in enumerate(((9.4, 7.4), (8.4, 6.4), (7.4, 4.8),
                                            (5.8, 2.8), (3.8, -1))):
        disc(b, 0, UP + 10 + step, 0, radius,
             "prismarine_bricks" if step % 2 else "dark_prismarine", inner)
    b.fill(0, UP + 15, 0, 0, UP + 16, 0, "gold_block")
    b.set(0, UP + 17, 0, "sea_lantern")
    b.set(0, UP + 8, 0, "sea_lantern")
    b.fill(0, UP + 9, 0, 0, UP + 13, 0, "iron_bars")
    b.fill(-1, UP, -1, 1, UP, 1, "gold_block")
    b.set(0, UP + 1, 0, "sea_lantern")
    for x in (-15, 15):
        for z in (-12, 12):
            cypress(b, x, UP, z, 0)
            lamp(b, t, x, UP, z // 2, 2)
    for index, (x, z) in enumerate(((-34, -30), (33, 28), (36, -36), (-30, 36))):
        cloud(b, x, 54 + index % 3, z, 140 + index)
    return island


# --- Neon District ---------------------------------------------------------

def antenna(b, x, y, z, seed):
    color = "cyan" if seed % 2 else "magenta"
    b.fill(x, y, z, x, y + 1, z, "polished_blackstone")
    b.fill(x, y + 2, z, x, y + 6, z, "iron_bars")
    for up in (3, 6):
        for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            b.set(x + dx, y + up, z + dz, f"{color}_stained_glass")
    b.set(x, y + 7, z, "sea_lantern")


def neon_top(x, z, edge):
    if edge > 0.84:
        return "cyan_concrete" if (x + z) % 7 else "sea_lantern"
    if x % 6 == 0 or z % 6 == 0:
        return "black_concrete"
    return "gray_concrete"


NEON = Theme(
    surface=neon_top,
    under=((1.5, ("black_concrete",)), (4, ("gray_concrete", "coal_block")),
           (5, ("cyan_concrete",)), (9, ("black_concrete", "coal_block")),
           (10, ("magenta_concrete",)), (99, ("black_concrete", "obsidian"))),
    fringe="iron_bars", path=("light_gray_concrete",),
    dais="black_concrete", pillar="purpur_pillar[axis=y]",
    beam="sea_lantern", slab="stone_brick_slab", stairs="stone_brick_stairs",
    post="nether_brick_fence", light="sea_lantern",
    wall="blackstone_wall", wall_block="polished_blackstone_bricks",
    roof="black_concrete", chimney="magenta_concrete",
    forge_floor="smooth_stone", tree=antenna, base_depth=14,
    decor={},
    platform=("black_concrete", "cyan_concrete", "black_concrete",
              "magenta_concrete"),
    platform_under="gray_concrete", rail="cyan_stained_glass",
)


def tower(b, x, z, half, height, color):
    """A thin glass tower with lit floors."""
    for y in range(UP, UP + height):
        for dx in range(-half, half + 1):
            for dz in range(-half, half + 1):
                if max(abs(dx), abs(dz)) != half:
                    continue
                corner = abs(dx) == half and abs(dz) == half
                if corner:
                    block = "black_concrete"
                elif (y - UP) % 4 == 3:
                    block = f"{color}_concrete"
                else:
                    block = f"{color}_stained_glass"
                b.set(x + dx, y, z + dz, block)
    for dx in range(-half, half + 1):
        for dz in range(-half, half + 1):
            b.set(x + dx, UP + height, z + dz, "black_concrete")
    b.set(x, UP + height + 1, z, "sea_lantern")
    b.set(x, UP + 1, z, "sea_lantern")


def neon_middle(b, t):
    """A spire with rings of light, between four towers."""
    island = Island(b, 151, 0, 0, FLOOR, 19, 25, 16, t.surface, t.under,
                    wobble=0.08, fringe=t.fringe)
    disc(b, 0, FLOOR, 0, 11, "black_concrete")
    disc(b, 0, FLOOR, 0, 9, "sea_lantern", 8)
    disc(b, 0, FLOOR, 0, 4, "magenta_concrete", 3)
    b.fill(-1, UP, -1, 1, UP + 2, 1, "polished_blackstone_bricks")
    b.fill(0, UP + 3, 0, 0, UP + 22, 0, "quartz_pillar[axis=y]")
    for x, z in ((2, 0), (-2, 0), (0, 2), (0, -2)):
        b.fill(x, UP, z, x, UP + 6, z, "purple_stained_glass")
        b.set(x, UP + 7, z, "sea_lantern")
    for up, radius, color in ((9, 7, "cyan"), (14, 5.5, "magenta"), (19, 4, "cyan")):
        disc(b, 0, UP + up, 0, radius, f"{color}_stained_glass", radius - 1.2)
        for step in range(1, int(radius) - 1):
            for x, z in ((step, 0), (-step, 0), (0, step), (0, -step)):
                b.set(x, UP + up, z, "iron_bars")
    b.set(0, UP + 23, 0, "sea_lantern")
    b.fill(0, UP + 24, 0, 0, UP + 26, 0, "iron_bars")
    for x, z, color in ((13, 13, "cyan"), (-13, -13, "cyan"),
                        (-13, 13, "magenta"), (13, -13, "magenta")):
        tower(b, x, z, 2, 15 if color == "cyan" else 11, color)
    path(b, t, -1, -24, 1, -12)
    path(b, t, -1, 12, 1, 24)
    return island


# --- Cinder Crater ---------------------------------------------------------

def charred(b, x, y, z, seed):
    """A burnt tree whose last branches still glow."""
    b.fill(x, y, z, x, y + 4 + seed % 2, z, "coal_block")
    for index, (dx, dz) in enumerate(((1, 0), (0, 1), (-1, 0), (0, -1))):
        if (seed + index) % 4 == 3:
            continue
        up = 2 + (seed + index) % 3
        for step in (1, 2):
            b.set(x + dx * step, y + up + step - 1, z + dz * step, "nether_brick_fence")
        b.set(x + dx, y + up - 1, z + dz, "nether_brick_fence")
        b.set(x + dx * 2, y + up + 2, z + dz * 2,
              "orange_wool" if index % 2 else "red_wool")
    b.set(x, y + 5 + seed % 2, z, "nether_brick_fence")


def cinder_top(x, z, edge):
    crack = abs(noise(161, x * 0.13, z * 0.13))
    if crack < 0.045 and edge < 0.9:
        return "magma_block"
    if noise(162, x * 0.2, z * 0.2) > 0.3:
        return "gravel"
    if crack < 0.14:
        return "coal_block"
    return "gray_terracotta"


CINDER = Theme(
    surface=cinder_top,
    under=((2.5, ("black_terracotta", "gray_terracotta")), (5, ("blackstone", "coal_block")),
           (6, ("orange_terracotta", "magma_block")), (10, ("blackstone",)),
           (99, ("blackstone", "obsidian", "coal_block"))),
    fringe="nether_brick_fence", path=("red_nether_bricks", "nether_bricks", "nether_bricks"),
    dais="nether_bricks", pillar="red_nether_bricks", beam="chiseled_red_sandstone",
    slab="red_sandstone_slab", stairs="red_sandstone_stairs",
    post="nether_brick_fence", light="glowstone", wall="red_nether_brick_wall",
    wall_block="nether_bricks", roof="red_nether_bricks", chimney="obsidian",
    forge_floor="smooth_red_sandstone", tree=charred, base_depth=17,
    decor={"gray_terracotta": ("dead_bush", "dead_bush", "nether_brick_fence"),
           "gravel": ("dead_bush",)},
    platform=("nether_bricks", "red_nether_bricks", "smooth_red_sandstone"),
    platform_under="blackstone", rail="red_stained_glass",
)


def cinder_middle(b, t):
    """A volcano that players cross through: two gates lead to a bridge over the
    glowing crater, around a needle of obsidian."""
    island = Island(b, 171, 0, 0, FLOOR, 25, 27, 20, t.surface, t.under,
                    wobble=0.12, fringe=t.fringe)
    for x in range(-19, 20):
        for z in range(-19, 20):
            far = math.hypot(x, z) + 1.1 * noise(172, x * 0.25, z * 0.25)
            if far >= 18 or b.get(x, FLOOR, z) == "air":
                continue
            if far < 8:
                # The molten floor: hard enough to walk on.
                glow = noise(173, x * 0.35, z * 0.35)
                b.set(x, UP, z, "glowstone" if glow > 0.45 else
                      "magma_block" if glow > -0.35 else "orange_terracotta")
                continue
            # Up steeply from the outside, and down in steps on the inside.
            tall = min((18 - far) * 1.15, (far - 7) * 2.6, 9)
            for up in range(max(1, round(tall))):
                streak = noise(174, math.atan2(z, x) * 7, 0) > 0.55 and far > 10
                b.set(x, UP + up, z, "magma_block" if streak and up >= tall - 1.6 else
                      t.pick(("blackstone", "blackstone", "coal_block", "gray_terracotta"),
                             x + up * 31, z, 175))
    # The way through, from one side to the other.
    for z in range(-26, 27):
        for x in range(-3, 4):
            if b.get(x, FLOOR, z) == "air":
                continue
            wall = abs(x) == 3 and 9 <= abs(z) <= 15
            if wall:
                b.fill(x, UP, z, x, UP + 4, z, "nether_bricks")
            elif abs(x) < 3 and abs(z) > 6:
                b.fill(x, UP, z, x, UP + 12, z, "air")
                b.set(x, FLOOR, z, t.pick(t.path, x, z, 3))
    for z in (-15, -12, -9, 9, 12, 15):
        for x in range(-3, 4):
            b.set(x, UP + 5, z, "red_nether_bricks" if abs(x) == 3 else
                  "red_sandstone_slab[type=top]")
        b.set(0, UP + 5, z, "glowstone")
    # The needle, and a ring to walk on around it.
    disc(b, 0, UP, 0, 4.4, "nether_bricks")
    disc(b, 0, UP + 1, 0, 1.5, "obsidian")
    b.fill(0, UP + 2, 0, 0, UP + 15, 0, "obsidian")
    for dx, dz in ((1, 0), (0, 1), (-1, 0), (0, -1)):
        b.fill(dx, UP + 2, dz, dx, UP + (9 if dx else 6), dz, "obsidian")
        b.set(dx, UP + (10 if dx else 7), dz, "magma_block")
    b.set(0, UP + 16, 0, "glowstone")
    for x, z in ((20, 9), (-20, -9), (19, -12), (-19, 12)):
        charred(b, x, UP, z, abs(x) + z)
    for x, z in ((6, 21), (-6, 21), (6, -21), (-6, -21)):
        lamp(b, t, x, UP, z, 3)
    return island


# --- Windmill Fields -------------------------------------------------------

def willow(b, x, y, z, seed):
    b.fill(x, y, z, x, y + 3, z, "birch_log[axis=y]")
    blob(b, x, y + 5, z, 3, 2, ("oak_leaves[persistent=true]",
                                "birch_leaves[persistent=true]"), seed, 0.05)
    for index, (dx, dz) in enumerate(((3, 0), (0, 3), (-3, 0), (0, -3))):
        b.fill(x + dx, y + 2 + (seed + index) % 2, z + dz, x + dx, y + 4, z + dz,
               "oak_leaves[persistent=true]")


def field_top(x, z, edge):
    if edge > 0.88 and chance(181, x, 3, z) < 0.5:
        return "coarse_dirt"
    return "grass_block"


FIELDS = Theme(
    surface=field_top,
    under=((2.5, ("dirt",)), (4, ("dirt", "coarse_dirt", "clay")),
           (6, ("clay", "light_gray_terracotta")),
           (99, ("stone", "cobblestone", "andesite", "stone"))),
    fringe="oak_fence", path=("bricks", "bricks", "granite"),
    dais="birch_planks", pillar="stripped_birch_log[axis=y]", beam="bricks",
    slab="brick_slab", stairs="brick_stairs", post="birch_fence", light="sea_lantern",
    wall="brick_wall", wall_block="bricks", roof="spruce_planks", chimney="bricks",
    forge_floor="polished_andesite", tree=willow, base_depth=13,
    decor={"grass_block": ("red_tulip", "orange_tulip", "white_tulip", "pink_tulip",
                           "grass", "grass")},
    platform=("birch_planks", "bricks", "birch_planks", "white_concrete"),
    platform_under="spruce_planks", rail="pink_stained_glass",
)


def windmill(b, x, z, side):
    """A round white mill with a thatched cap. The sails look along `side`, 1 for
    south and -1 for north, and the door is below them."""
    for up in range(14):
        radius = 4.3 - up * 0.13
        block = "bricks" if up < 3 else "white_terracotta" if up == 8 else "white_concrete"
        disc(b, x, UP + up, z, radius, block, radius - 1.3)
        disc(b, x, UP + up, z, radius - 1.3, "air")
    disc(b, x, FLOOR, z, 4.3, "spruce_planks")
    disc(b, x, UP + 6, z, 2.4, "spruce_planks")
    b.set(x, UP + 5, z, "sea_lantern")
    for up, radius in enumerate((3.6, 3.1, 2.4, 1.3)):
        disc(b, x, UP + 14 + up, z, radius, "hay_block[axis=y]")
    for dx in (-1, 0, 1):
        for reach in (3, 4, 5):
            b.fill(x + dx, UP, z + side * reach, x + dx, UP + 2, z + side * reach, "air")
    for turned in ((-4, 0), (4, 0), (0, -4 * side)):
        for deep in (0, 1):
            dx = turned[0] - (deep if turned[0] > 0 else -deep if turned[0] else 0)
            dz = turned[1] - (deep if turned[1] > 0 else -deep if turned[1] else 0)
            if b.get(x + dx, UP + 4, z + dz) != "air":
                b.set(x + dx, UP + 4, z + dz, "light_blue_stained_glass")
    # The axle and four sails.
    hub, front = UP + 11, z + side * 5
    for dz in (3, 4, 5):
        b.set(x, hub, z + side * dz, "spruce_log[axis=z]")
    for dx, dy in ((1, 1), (-1, 1), (-1, -1), (1, -1)):
        for step in range(1, 8):
            b.set(x + dx * step, hub + dy * step, front, "spruce_planks")
            b.set(x + dx * step, hub + dy * (step - 1), front, "spruce_planks")
            if step > 2:
                # Cloth on the side that turns away.
                for wide in (1, 2):
                    if dx == dy:
                        place = x + dx * (step + wide - 1), hub + dy * (step - wide - 1)
                    else:
                        place = x + dx * (step - wide), hub + dy * (step + wide)
                    b.put(place[0], place[1], front, "white_wool")


def fields_middle(b, t):
    """Tulip fields on both banks of a canal, with a mill on each."""
    island = Island(b, 191, 0, 0, FLOOR, 29, 24, 17, t.surface, t.under,
                    wobble=0.08, fringe=t.fringe)
    tulips = ("red_tulip", "orange_tulip", "white_tulip", "pink_tulip", "dandelion")
    for (x, z), edge in island.columns.items():
        if edge > 0.85 or abs(z) < 6 or abs(x) < 3:
            continue
        # Rows of one color, with a furrow between them.
        row = abs(z) - 6
        if row % 2 == 0 and b.get(x, FLOOR, z) == "grass_block":
            b.set(x, UP, z, tulips[(row // 2 + (x > 0) * 2) % len(tulips)])
        elif row % 2:
            b.set(x, FLOOR, z, "coarse_dirt")
    # The canal, whose ends are locks of brick.
    for x in range(-22, 23):
        for z in range(-4, 5):
            bank = abs(z) == 4 or abs(x) == 22
            b.set(x, FLOOR, z, "bricks" if bank else "water[level=0]")
            b.set(x, FLOOR - 1, z, "bricks" if bank else "clay")
            b.put(x, FLOOR - 2, z, "stone")
    for x in range(-22, 23):
        for z in (-5, 5):
            b.set(x, FLOOR, z, t.pick(t.path, x, z, 3))
            b.set(x, UP, z, "air")
    path(b, t, -2, -23, 2, -5)
    path(b, t, -2, 5, 2, 23)
    # A humpbacked bridge.
    for z in range(-6, 7):
        up = UP + (1 if abs(z) < 4 else 0)
        for x in range(-2, 3):
            if abs(z) in (4, 6):
                step = f"brick_stairs[facing={'north' if z > 0 else 'south'},half=bottom]"
                b.set(x, up, z, step if abs(z) == 6 else "bricks")
                if abs(z) == 4:
                    b.set(x, up + 1, z, step)
            else:
                b.set(x, up, z, "bricks" if abs(x) == 2 else "birch_planks")
        if abs(z) < 4:
            for x in (-2, 2):
                b.set(x, up + 1, z, "brick_wall")
    for x in (-2, 2):
        b.set(x, UP + 3, 0, "sea_lantern")
    windmill(b, 14, -13, 1)
    windmill(b, -14, 13, -1)
    for x, z in ((-16, -14), (16, 14), (-8, -17), (8, 17)):
        willow(b, x, UP, z, 7 + x + z)
    for x, z in ((20, -7), (-20, 7), (-20, -7), (20, 7)):
        lamp(b, t, x, UP, z, 2)
        b.set(x, FLOOR, z, "bricks")
    # A boat of flowers on either side of the bridge.
    for x in (-17, 17):
        b.fill(x - 2, UP, -1, x + 2, UP, 1, "spruce_slab[type=bottom]")
        b.fill(x - 1, UP, 0, x + 1, UP, 0, "grass_block")
        for dx in (-1, 0, 1):
            b.set(x + dx, UP + 1, 0, tulips[dx + 1])
    return island
