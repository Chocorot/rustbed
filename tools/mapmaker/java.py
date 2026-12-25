"""Saves blocks as a Java Edition 1.20.1 world, and a world as a bundle."""

import gzip
import io
import struct
import zlib

DATA_VERSION = 3465  # 1.20.1


class Byte(int):
    pass


class Short(int):
    pass


class Long(int):
    pass


class Float(float):
    pass


class Longs(list):
    pass


class Ints(list):
    pass


def _kind(value):
    for kind, number in ((Byte, 1), (Short, 2), (Long, 4), (bool, 1), (int, 3),
                         (Float, 5), (float, 6), (str, 8), (Longs, 12), (Ints, 11),
                         (list, 9), (dict, 10)):
        if isinstance(value, kind):
            return number
    raise TypeError(value)


def _string(out, text):
    data = text.encode()
    out.write(struct.pack(">H", len(data)) + data)


def _payload(out, value):
    kind = _kind(value)
    if kind == 1:
        out.write(struct.pack(">b", value))
    elif kind == 2:
        out.write(struct.pack(">h", value))
    elif kind == 3:
        out.write(struct.pack(">i", value))
    elif kind == 4:
        out.write(struct.pack(">q", value))
    elif kind == 5:
        out.write(struct.pack(">f", value))
    elif kind == 6:
        out.write(struct.pack(">d", value))
    elif kind == 8:
        _string(out, value)
    elif kind == 9:
        inner = _kind(value[0]) if value else 0
        out.write(struct.pack(">bi", inner, len(value)))
        for item in value:
            _payload(out, item)
    elif kind == 10:
        for key, item in value.items():
            out.write(struct.pack(">b", _kind(item)))
            _string(out, key)
            _payload(out, item)
        out.write(b"\0")
    else:
        code = "q" if kind == 12 else "i"
        out.write(struct.pack(f">i{len(value)}{code}", len(value), *value))


def nbt(root):
    out = io.BytesIO()
    out.write(b"\x0a\0\0")
    _payload(out, root)
    return out.getvalue()


def _signed(word):
    return word - (1 << 64) if word >= 1 << 63 else word


def _section(y, cells):
    """`cells` maps an index in the section to (name, properties)."""
    air = ("minecraft:air", ())
    palette = {air: 0}
    indices = [0] * 4096
    for index, (name, props) in cells.items():
        key = (f"minecraft:{name}", tuple(sorted(props.items())))
        indices[index] = palette.setdefault(key, len(palette))
    entries = []
    for name, props in palette:
        entry = {"Name": name}
        if props:
            entry["Properties"] = dict(props)
        entries.append(entry)
    states = {"palette": entries}
    if len(entries) > 1:
        bits = max(4, (len(entries) - 1).bit_length())
        per_word = 64 // bits
        words = []
        for start in range(0, 4096, per_word):
            word = 0
            for offset, index in enumerate(indices[start:start + per_word]):
                word |= index << (offset * bits)
            words.append(_signed(word))
        states["data"] = Longs(words)
    return {
        "Y": Byte(y),
        "block_states": states,
        "biomes": {"palette": ["minecraft:plains"]},
    }


def _sign(x, y, z, lines):
    def side(words):
        messages = [_json_text(word) for word in words]
        return {"messages": messages, "color": "black", "has_glowing_text": Byte(0)}

    return {
        "id": "minecraft:sign", "x": x, "y": y, "z": z, "keepPacked": Byte(0),
        "is_waxed": Byte(0), "front_text": side(lines),
        "back_text": side(["", "", "", ""]),
    }


def _json_text(text):
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    return f'{{"text":"{escaped}"}}'


def chunks(blocks):
    """The chunk NBT of every chunk with blocks."""
    columns = {}
    implied = {}
    for (x, y, z), state in sorted(blocks.cells.items()):
        name = state[0]
        kind = "bed" if name.endswith("_bed") else name
        if kind in ("bed", "chest", "ender_chest", "furnace", "enchanting_table"):
            implied.setdefault((x >> 4, z >> 4), []).append((x, y, z, kind))
        sections = columns.setdefault((x >> 4, z >> 4), {})
        index = (y & 15) << 8 | (z & 15) << 4 | (x & 15)
        sections.setdefault(y >> 4, {})[index] = state
    for (cx, cz), sections in sorted(columns.items()):
        entities = []
        for (x, y, z), lines in sorted(blocks.signs.items()):
            if (x >> 4, z >> 4) == (cx, cz):
                entities.append(_sign(x, y, z, lines))
        # Without these an opened world shows no beds or chests.
        for x, y, z, name in implied.get((cx, cz), []):
            if (x, y, z) not in blocks.entities:
                entities.append({"id": f"minecraft:{name}", "x": x, "y": y, "z": z,
                                 "keepPacked": Byte(0)})
        for (x, y, z), data in sorted(blocks.entities.items()):
            if (x >> 4, z >> 4) == (cx, cz):
                entities.append({**data, "x": x, "y": y, "z": z})
        yield (cx, cz), {
            "DataVersion": DATA_VERSION,
            "xPos": cx, "zPos": cz, "yPos": -4,
            "Status": "minecraft:full",
            "LastUpdate": Long(0), "InhabitedTime": Long(0),
            "isLightOn": Byte(0),
            "sections": [_section(y, cells) for y, cells in sorted(sections.items())],
            "block_entities": entities,
            "Heightmaps": {},
            "structures": {"References": {}, "starts": {}},
        }


def _regions(blocks):
    regions = {}
    for (cx, cz), data in chunks(blocks):
        regions.setdefault((cx >> 5, cz >> 5), {})[(cx & 31) + (cz & 31) * 32] = data
    for (rx, rz), found in sorted(regions.items()):
        locations = bytearray(4096)
        body = bytearray()
        sector = 2
        for index, data in sorted(found.items()):
            packed = zlib.compress(nbt(data), 9)
            entry = struct.pack(">IB", len(packed) + 1, 2) + packed
            count = -(-len(entry) // 4096)
            body += entry + bytes(count * 4096 - len(entry))
            struct.pack_into(">I", locations, index * 4, sector << 8 | count)
            sector += count
        yield f"region/r.{rx}.{rz}.mca", bytes(locations) + bytes(4096) + bytes(body)


def _level(name, spawn):
    def noise_dimension(kind, settings, source):
        return {"type": kind, "generator": {
            "type": "minecraft:noise", "settings": settings, "biome_source": source}}

    overworld = {"type": "minecraft:overworld", "generator": {
        "type": "minecraft:flat", "settings": {
            "biome": "minecraft:the_void", "features": Byte(0), "lakes": Byte(0),
            "layers": [{"block": "minecraft:air", "height": 1}],
            "structure_overrides": []}}}
    rules = ("doDaylightCycle", "doMobSpawning", "doWeatherCycle", "doFireTick",
             "doTileDrops", "mobGriefing", "announceAdvancements")
    game_rules = {rule: "false" for rule in rules}
    game_rules["randomTickSpeed"] = "0"
    return {"Data": {
        "DataVersion": DATA_VERSION, "version": 19133,
        "Version": {"Id": DATA_VERSION, "Name": "1.20.1", "Series": "main",
                    "Snapshot": Byte(0)},
        "LevelName": name, "GameType": 1, "allowCommands": Byte(1),
        "Difficulty": Byte(0), "hardcore": Byte(0), "initialized": Byte(1),
        "SpawnX": spawn[0], "SpawnY": spawn[1], "SpawnZ": spawn[2],
        "Time": Long(0), "DayTime": Long(6000), "LastPlayed": Long(0),
        "raining": Byte(0), "thundering": Byte(0), "GameRules": game_rules,
        "WorldGenSettings": {
            "seed": Long(0), "generate_features": Byte(0), "bonus_chest": Byte(0),
            "dimensions": {
                "minecraft:overworld": overworld,
                "minecraft:the_nether": noise_dimension(
                    "minecraft:the_nether", "minecraft:nether",
                    {"type": "minecraft:multi_noise", "preset": "minecraft:nether"}),
                "minecraft:the_end": noise_dimension(
                    "minecraft:the_end", "minecraft:end",
                    {"type": "minecraft:the_end"}),
            },
        },
    }}


def world(blocks, title, spawn, toml):
    """The files of a world folder, by path."""
    files = dict(_regions(blocks))
    files["level.dat"] = gzip.compress(nbt(_level(title, spawn)), 9, mtime=0)
    files["map.toml"] = toml.encode()
    return files


def bundle(files):
    out = bytearray()
    for name, data in sorted(files.items()):
        out += struct.pack(">H", len(name)) + name.encode()
        out += struct.pack(">I", len(data)) + data
    return gzip.compress(bytes(out), 9, mtime=0)
