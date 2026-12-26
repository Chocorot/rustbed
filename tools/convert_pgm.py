#!/usr/bin/env python3
"""Turns PGM Bed Wars maps (a 1.8 world with a map.xml) into Rustbed maps.

    python3 -I tools/convert_pgm.py SOURCE --commit HASH
                                    write src/maps/included/ for every map
    ... --render DIR                also draw pictures of them
    ... --world DIR                 also write them as world folders
    ... --no-bundle                 leave src/maps/included/ alone
    ... NAME ...                    only these folders of SOURCE

SOURCE is a copy of `other/bedwars` of the CommunityMaps repository at the
commit HASH, which goes into the credits. Its files are only read. Needs only
Python.
"""

import argparse
import json
import math
import pathlib
import re
import sys
import xml.etree.ElementTree as ElementTree

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from mapmaker import java, legacy, parts, render  # noqa: E402
from mapmaker.voxel import Blocks  # noqa: E402

INCLUDED = pathlib.Path(__file__).resolve().parent.parent / "src/maps/included"
# What every map can set for itself; the server writes the same for new maps.
SETTINGS = INCLUDED.parent / "settings.toml"
SOURCE = "https://github.com/OvercastCommunity/CommunityMaps"
LICENSE = "https://creativecommons.org/licenses/by-sa/4.0/"
MODES = {4: ("bedwars_four_three", "bedwars_four_four"),
         8: ("bedwars_eight_one", "bedwars_eight_two")}
# The maps that come with Rustbed. Luxor and Thunderbird, with 12 players a team
# and other rules, are not among them.
MAPS = ("above_the_clouds", "arid", "ayutthaya", "bodiam_castle", "grand_enterprise",
        "imperium", "kaia", "karesansui", "riptide", "rizz", "sagojn", "savoy",
        "somnosphere", "spore", "undergrowth")
# PGM's colors: the team's word on a sign, and the color of its bed.
TEAMS = {
    "red": ("red", "red"), "dark red": ("red", "red"), "blue": ("blue", "blue"),
    "green": ("green", "lime"), "dark green": ("green", "lime"),
    "yellow": ("yellow", "yellow"), "gold": ("yellow", "yellow"),
    "aqua": ("aqua", "cyan"), "dark aqua": ("aqua", "cyan"),
    "white": ("white", "white"), "light purple": ("pink", "pink"),
    "gray": ("gray", "gray"), "dark gray": ("gray", "gray"),
}
# How far a player reaches, less a little.
REACH = 4.0
# The platform for waiting, for maps that have none of their own.
PLATFORM = parts.Theme(
    platform=("quartz_block", "smooth_stone", "stone_bricks"),
    platform_under="stone_bricks", rail="light_blue_stained_glass", post="birch_fence",
    light="sea_lantern", slab="quartz_slab")
# The most blocks that the place for observers may have to become the waiting
# area, all of which disappear at the start, and the least room on it.
MOST_WAITING, LEAST_ROOM = 4000, 40


class Team:
    def __init__(self, element):
        self.id = element.get("id")
        self.word, self.dye = TEAMS[element.get("color")]
        self.size = int(element.get("max"))


def numbers(text):
    return tuple(float(part) for part in text.split(","))


def people(root, tag):
    """The names of the authors, which are in the comments, and their parts."""
    found = []
    for group in root.iter(tag):
        for child in group:
            if child.tag is ElementTree.Comment:
                if found and not found[-1][0]:
                    found[-1][0] = child.text.strip()
            else:
                name = (child.text or "").strip()
                found.append([name, child.get("contribution", ""), child.get("uuid")])
    for person in found:
        person[0] = person[0] or f"player {person[2]}"
    return found


class Plan:
    """What a map.xml says."""

    def __init__(self, path):
        text = path.read_text(encoding="utf-8")
        if len(text) > 1 << 20 or "<!DOCTYPE" in text or "<!ENTITY" in text:
            raise ValueError("map.xml is too large or defines entities")
        builder = ElementTree.TreeBuilder(insert_comments=True)
        root = ElementTree.fromstring(text, ElementTree.XMLParser(target=builder))
        self.name = root.findtext("name").strip()
        self.version = root.findtext("version").strip()
        self.authors = people(root, "authors")
        self.contributors = people(root, "contributors")
        self.height = int(root.findtext("maxbuildheight"))
        self.teams = [Team(team) for team in root.find("teams").iter("team")]
        self.regions = {region.get("id"): region for region in root.find("regions").iter()
                        if isinstance(region.tag, str) and region.get("id")}
        self.spawns, self.center = {}, None
        for spawn in root.find("spawns"):
            if not isinstance(spawn.tag, str):
                continue
            region = spawn.find("region")
            place = self.regions[spawn.get("region")] if region is None else region[0]
            yaw = float(spawn.get("yaw") or (region.get("yaw") if region is not None else 0) or 0)
            if spawn.tag == "default":
                self.center = self.point(place)
            else:
                self.spawns[spawn.get("team")] = self.point(place), yaw
        self.keepers = {"item-shop": [], "upgrade-shop": []}
        for group in root.find("shopkeepers"):
            for keeper in group:
                if isinstance(keeper.tag, str):
                    self.keepers[group.get("shop")].append(
                        (numbers(keeper.text), float(keeper.get("yaw", 0))))
        # What the map does beyond its include, which Rustbed does not.
        self.pads = any(apply.get("velocity") for apply in root.iter("apply"))

    @staticmethod
    def point(region):
        return numbers(region.get("base") or region.get("center") or region.text)

    def group(self, name):
        return [self.point(region) for region in self.regions[name]
                if isinstance(region.tag, str)]

    def bed(self, team):
        """The middle of a team's bed, or of half of it."""
        region = self.regions[f"{team.id}-bed"]
        low = numbers(region.get("min"))
        if region.get("size"):
            high = tuple(a + b for a, b in zip(low, numbers(region.get("size"))))
        else:
            high = numbers(region.get("max"))
        return tuple((a + b) / 2 for a, b in zip(low, high))

    def chest(self, team):
        return tuple(int(part) for part in numbers(self.regions[f"{team.id}-chest"].text))

    def bounds(self):
        """The lowest and highest x and z of the map."""
        region = self.regions["map"]
        if region.tag == "circle":
            x, z = numbers(region.get("center"))
            far = float(region.get("radius"))
            return x - far, z - far, x + far, z + far
        a, b = numbers(region.get("min")), numbers(region.get("max"))
        return min(a[0], b[0]), min(a[1], b[1]), max(a[0], b[0]) - 1, max(a[1], b[1]) - 1


class Converter:
    def __init__(self, folder):
        self.folder = folder
        self.plan = Plan(folder / "map.xml")
        self.notes = []
        self.changes = []
        self.spawn_of = {}
        self.platform = set()
        beds = [(self.plan.bed(team), team) for team in self.plan.teams]

        def color(at):
            far, dye = min((math.dist(bed, [part + 0.5 for part in at]), team.dye)
                           for bed, team in beds)
            return dye if far < 3 else "red"

        self.blocks = legacy.read(folder, color)
        self.cells = self.blocks.cells

    def note(self, text):
        self.notes.append(text)

    # --- Places ---

    def stands(self, x, y, z):
        """How badly a player stands in a cell: 0 is well, None not at all."""
        here, head = self.cells.get((x, y, z)), self.cells.get((x, y + 1, z))
        below = self.cells.get((x, y - 1, z))
        if below is None or legacy.passable(below) or not legacy.passable(head):
            return None
        if here is None:
            return 0
        if here[0].endswith("_carpet") or here[0] == "barrier":
            return 2
        return 1 if legacy.passable(here) else None

    def spot(self, point, what):
        """The cell for a marker at a point: the nearest that one can stand in."""
        x, y, z = point
        best = None
        for up in (0, 1, -1, 2, -2, 3, -3, -4):
            for cx in {math.floor(x), math.ceil(x) - 1}:
                for cz in {math.floor(z), math.ceil(z) - 1}:
                    badly = self.stands(cx, math.floor(y) + up, cz)
                    if badly is not None and (cx, math.floor(y) + up, cz) not in self.blocks.signs:
                        found = (abs(up), badly, cx, math.floor(y) + up, cz)
                        best = min(best, found) if best else found
        if best is None:
            at = tuple(math.floor(part) for part in point)
            self.note(f"nobody can stand at the {what} at {point}: "
                      f"{[self.cells.get((at[0], at[1] + up, at[2])) for up in (-1, 0, 1)]}")
            return at
        up, badly, *at = best
        if up:
            self.note(f"the {what} at {point} moved to height {at[1]}")
        if badly:
            self.note(f"the {what} takes the place of {self.cells[tuple(at)][0]} at {at}")
        below = self.cells[(at[0], at[1] - 1, at[2])]
        if below[1].get("type") == "bottom":
            self.note(f"the {what} at {at} is above a lower slab")
        return tuple(at)

    def sign(self, at, yaw, first, second=""):
        self.blocks.entities.pop(at, None)
        gone = self.cells.get(at, ("",))[0]
        if gone.endswith("_carpet"):
            # The marker's cell is emptied, so the floor takes the color.
            self.cells[(at[0], at[1] - 1, at[2])] = (gone.replace("_carpet", "_wool"), {})
            change = "carpet under a keeper became wool in the floor"
            if change not in self.changes:
                self.changes.append(change)
        self.blocks.sign(*at, round(yaw / 22.5), first, second)

    # --- Steps ---

    def teams(self):
        plan = self.plan
        nearest = {}
        for shop, keepers in plan.keepers.items():
            for team in plan.teams:
                spawn = plan.spawns[team.id][0]
                nearest[shop, team.id] = min(keepers, key=lambda k: math.dist(k[0], spawn))
        for team in plan.teams:
            spawn, yaw = plan.spawns[team.id]
            at = self.spot(spawn, f"{team.word} spawn")
            self.sign(at, yaw, "[spawn]", team.word)
            self.spawn_of[team.id] = at
            shop, upgrades = nearest["item-shop", team.id], nearest["upgrade-shop", team.id]
            # Left of a player who looks along yaw 0 (south) is east.
            left = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
            side = [sum(l * (k[0][i] - spawn[i]) for l, i in zip(left, (0, 2)))
                    for k in (shop, upgrades)]
            if side[0] < side[1]:
                self.note(f"{team.word}'s item shop was on the right: the keepers changed places")
                shop, upgrades = upgrades, shop
                self.changes.append(f"the keepers of {team.word} changed places")
            shops = self.spot(shop[0], f"{team.word} shop")
            self.sign(shops, shop[1], "[shop]", team.word)
            if min(side) > -3:
                place, look = self.across(at, yaw, shops, shop[1])
                self.note(f"{team.word}'s keepers were both on the left: the upgrades moved "
                          f"to {place}")
                change = "the upgrades keepers moved to the right of the spawns"
                if change not in self.changes:
                    self.changes.append(change)
            else:
                place, look = self.spot(upgrades[0], f"{team.word} upgrades"), upgrades[1]
            self.sign(place, look, "[upgrades]", team.word)
            forge = min(plan.group("iron-gold-generators"), key=lambda g: math.dist(g, spawn))
            self.sign(self.spot(forge, f"{team.word} generator"), 0, "[generator]", team.word)

    def across(self, spawn, yaw, shop, look):
        """A place for the upgrades opposite the item shop, right of the spawn."""
        left = round(math.cos(math.radians(yaw))), round(math.sin(math.radians(yaw)))

        def side(at):
            return (at[0] - spawn[0]) * left[0] + (at[2] - spawn[2]) * left[1]

        twice = 2 * side(shop)
        mirrored = shop[0] - twice * left[0], shop[1], shop[2] - twice * left[1]
        near = [at for at in self.walk(spawn)
                if side(at) <= -4 and math.dist(at, spawn) < 12 and at[1] == spawn[1]
                and self.stands(*at) in (0, 2)
                and self.straight(spawn, at)
                and all(math.dist(at, other) >= 2 for other in self.markers())
                and not any(self.cells.get((at[0] + dx, at[1], at[2] + dz), ("",))[0]
                            .endswith(("chest", "_door"))
                            for dx in (-1, 0, 1) for dz in (-1, 0, 1))]
        if not near:
            raise ValueError(f"there is no place opposite the shop at {shop}")
        return min(near, key=lambda at: (math.dist(at, mirrored), at)), (2 * yaw - look) % 360

    def generators(self):
        for kind in ("diamond", "emerald"):
            for point in self.plan.group(f"{kind}-generators"):
                self.sign(self.spot(point, f"{kind} generator"), 0, "[generator]", kind)

    def beds(self):
        """Makes sure that the bed that counts in map.xml is the only one near
        its spawn, as Rustbed takes the closest."""
        real = set()
        for team in self.plan.teams:
            x, y, z = self.plan.bed(team)
            found = {at for at, (name, _) in self.cells.items() if name.endswith("_bed")
                     and math.dist(at[::2], (x - 0.5, z - 0.5)) < 0.8 and abs(at[1] - y) < 2}
            for at in list(found):
                props = self.cells[at][1]
                side = props["facing"]
                step = legacy.STEP[side if props["part"] == "foot" else legacy.OPPOSITE[side]]
                found.add((at[0] + step[0], at[1], at[2] + step[1]))
            if len(found) != 2:
                raise ValueError(f"{team.word}'s bed is not two blocks: {found}")
            real |= found
        for at, (name, _) in list(self.cells.items()):
            if name.endswith("_bed") and at not in real:
                if min(math.dist(at, spawn) for spawn, _ in self.plan.spawns.values()) < 40:
                    raise ValueError(f"the bed at {at} does not count, but is near a spawn")
                self.note(f"half a bed at {at} is for show")

    def chests(self):
        for team in self.plan.teams:
            spawn = self.spawn_of[team.id]
            for name in ("chest", "ender_chest"):
                near = sorted((math.dist(at, spawn), at) for at, cell in self.cells.items()
                              if cell[0] == name and math.dist(at, spawn) <= 32)
                if not near:
                    self.note(f"{team.word} has no {name}")
                elif name == "chest" and near[0][1] != self.plan.chest(team):
                    self.note(f"{team.word}'s chest is at {near[0][1]}, not where map.xml "
                              f"says: {self.plan.chest(team)}")

    def bounds(self):
        """The corners of where players may build: those of the playing field,
        but not far from the blocks, and within the view of all players if the
        blocks are."""
        middle = self.middle()
        low = [math.floor(part) for part in self.plan.bounds()[:2]]
        high = [math.floor(part) for part in self.plan.bounds()[2:]]
        for i, center in enumerate(middle):
            used = [at[i * 2] for at in self.cells]
            low[i] = max(low[i], min(used) - 5)
            high[i] = min(high[i], max(used) + 5)
            if min(used) >= center - 128 and max(used) < center + 128:
                low[i], high[i] = max(low[i], center - 128), min(high[i], center + 127)
        ground = min(at[1] for at in self.markers())
        for (x, z), y, up in ((low, max(0, ground - 12), 1),
                              (high, min(255, self.plan.height - 1), -1)):
            while (x, y, z) in self.cells:
                y += up
            self.sign((x, y, z), 0, "[corner]")

    def markers(self):
        return [at for at, lines in self.blocks.signs.items() if lines[0].startswith("[")]

    def middle(self):
        """Between the spawns, as the circle of the playing field may be off."""
        places = [spawn for spawn, _ in self.plan.spawns.values()]
        return tuple(math.floor(sum(pick(place[i] for place in places) for pick in (min, max)) / 2)
                     for i in (0, 2))

    def joined(self, start):
        """The blocks that hang together with one, corners too."""
        found, open_ = {start}, [start]
        while open_:
            x, y, z = open_.pop()
            for step in range(27):
                at = x + step % 3 - 1, y + step // 3 % 3 - 1, z + step // 9 - 1
                if at in self.cells and at not in found:
                    found.add(at)
                    open_.append(at)
        return found

    def outside(self):
        """Leaves out what floats outside the playing field, where only
        observers were. Without a fence, Rustbed's players could build there."""
        region = self.plan.regions["map"]
        west, north, east, south = self.plan.bounds()
        if region.tag == "circle":
            x, z = numbers(region.get("center"))
            far = float(region.get("radius")) + 1

            def within(at):
                return math.dist(at[::2], (x, z)) <= far
        else:
            def within(at):
                return west - 1 <= at[0] <= east + 1 and north - 1 <= at[2] <= south + 1

        out = {at for at in self.cells if not within(at)}
        gone = 0
        while out:
            piece = self.joined(out.pop())
            out -= piece
            if any(within(at) for at in piece):
                continue
            gone += len(piece)
            for at in piece:
                del self.cells[at]
                self.blocks.signs.pop(at, None)
                self.blocks.entities.pop(at, None)
        if gone:
            self.note(f"{gone} blocks outside the playing field were left out")
            self.changes.append("the island of the observers, outside the playing field, was "
                                "left out")

    def waiting(self):
        """The place for observers, if it floats by itself above the map. Or
        else a new platform."""
        x, z = self.middle()
        try:
            own = self.observers()
        except ValueError as error:
            self.note(f"the place for observers cannot be the waiting area: {error}")
        else:
            at = self.spot(self.plan.center, "waiting area")
            self.platform = own | self.fence(at)
            self.sign(at, 0, "[waiting]")
            self.changes.append("the platform for observers became the waiting area, with "
                                "barriers around it, and disappears at the start of a match")
            return
        top = max((at[1] for at in self.cells if math.dist(at[::2], (x, z)) < 14), default=0)
        y = max(top, self.plan.height) + 10
        new = Blocks()
        parts.waiting(new, PLATFORM, y)
        self.blocks.stamp(new, x, z)
        self.platform = {(a + x, b, c + z) for a, b, c in new.cells}
        self.changes.append("a waiting platform was added above the middle")

    def observers(self):
        """The blocks of the platform for observers."""
        x, y, z = (math.floor(part) for part in self.plan.center)
        start = next(((x, y - down, z) for down in range(4) if (x, y - down, z) in self.cells),
                     None)
        if start is None:
            raise ValueError("it has no floor")
        found = self.joined(start)
        if len(found) > MOST_WAITING:
            raise ValueError("it is large, or a part of the map")
        if min(at[1] for at in found) < self.plan.height:
            raise ValueError("it is at a height where players build")
        room = len(self.walk(self.spot(self.plan.center, "waiting area")))
        if room < LEAST_ROOM:
            raise ValueError(f"it has room for only {room}")
        low, high = ([pick(at[i] for at in found) + more for i in range(3)]
                     for pick, more in ((min, -2), (max, 2)))
        if any(at not in found and all(a <= b <= c for a, b, c in zip(low, at, high))
               for at in self.cells):
            raise ValueError("other blocks are in the same box")
        return found

    def fence(self, start):
        """Barriers around the floor that one stands on, five blocks high."""
        x, y, z = start
        seen, open_, posts = {(x, z)}, [(x, z)], set()
        while open_:
            x, z = open_.pop()
            if (x, y - 1, z) not in self.cells:
                for up in range(5):
                    if (x, y + up, z) not in self.cells:
                        self.cells[(x, y + up, z)] = ("barrier", {})
                        posts.add((x, y + up, z))
                continue
            if (x, y, z) in self.cells and (x, y + 1, z) in self.cells:
                continue
            for dx, dz in legacy.STEP.values():
                if (x + dx, z + dz) not in seen:
                    seen.add((x + dx, z + dz))
                    open_.append((x + dx, z + dz))
        return posts

    def spectators(self):
        """Above the middle, or as close to it as there is open sky."""
        x, z = self.middle()
        y = max(at[1] for at in self.spawn_of.values()) + 28
        tall = {at[::2] for at in self.cells if at[1] >= y - 2 and at not in self.platform}
        free = min(((a, c) for a in range(x - 60, x + 61) for c in range(z - 60, z + 61)
                    if not any((a + i, c + j) in tall for i in (-1, 0, 1) for j in (-1, 0, 1))),
                   key=lambda place: (math.dist(place, (x, z)), place))
        while any((free[0], y + up, free[1]) in self.cells for up in range(-1, 3)):
            y -= 1
        self.sign((free[0], y, free[1]), 0, "[center]")

    def centre(self):
        """Moves the map to x 0, z 0, where the dragons of sudden death fly."""
        dx, dz = self.middle()

        def moved(places):
            return {(x - dx, y, z - dz): what for (x, y, z), what in places.items()}

        blocks = self.blocks
        self.cells = blocks.cells = moved(blocks.cells)
        blocks.signs, blocks.entities = moved(blocks.signs), moved(blocks.entities)
        self.platform = {(x - dx, y, z - dz) for x, y, z in self.platform}
        self.spawn_of = {team: (x - dx, y, z - dz)
                         for team, (x, y, z) in self.spawn_of.items()}
        if dx or dz:
            self.changes.append(f"it was moved by {-dx} along x and {-dz} along z, to be "
                                "around x 0, z 0")

    # --- Checks ---

    def walk(self, start):
        """Every cell that a player can walk to without placing a block."""
        seen, open_ = {start}, [start]
        while open_:
            x, y, z = open_.pop()
            for dx, dz in legacy.STEP.values():
                for up in (1, 0, -1, -2, -3):
                    at = x + dx, y + up, z + dz
                    if up == 1 and not legacy.passable(self.cells.get((x, y + 2, z))):
                        continue
                    cell = self.cells.get(at)
                    ground = self.cells.get((at[0], at[1] - 1, at[2]))
                    # One stands in the cell of a carpet or low slab, not above.
                    low = cell and (cell[0].endswith("_carpet") or cell[1].get("type") == "bottom"
                                    or cell[0] == "snow")
                    if not (low or legacy.passable(cell)) or not legacy.passable(
                            self.cells.get((at[0], at[1] + 1, at[2]))):
                        continue
                    if not low and legacy.passable(ground):
                        continue
                    if at not in seen:
                        seen.add(at)
                        open_.append(at)
                    break
        return seen

    def straight(self, start, end):
        """Whether one can walk between two cells of a height in a line."""
        for step in range(1, 40):
            x, z = (math.floor(a + 0.5 + (b - a) * step / 40)
                    for a, b in zip(start[::2], end[::2]))
            if (x, start[1], z) != start and self.stands(x, start[1], z) is None:
                return False
        return True

    def sees(self, stand, target):
        """Whether a player who stands in a cell can click a block."""
        eye = stand[0] + 0.5, stand[1] + 1.62, stand[2] + 0.5
        for part in ((0.5, 0.9, 0.5), (0.1, 0.5, 0.5), (0.9, 0.5, 0.5), (0.5, 0.5, 0.1),
                     (0.5, 0.5, 0.9)):
            to = [a + b for a, b in zip(target, part)]
            if math.dist(eye, to) > REACH:
                continue
            for step in range(1, 40):
                at = tuple(math.floor(a + (b - a) * step / 40) for a, b in zip(eye, to))
                if at != target and not legacy.passable(self.cells.get(at)):
                    break
            else:
                return True
        return False

    def fair(self):
        """Says where the bases differ in how far things are."""
        signs = [(at, lines) for at, lines in self.blocks.signs.items()]
        found = {}
        for team in self.plan.teams:
            spawn = self.spawn_of[team.id]
            own = {lines[0]: at for at, lines in signs if lines[1] == team.word}
            found[team.word] = {
                "neighbor": min(math.dist(spawn, other) for other in self.spawn_of.values()
                                if other != spawn),
                **{word: math.dist(spawn, own[word])
                   for word in ("[shop]", "[upgrades]", "[generator]")},
                **{kind: min(math.dist(spawn, at) for at, lines in signs if lines[1] == kind)
                   for kind in ("diamond", "emerald")}}
        for word in next(iter(found.values())):
            far = {team: round(parts[word], 1) for team, parts in found.items()}
            if max(far.values()) - min(far.values()) > 1.6:
                self.note(f"the bases differ in how far the {word} is: {far}")

    def reach(self):
        """Says what a team cannot walk to or open on its own island."""
        for team in self.plan.teams:
            spawn = self.spawn_of[team.id]
            near = {at for at in self.walk(spawn) if math.dist(at, spawn) < 48}
            goals = {}
            for name in ("chest", "ender_chest"):
                found = [at for at, cell in self.cells.items() if cell[0] == name]
                if found:
                    goals[name] = min(found, key=lambda at: math.dist(at, spawn))
            for at, lines in self.blocks.signs.items():
                if lines[0] in ("[shop]", "[upgrades]", "[generator]") and lines[1] == team.word:
                    goals[lines[0]] = at
            goals["bed"] = tuple(math.floor(part) for part in self.plan.bed(team))
            for name, goal in goals.items():
                if not any(math.dist(at, goal) < 6 and self.sees(at, goal) for at in near):
                    self.note(f"{team.word} cannot reach its {name} at {goal}")

    def convert(self):
        self.outside()
        self.beds()
        self.teams()
        self.generators()
        self.chests()
        self.bounds()
        self.waiting()
        self.spectators()
        self.reach()
        self.fair()
        self.centre()
        if self.plan.pads:
            self.changes.append("its jump pads do nothing in Rustbed")
        for at in self.cells:
            if not 0 <= at[1] <= 255:
                raise ValueError(f"a block is outside the heights 0 to 255: {at}")

    def credits(self, name, commit):
        def listed(found):
            return "\n".join(f"- {person}" + (f": {part}" if part else "")
                             for person, part, _ in found) or "- none named"

        plan = self.plan
        changes = [
            "converted from a Minecraft 1.8 world to a 1.20.1 one, with the same blocks",
            "beds got the color of their team",
            "item frames, armor stands, paintings and what chests hold were left out",
            "signs that mark the spawns, shops, generators, spectators and corners were "
            "added; they do not show in the game", *self.changes]
        return f"""{plan.name}
{"=" * len(plan.name)}

A Bed Wars map from the CommunityMaps of the Overcast Community, version {plan.version}.

Authors:
{listed(plan.authors)}

Contributors:
{listed(plan.contributors)}

Source: {SOURCE}/tree/{commit}/other/bedwars/{name}
License: Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0)
{LICENSE}

This is a changed version, made for Rustbed by tools/convert_pgm.py:
{chr(10).join(f"- {change}" for change in changes)}

This version is under the same license, CC BY-SA 4.0. The authors and the Overcast
Community do not endorse Rustbed. The license gives no warranties.
"""

    def files(self, name, commit):
        """The files of the world folder."""
        plan = self.plan
        author = ", ".join(person for person, _, _ in plan.authors)
        modes = ", ".join(f'"{mode}"' for mode in MODES[len(plan.teams)])
        toml = f"name = {json.dumps(plan.name)}\nauthor = {json.dumps(author)}\nmodes = [{modes}]\n"
        toml += SETTINGS.read_text()
        waiting = next(at for at, lines in self.blocks.signs.items() if lines[0] == "[waiting]")
        files = java.world(self.blocks, plan.name, waiting, toml)
        files["CREDITS.txt"] = self.credits(name, commit).encode()
        return files

    def draw(self, folder, name):
        folder.mkdir(parents=True, exist_ok=True)
        arena = Blocks()
        arena.cells = {at: cell for at, cell in self.cells.items() if at not in self.platform}
        level = min(at[1] for at in self.spawn_of.values())
        render.top(arena, folder / f"{name}-top.png", 256, 4, level)
        render.slant(arena, folder / f"{name}-slant.png", scale=4)
        x0, y0, z0 = next(iter(self.spawn_of.values()))

        def near(x, y, z):
            return abs(x - x0) < 22 and abs(z - z0) < 22

        render.slant(arena, folder / f"{name}-base.png", near, 8)
        render.slant(arena, folder / f"{name}-inside.png",
                     lambda x, y, z: near(x, y, z) and y0 - 4 < y < y0 + 2, 10)
        render.slant(arena, folder / f"{name}-middle.png",
                     lambda x, y, z: abs(x) < 32 and abs(z) < 32, 6)
        whole = Blocks()
        whole.cells = {at: self.cells[at] for at in self.platform if at in self.cells}
        render.slant(whole, folder / f"{name}-waiting.png", scale=8)


def main():
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("source", type=pathlib.Path)
    options.add_argument("names", nargs="*")
    options.add_argument("--commit", required=True)
    options.add_argument("--render", type=pathlib.Path)
    options.add_argument("--world", type=pathlib.Path)
    options.add_argument("--no-bundle", action="store_true")
    args = options.parse_args()
    if not re.fullmatch("[0-9a-f]{40}", args.commit):
        options.error("--commit needs the 40 digits of the commit")
    for name in args.names or MAPS:
        converter = Converter(args.source / name)
        converter.convert()
        files = converter.files(name, args.commit)
        data = java.bundle(files)
        print(f"{name}: {len(converter.plan.teams)} teams, {len(converter.cells)} blocks, "
              f"{len(data) // 1024} KiB")
        for note in converter.notes:
            print(f"  {note}")
        if not args.no_bundle:
            (INCLUDED / f"{name}.bundle").write_bytes(data)
        if args.world:
            for path, contents in files.items():
                target = args.world / name / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(contents)
        if args.render:
            converter.draw(args.render, name)


if __name__ == "__main__":
    main()
