"""A tiny arena with every kind of marker, for the tests.

    python3 tools/mapmaker/fixture.py DIR

writes the world into DIR. The tests' copies were made with it: `old` as it is,
and `new` after an official 26.4.1 server upgraded it (`--forceUpgrade`), both
cut down to the chunks with blocks and bundled (src/maps/fixtures/).
"""

import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))

from mapmaker import java  # noqa: E402
from mapmaker.voxel import Blocks  # noqa: E402


def base(b, team, z, towards):
    """An island around spawn 0, 65, z. `towards` is 1 or -1 along z."""
    color = ("red", "blue")[team]
    name = ("red", "Blue")[team]
    b.fill(-6, 64, z - 6, 6, 64, z + 6, "stone")
    front = 8 if towards < 0 else 0
    b.sign(0, 65, z, 0 if towards > 0 else 8, " [Spawn] ", name)
    b.sign(-4, 65, z, front, "[GENERATOR]", name)
    b.sign(4, 65, z, front, "[shop]", name)
    b.sign(4, 65, z + 3 * towards, front, "[ upgrades ]", "")
    facing = "south" if towards > 0 else "north"
    b.set(0, 65, z + 3 * towards, f"{color}_bed[facing={facing},part=foot]")
    b.set(0, 65, z + 4 * towards, f"{color}_bed[facing={facing},part=head]")
    b.set(-3, 65, z - 3 * towards, "chest[facing=south]")
    b.set(3, 65, z - 3 * towards, "ender_chest[facing=south]")


def fixture():
    b = Blocks()
    base(b, 0, -20, 1)
    base(b, 1, 20, -1)
    b.fill(-3, 64, -3, 3, 64, 3, "stone_bricks")
    b.sign(-2, 65, 0, 0, "[generator]", "diamond")
    b.sign(2, 65, 0, 0, "[generator]", "Emerald")
    b.fill(-2, 90, -2, 2, 90, 2, "smooth_stone")
    b.sign(0, 91, 0, 4, "[waiting]")
    b.sign(0, 96, 0, 0, "[center]")
    b.sign(-12, 55, -30, 0, "[corner]")
    b.sign(12, 85, 30, 0, "[corner]")
    # Things that stay: a sign, a banner and a head.
    b.sign(2, 65, 2, 0, "Keep me", "[1]")
    b.set(-2, 65, 2, "white_banner[rotation=0]")
    b.entities[(-2, 65, 2)] = {
        "id": "minecraft:banner",
        "Patterns": [{"Pattern": "cr", "Color": 14}],
    }
    b.set(-2, 65, -2, "player_head[rotation=0]")
    b.entities[(-2, 65, -2)] = {"id": "minecraft:skull", "SkullOwner": {
        "Id": java.Ints([1, 2, 3, 4]), "Name": "Example",
        "Properties": {"textures": [{"Value": "abc"}]}}}
    return b


if __name__ == "__main__":
    files = java.world(fixture(), "fixture", (0, 66, 0), "")
    for path, contents in files.items():
        if path != "map.toml":
            target = pathlib.Path(sys.argv[1]) / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(contents)
