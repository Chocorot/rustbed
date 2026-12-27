"""The layout of each map that was made for Rustbed."""

from . import themes
from .parts import FLOOR, NORTH, SOUTH, UP, base, diamond, emerald, waiting
from .voxel import Blocks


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


# Name, title and builder.
ALL = (
    ("amber_orchard", "Amber Orchard", amber_orchard),
    ("dune_ruins", "Dune Ruins", dune_ruins),
    ("frost_harbor", "Frost Harbor", frost_harbor),
    ("glowcap_hollow", "Glowcap Hollow", glowcap_hollow),
    ("sky_temple", "Sky Temple", sky_temple),
    ("neon_district", "Neon District", neon_district),
    ("cinder_crater", "Cinder Crater", cinder_crater),
    ("windmill_fields", "Windmill Fields", windmill_fields),
)
