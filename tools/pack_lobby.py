#!/usr/bin/env python3
"""Packs a world as the lobby that comes with Rustbed.

    python3 -I tools/pack_lobby.py Asterfall-Java.zip

Takes only the level and the blocks of the zipped world folder: Rustbed runs no
data packs. The world becomes 32 blocks lower, because the clouds of releases
before 1.17 are at height 128, right before the eyes of whoever stands at 120.
What stands in it is in tools/lobby/places.toml. Needs only Python.
"""

import gzip
import hashlib
import pathlib
import re
import struct
import sys
import zipfile
import zlib

TOOLS = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))

from mapmaker import java  # noqa: E402

BUNDLE = TOOLS.parent / "src/maps/included/lobby.bundle"
WANTED = re.compile(r"[^/]+/(level\.dat|region/r\.-?\d+\.-?\d+\.mca)")
# As `seal` in src/maps/places.rs: an update may replace a file that ends so.
SEAL = "\n# While nothing in this file is changed, an update may replace it: "

SECTOR = 4096
# How many sections of 16 blocks the world goes down.
DOWN = 2


def lower_level(data):
    """The level.dat with the start of new players lower."""
    plain = gzip.decompress(data)
    key = b"\x03\0\x06SpawnY"
    at = plain.index(key) + len(key)
    height = struct.unpack(">i", plain[at:at + 4])[0] - 16 * DOWN
    return gzip.compress(plain[:at] + struct.pack(">i", height) + plain[at + 4:], 9, mtime=0)


def lower_chunk(plain):
    """A chunk with its sections lower. They must be all that has a height."""
    for other in (b"Heightmaps", b"block_entities\0\0\0\0\1"):
        if other in plain:
            sys.exit(f"this world has {other}, which cannot be lowered yet")
    key = b"\x01\0\x01Y"
    head, *sections = plain.split(key)
    count = head[-4:]
    if not head.endswith(b"\x09\0\x08sections\x0a" + count) or \
            struct.unpack(">i", count)[0] != len(sections):
        sys.exit("a chunk is not as expected: its sections must begin with Y")
    lowered = [bytes([(section[0] - DOWN) % 256]) + section[1:] for section in sections]
    return key.join([head, *lowered])


def lower_region(data):
    header, body = bytearray(2 * SECTOR), bytearray()
    for index in range(1024):
        entry = struct.unpack_from(">I", data, index * 4)[0]
        if entry == 0:
            continue
        start = (entry >> 8) * SECTOR
        length, packing = struct.unpack_from(">IB", data, start)
        if packing != 2:
            sys.exit("a chunk is not packed with zlib")
        plain = lower_chunk(zlib.decompress(data[start + 5:start + 4 + length]))
        packed = zlib.compress(plain, 9)
        packed = struct.pack(">IB", len(packed) + 1, 2) + packed
        packed += bytes(-len(packed) % SECTOR)
        place = 2 + len(body) // SECTOR
        struct.pack_into(">I", header, index * 4, place << 8 | len(packed) // SECTOR)
        body += packed
    return bytes(header + body)


def sealed(text):
    return f"{text}{SEAL}{hashlib.sha256(text.encode()).hexdigest()[:16]}\n"


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    files = {"map.toml": (TOOLS / "lobby/map.toml").read_bytes()}
    files["places.toml"] = sealed((TOOLS / "lobby/places.toml").read_text()).encode()
    with zipfile.ZipFile(sys.argv[1]) as world:
        for name in world.namelist():
            if found := WANTED.fullmatch(name):
                lower = lower_level if found[1] == "level.dat" else lower_region
                files[found[1]] = lower(world.read(name))
    if "level.dat" not in files or len(files) < 4:
        sys.exit("no world folder in this file")
    data = java.bundle(files)
    BUNDLE.write_bytes(data)
    print(f"{len(files)} files, {len(data) // 1024} KiB")


if __name__ == "__main__":
    main()
