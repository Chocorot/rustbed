"""What every arena has: base islands, diamond islands and waiting platforms.

A base is built facing south (towards the middle for the north side) around a
spawn at x 0, z -4, and then turned into place, so every team's is the same.
"""

from .voxel import Blocks, Island, chance

FLOOR = 64
UP = FLOOR + 1
SOUTH, WEST, NORTH, EAST = 0, 4, 8, 12


class Theme:
    """The blocks that a map is made of."""

    def __init__(self, **blocks):
        self.__dict__.update(blocks)

    def pick(self, choices, x, z, salt=0):
        return choices[int(chance(salt, x, 7, z) * len(choices))]


def lamp(b, t, x, y, z, tall=3):
    for up in range(tall):
        b.set(x, y + up, z, t.post)
    b.set(x, y + tall, z, t.light)
    b.set(x, y + tall + 1, z, f"{t.slab}[type=bottom]")


def path(b, t, x1, z1, x2, z2, y=FLOOR):
    for x in range(x1, x2 + 1):
        for z in range(z1, z2 + 1):
            if b.get(x, y, z) != "air":
                b.set(x, y, z, t.pick(t.path, x, z, 3))


def scatter(b, t, columns, seed, amount=0.07):
    """Small things on the ground, where nothing else was put."""
    for (x, z), edge in columns.items():
        if chance(seed, x, 1, z) < amount and edge < 0.92:
            y = b.top(x, z, FLOOR + 1)
            if y != FLOOR:
                continue
            ground = b.get(x, y, z)
            things = t.decor.get(ground)
            if things:
                b.set(x, UP, z, t.pick(things, x, z, seed))


def bed(b, t, x, z):
    """The team's bed on a dais, under an open canopy of four posts."""
    b.fill(x - 3, FLOOR, z - 2, x + 3, FLOOR, z + 3, t.dais)
    b.fill(x - 1, FLOOR, z - 1, x + 1, FLOOR, z + 2, "team_terracotta")
    b.set(x, UP, z, "team_bed[facing=south,part=foot]")
    b.set(x, UP, z + 1, "team_bed[facing=south,part=head]")
    for px in (x - 3, x + 3):
        for pz in (z - 2, z + 3):
            b.fill(px, UP, pz, px, UP + 2, pz, t.pillar)
    for pz in (z - 2, z + 3):
        for px in range(x - 3, x + 4):
            b.set(px, UP + 3, pz, t.beam if abs(px - x) == 3 else f"{t.slab}[type=top]")
        for px in range(x - 1, x + 2):
            b.set(px, UP + 4, pz, "team_wool")
        b.set(x - 2, UP + 4, pz, f"{t.stairs}[facing=east,half=bottom]")
        b.set(x + 2, UP + 4, pz, f"{t.stairs}[facing=west,half=bottom]")
    for side in (x - 3, x + 3):
        for pz in range(z - 1, z + 3):
            b.set(side, UP + 3, pz, f"{t.slab}[type=top]")
    for pz in range(z - 1, z + 3):
        b.set(x, UP + 5, pz, "team_stained_glass")
    b.set(x, UP + 5, z - 2, t.light)
    b.set(x, UP + 5, z + 3, t.light)


def forge(b, t, x, z):
    """Where iron and gold appear, in a small smithy at the back."""
    b.fill(x - 2, FLOOR, z - 1, x + 2, FLOOR, z + 2, t.forge_floor)
    b.set(x, FLOOR, z, "iron_block")
    b.sign(x, UP, z, SOUTH, "[generator]", "$team")
    b.fill(x - 3, UP, z - 2, x + 3, UP + 2, z - 2, t.wall_block)
    for px in (x - 3, x + 3):
        b.fill(px, UP, z - 2, px, UP + 3, z - 2, t.pillar)
        b.fill(px, UP, z + 1, px, UP + 2, z + 1, t.post)
        b.set(px, UP + 3, z + 1, f"{t.slab}[type=bottom]")
    b.set(x - 2, UP, z - 1, "furnace[facing=south]")
    b.set(x + 2, UP, z - 1, "furnace[facing=south]")
    b.set(x, UP + 1, z - 2, "team_stained_glass")
    for px in range(x - 3, x + 4):
        b.set(px, UP + 3, z - 1, f"{t.stairs}[facing=north,half=bottom]")
        b.set(px, UP + 3, z - 2, "team_wool" if abs(px - x) < 2 else t.roof)
    b.fill(x - 2, UP + 3, z - 2, x - 2, UP + 5, z - 2, t.chimney)


def stall(b, t, x, z, side, kind):
    """A shop's stall. `side` is -1 west of the spawn and 1 east of it."""
    facing = EAST if side < 0 else WEST
    b.fill(x - 1, FLOOR, z - 2, x + 1, FLOOR, z + 2, t.forge_floor)
    b.sign(x, UP, z, facing, f"[{kind}]", "$team")
    back = x + 2 * side
    for pz in range(z - 2, z + 3):
        b.put(back, FLOOR, pz, t.wall_block)
        b.set(back, UP, pz, t.wall_block)
    for pz in (z - 2, z + 2):
        b.fill(back, UP, pz, back, UP + 3, pz, t.pillar)
        b.fill(x - side, UP, pz, x - side, UP + 2, pz, t.post)
    for step, px in enumerate((back, x + side, x, x - side)):
        for pz in range(z - 2, z + 3):
            stripe = "team_wool" if (pz - z) % 2 == 0 else "white_wool"
            b.set(px, UP + 3, pz, stripe if step else "team_wool")
    if kind == "shop":
        b.set(back, UP + 1, z - 1, "bookshelf")
        b.set(back, UP + 1, z, "crafting_table")
        b.set(back, UP + 1, z + 1, "bookshelf")
    else:
        b.set(back, UP + 1, z - 1, "iron_bars")
        b.set(back, UP + 1, z, "enchanting_table")
        b.set(back, UP + 1, z + 1, "iron_bars")
    b.set(back, UP + 4, z, t.light)


def base(t, seed):
    b = Blocks()
    island = Island(b, seed, 0, -1, FLOOR, 12, 15, t.base_depth, t.surface, t.under,
                    fringe=t.fringe)
    path(b, t, -1, -4, 1, 13)
    path(b, t, -7, -4, 7, -2)
    path(b, t, -1, -10, 1, -5)
    bed(b, t, 0, 3)
    b.fill(-1, FLOOR, -5, 1, FLOOR, -3, "team_terracotta")
    for x in (-2, 2):
        for z in (-6, -2):
            b.set(x, FLOOR, z, "team_wool")
    b.sign(0, UP, -4, SOUTH, "[spawn]", "$team")
    forge(b, t, 0, -10)
    b.set(-4, UP, -7, "chest[facing=south]")
    b.set(4, UP, -7, "ender_chest[facing=south]")
    for x in (-4, 4):
        b.set(x, FLOOR, -7, t.forge_floor)
    # Players look south, so the shop in the east is on their left.
    stall(b, t, 7, -3, 1, "shop")
    stall(b, t, -7, -3, -1, "upgrades")
    for x in (-4, 4):
        lamp(b, t, x, UP, 10, 2)
        b.put(x, FLOOR, 10, t.wall_block)
    for x in (-7, 7):
        t.tree(b, x, UP, -11, seed + x)
        b.put(x, FLOOR, -11, t.under[0][1][0])
    # A gate towards the middle in the team's colors.
    for x in (-3, 3):
        b.put(x, FLOOR, 12, t.wall_block)
        b.fill(x, UP, 12, x, UP + 1, 12, t.wall)
        b.set(x, UP + 2, 12, "team_wool")
    scatter(b, t, island.columns, seed)
    return b


def diamond(t, seed):
    b = Blocks()
    island = Island(b, seed, 0, 0, FLOOR, 7, 7, 9, t.surface, t.under,
                    fringe=t.fringe)
    b.fill(-2, FLOOR, -2, 2, FLOOR, 2, t.forge_floor)
    b.set(0, FLOOR, 0, "diamond_block")
    b.sign(0, UP, 0, SOUTH, "[generator]", "diamond")
    for x in (-3, 3):
        for z in (-3, 3):
            b.put(x, FLOOR, z, t.forge_floor)
            b.fill(x, UP, z, x, UP + 2, z, t.pillar)
            b.set(x, UP + 3, z, t.beam)
            b.set(x, UP + 4, z, t.light)
    for a in range(-2, 3):
        for x, z in ((a, -3), (a, 3), (-3, a), (3, a)):
            b.set(x, UP + 3, z, f"{t.slab}[type=top]")
    for a in range(-1, 2):
        for c in range(-1, 2):
            b.set(a, UP + 5, c, "light_blue_stained_glass" if a or c else "diamond_block")
    for a in range(-2, 3):
        for x, z in ((a, -2), (a, 2), (-2, a), (2, a)):
            b.set(x, UP + 4, z, f"{t.slab}[type=bottom]")
    scatter(b, t, island.columns, seed, 0.1)
    return b


def emerald(b, t, x, y, z):
    """A generator on the middle island, on its own little plinth."""
    for dx in range(-1, 2):
        for dz in range(-1, 2):
            b.set(x + dx, y, z + dz, t.forge_floor)
            for up in range(1, 4):
                b.set(x + dx, y + up, z + dz, "air")
    b.set(x, y, z, "emerald_block")
    b.sign(x, y + 1, z, SOUTH, "[generator]", "emerald")


def waiting(b, t, y=100):
    """The platform that players wait on, with a rail of glass."""
    def inside(x, z):
        return x * x + z * z <= 10.4 ** 2

    for x in range(-11, 12):
        for z in range(-11, 12):
            if not inside(x, z):
                continue
            far = (x * x + z * z) ** 0.5
            ring = int(far + 0.5)
            b.set(x, y, z, t.platform[ring % len(t.platform)])
            # Every block at the edge, corners too: the rail has no gaps.
            if not all(inside(x + dx, z + dz) for dx in (-1, 0, 1) for dz in (-1, 0, 1)):
                b.set(x, y + 1, z, t.rail)
                b.set(x, y + 2, z, t.rail)
            elif far < 8:
                b.set(x, y - 1, z, t.platform_under)
    for x, z in ((-6, -6), (6, -6), (-6, 6), (6, 6)):
        lamp(b, t, x, y + 1, z, 2)
    b.sign(0, y + 1, 3, NORTH, "[waiting]")
