"""Blocks in memory: placing, turning, noise and the shapes of islands."""

import math

COLORS = ("red", "blue", "lime", "yellow", "cyan", "white", "pink", "gray")
# The name of each team on a sign, in the order of COLORS.
TEAMS = ("red", "blue", "green", "yellow", "aqua", "white", "pink", "gray")

_TURNED = ("north", "east", "south", "west")


def noise(seed, x, z=0.0):
    """Smooth value noise in -1..1, the same on every machine."""
    def corner(i, j):
        h = (i * 374761393 + j * 668265263 + seed * 2147483647) & 0xFFFFFFFF
        h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
        return ((h ^ (h >> 16)) & 0xFFFF) / 32767.5 - 1.0

    i, j = math.floor(x), math.floor(z)
    fx, fz = x - i, z - j
    fx, fz = fx * fx * (3 - 2 * fx), fz * fz * (3 - 2 * fz)
    low = corner(i, j) + (corner(i + 1, j) - corner(i, j)) * fx
    high = corner(i, j + 1) + (corner(i + 1, j + 1) - corner(i, j + 1)) * fx
    return low + (high - low) * fz


def chance(seed, x, y, z=0):
    """A number in 0..1 that belongs to a place."""
    h = (x * 73856093) ^ (y * 19349663) ^ (z * 83492791) ^ (seed * 2654435761)
    h &= 0xFFFFFFFF
    h = ((h ^ (h >> 15)) * 2246822519) & 0xFFFFFFFF
    h = ((h ^ (h >> 13)) * 3266489917) & 0xFFFFFFFF
    return ((h ^ (h >> 16)) & 0xFFFFFF) / 0xFFFFFF


def block(text):
    """`oak_stairs[facing=east,half=top]` as a name and its properties."""
    name, _, rest = text.partition("[")
    props = dict(pair.split("=") for pair in rest.rstrip("]").split(",") if pair)
    return name, props


def turn_block(state, turns):
    """A block turned clockwise, seen from above, by quarter turns."""
    name, props = state
    turns %= 4
    if not turns or not props:
        return state
    new = dict(props)
    if "facing" in props and props["facing"] in _TURNED:
        new["facing"] = _TURNED[(_TURNED.index(props["facing"]) + turns) % 4]
    if "axis" in props and turns % 2 and props["axis"] != "y":
        new["axis"] = "z" if props["axis"] == "x" else "x"
    if "rotation" in props:
        new["rotation"] = str((int(props["rotation"]) + 4 * turns) % 16)
    if any(side in props for side in _TURNED):
        for index, side in enumerate(_TURNED):
            before = _TURNED[(index - turns) % 4]
            if before in props:
                new[side] = props[before]
    return name, new


def turn(x, z, turns):
    for _ in range(turns % 4):
        x, z = -z, x
    return x, z


class Blocks:
    def __init__(self):
        self.cells = {}
        # Sign position -> the four lines.
        self.signs = {}
        # Other block entities: position -> NBT, without the position.
        self.entities = {}

    def set(self, x, y, z, text):
        if text is None:
            return
        if text == "air":
            self.cells.pop((x, y, z), None)
        else:
            self.cells[(x, y, z)] = block(text) if isinstance(text, str) else text

    def put(self, x, y, z, text):
        """Places a block only where there is none."""
        if (x, y, z) not in self.cells:
            self.set(x, y, z, text)

    def get(self, x, y, z):
        found = self.cells.get((x, y, z))
        return found[0] if found else "air"

    def fill(self, x1, y1, z1, x2, y2, z2, text):
        for x in range(min(x1, x2), max(x1, x2) + 1):
            for y in range(min(y1, y2), max(y1, y2) + 1):
                for z in range(min(z1, z2), max(z1, z2) + 1):
                    self.set(x, y, z, text)

    def top(self, x, z, limit=200):
        """The height of the highest block of a column, or None."""
        for y in range(limit, -1, -1):
            if (x, y, z) in self.cells:
                return y
        return None

    def sign(self, x, y, z, rotation, first, second="", wood="oak"):
        """A standing sign. Rotation 0 writes towards south, 4 west."""
        self.set(x, y, z, f"{wood}_sign[rotation={rotation % 16}]")
        self.signs[(x, y, z)] = [first, second, "", ""]

    def stamp(self, other, ox, oz, turns=0, team=None):
        """Copies another set of blocks here, turned, in a team's colors."""
        for (x, y, z), (name, props) in other.cells.items():
            x, z = turn(x, z, turns)
            if team is not None:
                name = name.replace("team_", COLORS[team] + "_")
            self.cells[(x + ox, y, z + oz)] = turn_block((name, props), turns)
        for (x, y, z), lines in other.signs.items():
            x, z = turn(x, z, turns)
            if team is not None:
                lines = [TEAMS[team] if line == "$team" else line for line in lines]
            self.signs[(x + ox, y, z + oz)] = lines

    def connect(self):
        """Joins fences, walls, bars and panes to what is beside them, which
        Minecraft only does when a block is placed by hand."""
        joiners = {}
        for pos, (name, _) in self.cells.items():
            if name.endswith("_wall") and "sign" not in name:
                joiners[pos] = "wall"
            elif name.endswith("_fence"):
                joiners[pos] = "fence"
            elif name == "iron_bars" or name.endswith("_pane"):
                joiners[pos] = "pane"
        sides = (("north", 0, -1), ("east", 1, 0), ("south", 0, 1), ("west", -1, 0))
        for (x, y, z), family in joiners.items():
            name, props = self.cells[(x, y, z)]
            props = dict(props)
            joined = []
            for side, dx, dz in sides:
                beside = (x + dx, y, z + dz)
                other = joiners.get(beside)
                yes = other == family or solid(self.get(*beside))
                joined.append(yes)
                if family == "wall":
                    props[side] = "low" if yes else "none"
                else:
                    props[side] = "true" if yes else "false"
            if family == "wall":
                north, east, south, west = joined
                straight = (north and south and not east and not west) or (
                    east and west and not north and not south
                )
                above = self.get(x, y + 1, z)
                props["up"] = "false" if straight and above == "air" else "true"
            self.cells[(x, y, z)] = (name, props)


_PARTIAL = (
    "_stairs", "_slab", "_fence", "_wall", "_pane", "_bed", "_sign", "_carpet",
    "_banner", "_leaves", "_fence_gate", "_trapdoor", "_door",
)
_THIN = {
    "air", "iron_bars", "torch", "dead_bush", "grass", "fern", "poppy", "dandelion",
    "red_mushroom", "brown_mushroom", "snow", "chain", "cactus", "chest",
    "ender_chest", "azure_bluet", "oxeye_daisy", "allium", "blue_orchid",
    "red_tulip", "orange_tulip", "lantern", "end_rod", "vine", "lily_pad",
    "soul_lantern", "cobweb",
}


def solid(name):
    return name not in _THIN and not name.endswith(_PARTIAL)


class Island:
    """A rounded island with a noisy edge and layered stone tapering below.

    `surface(x, z, edge)` picks the top block, `under` lists (depth, blocks) from
    the top down, and `edge` is 0 in the middle and 1 at the rim.
    """

    def __init__(self, blocks, seed, cx, cz, y, rx, rz, depth, surface, under,
                 wobble=0.16, fringe=None):
        self.columns = {}
        for x in range(cx - rx - 4, cx + rx + 5):
            for z in range(cz - rz - 4, cz + rz + 5):
                dx, dz = (x - cx) / rx, (z - cz) / rz
                angle = math.atan2(dz, dx)
                around = noise(seed, math.cos(angle) * 2.3, math.sin(angle) * 2.3)
                fine = noise(seed + 1, x * 0.31, z * 0.31)
                edge = math.hypot(dx, dz) / (1 + wobble * around + 0.07 * fine)
                if edge >= 1:
                    continue
                self.columns[(x, z)] = edge
        for (x, z), edge in self.columns.items():
            # An upturned cone with ledges, so that it looks like torn-off rock.
            deep = (1 - edge) ** 0.75 * depth * 1.15 + (1 - edge ** 4) * 2.5
            deep *= 0.75 + 0.45 * noise(seed + 2, x * 0.19, z * 0.19)
            deep += 1.6 * noise(seed + 8, x * 0.5, z * 0.5)
            # A few short teeth of rock.
            if edge < 0.55 and chance(seed + 3, x, 0, z) < 0.025:
                deep += 1 + chance(seed + 4, x, 1, z) * depth * 0.3
            deep = max(1, int(round(deep)))
            blocks.set(x, y, z, surface(x, z, edge))
            for down in range(1, deep + 1):
                shifted = down + noise(seed + 5, x * 0.2, z * 0.2) * 1.4
                for limit, choices in under:
                    if shifted <= limit:
                        break
                pick = choices[int(chance(seed + 6, x, y - down, z) * len(choices))]
                blocks.set(x, y - down, z, pick)
            if fringe and edge > 0.86:
                length = int(chance(seed + 7, x, 2, z) * 3.4) - 1
                for down in range(1, length + 1):
                    blocks.put(x, y - deep - down, z, fringe)
