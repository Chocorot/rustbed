#!/usr/bin/env python3
"""Builds the maps that come with Rustbed, the same every time.

    python3 tools/make_maps.py                  write src/maps/included/
    python3 tools/make_maps.py --render DIR     also draw pictures of them
    python3 tools/make_maps.py --world DIR      also write them as world folders
    python3 tools/make_maps.py NAME ...         only these

Needs only Python. The bundles are what the program unpacks into maps/.
"""

import argparse
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from mapmaker import java, maps, render  # noqa: E402

INCLUDED = pathlib.Path(__file__).resolve().parent.parent / "src/maps/included"
# What every map can set for itself; the server writes the same for new maps.
SETTINGS = INCLUDED.parent / "settings.toml"
MODES = {2: ("bedwars_two_four",),
         4: ("bedwars_four_three", "bedwars_four_four"),
         8: ("bedwars_eight_one", "bedwars_eight_two")}


def build(name, title, make):
    blocks = make()
    blocks.connect()
    teams = sum(1 for lines in blocks.signs.values() if lines[0] == "[spawn]")
    modes = ", ".join(f'"{mode}"' for mode in MODES.get(teams, ()))
    toml = f'name = "{title}"\nauthor = "Rustbed"\nmodes = [{modes}]\n'
    if teams:
        toml += SETTINGS.read_text()
    spawn = (0, 101, 0) if teams else (0, 65, 16)
    return blocks, java.world(blocks, title, spawn, toml)


def main():
    options = argparse.ArgumentParser()
    options.add_argument("names", nargs="*")
    options.add_argument("--render", type=pathlib.Path)
    options.add_argument("--world", type=pathlib.Path)
    args = options.parse_args()
    for name, title, make in maps.ALL:
        if args.names and name not in args.names:
            continue
        blocks, files = build(name, title, make)
        data = java.bundle(files)
        INCLUDED.mkdir(parents=True, exist_ok=True)
        (INCLUDED / f"{name}.bundle").write_bytes(data)
        print(f"{name}: {len(blocks.cells)} blocks, {len(data) // 1024} KiB")
        if args.world:
            for path, contents in files.items():
                target = args.world / name / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(contents)
        if args.render:
            args.render.mkdir(parents=True, exist_ok=True)
            render.top(blocks, args.render / f"{name}-top.png")
            render.slant(blocks, args.render / f"{name}-slant.png",
                         lambda x, y, z: y < 96, 4)
            if name == "lobby":
                render.slant(blocks, args.render / f"{name}-close.png", scale=8)
            else:
                north = min(z for (x, y, z), lines in blocks.signs.items()
                            if lines[0] == "[spawn]")
                xs = [x for (x, y, z), lines in blocks.signs.items()
                      if lines[0] == "[spawn]" and z == north]
                render.slant(blocks, args.render / f"{name}-base.png",
                             lambda x, y, z: abs(x - xs[0]) < 17 and abs(z - north - 3) < 20
                             and y < 96, 10)
                render.slant(blocks, args.render / f"{name}-middle.png",
                             lambda x, y, z: abs(x) < 28 and abs(z) < 28 and y < 96, 8)


if __name__ == "__main__":
    main()
