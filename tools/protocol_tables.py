#!/usr/bin/env python3
"""Builds src/net/versions/tables.rs and its registry data.

Usage: tools/protocol_tables.py MINECRAFT_DATA PICOLIMBO REPORTS

MINECRAFT_DATA  checkout of PrismarineJS/minecraft-data
PICOLIMBO       checkout of Quozul/PicoLimbo
REPORTS         directory with one official report folder per release that
                minecraft-data does not cover, such as REPORTS/26.4.1/packets.json

See src/net/versions/data/README.md for the revisions in use, and the main
README.md for how to add a release.
"""

import json
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent / "src/net/versions"

# protocol, releases, minecraft-data name, PicoLimbo folder, official report folder
VERSIONS = [
    (107, ["1.9"], "1.9", None, None),
    (108, ["1.9.1"], "1.9.1-pre2", None, None),
    (109, ["1.9.2"], "1.9.2", None, None),
    (110, ["1.9.3", "1.9.4"], "1.9.4", None, None),
    (210, ["1.10", "1.10.1", "1.10.2"], "1.10", None, None),
    (315, ["1.11"], "1.11", None, None),
    (316, ["1.11.1", "1.11.2"], "1.11.2", None, None),
    (335, ["1.12"], "1.12", None, None),
    (338, ["1.12.1"], "1.12.1", None, None),
    (340, ["1.12.2"], "1.12.2", None, None),
    (393, ["1.13"], "1.13", "V1_13", None),
    (401, ["1.13.1"], "1.13.1", "V1_13_1", None),
    (404, ["1.13.2"], "1.13.2", "V1_13_2", None),
    (477, ["1.14"], "1.14", "V1_14", None),
    (480, ["1.14.1"], "1.14.1", "V1_14_1", None),
    (485, ["1.14.2"], "1.14.3", "V1_14_2", None),
    (490, ["1.14.3"], "1.14.3", "V1_14_3", None),
    (498, ["1.14.4"], "1.14.4", "V1_14_4", None),
    (573, ["1.15"], "1.15", "V1_15", None),
    (575, ["1.15.1"], "1.15.1", "V1_15_1", None),
    (578, ["1.15.2"], "1.15.2", "V1_15_2", None),
    (735, ["1.16"], "1.16", "V1_16", None),
    (736, ["1.16.1"], "1.16.1", "V1_16_1", None),
    (751, ["1.16.2"], "1.16.2", "V1_16_2", None),
    (753, ["1.16.3"], "1.16.3", "V1_16_3", None),
    (754, ["1.16.4", "1.16.5"], "1.16.4", "V1_16_4", None),
    (755, ["1.17"], "1.17", "V1_17", None),
    (756, ["1.17.1"], "1.17.1", "V1_17_1", None),
    (757, ["1.18", "1.18.1"], "1.18", "V1_18", None),
    (758, ["1.18.2"], "1.18.2", "V1_18_2", None),
    (759, ["1.19"], "1.19", "V1_19", None),
    (760, ["1.19.1", "1.19.2"], "1.19.2", "V1_19_1", None),
    (761, ["1.19.3"], "1.19.3", "V1_19_3", None),
    (762, ["1.19.4"], "1.19.4", "V1_19_4", None),
    (764, ["1.20.2"], "1.20.2", "V1_20_2", None),
    (765, ["1.20.3", "1.20.4"], "1.20.3", "V1_20_3", None),
    (766, ["1.20.5", "1.20.6"], "1.20.5", "V1_20_5", None),
    (767, ["1.21", "1.21.1"], "1.21.1", "V1_21", None),
    (768, ["1.21.2", "1.21.3"], "1.21.3", "V1_21_2", None),
    (769, ["1.21.4"], "1.21.4", "V1_21_4", None),
    (770, ["1.21.5"], "1.21.5", "V1_21_5", None),
    (771, ["1.21.6"], "1.21.6", "V1_21_6", None),
    (772, ["1.21.7", "1.21.8"], "1.21.8", "V1_21_7", None),
    (773, ["1.21.9", "1.21.10"], "1.21.9", "V1_21_9", None),
    (774, ["1.21.11"], "1.21.11", "V1_21_11", None),
    (775, ["26.1", "26.1.1", "26.1.2"], "26.1", "V26_1", "26.1"),
    (776, ["26.2"], None, "V26_2", "26.2"),
    (777, ["26.3"], None, "V26_3", "26.3"),
    (778, ["26.4"], None, "V26_4", "26.4"),
    (779, ["26.4.1"], None, "V26_4_1", "26.4.1"),
]

# Both sources give 1.13.1 the block and item IDs of 1.13. The official server's
# reports show those of 1.13.2.
SAME_NUMBERS = {401: 404}

# PicoLimbo reuses registry data between releases that do not differ.
REGISTRIES = {
    735: "V1_16", 736: "V1_16",
    751: "V1_16_2", 753: "V1_16_2", 754: "V1_16_2",
    755: "V1_17", 756: "V1_17", 757: "V1_18", 758: "V1_18_2",
    759: "V1_19", 760: "V1_19", 761: "V1_19", 762: "V1_19_4",
    764: "V1_20_2", 765: "V1_20_2", 766: "V1_20_5", 767: "V1_21",
    768: "V1_21_2", 769: "V1_21_4", 770: "V1_21_5", 771: "V1_21_6",
    772: "V1_21_6", 773: "V1_21_6", 774: "V1_21_11", 775: "V26_1",
    776: "V26_2", 777: "V26_3", 778: "V26_4", 779: "V26_4",
}

# Rust name, state, minecraft-data names, official names
CLIENTBOUND = [
    ("Login", "play", "login", "login"),
    ("Respawn", "play", "respawn", "respawn"),
    ("Position", "play", "position", "player_position"),
    ("GameEvent", "play", "game_state_change", "game_event"),
    ("Chat", "play", "chat", ""),
    ("SystemChat", "play", "system_chat", "system_chat"),
    ("ActionBar", "play", "action_bar", "set_action_bar_text"),
    ("Disconnect", "play", "kick_disconnect", "disconnect"),
    ("KeepAlive", "play", "keep_alive", "keep_alive"),
    ("SpawnPosition", "play", "spawn_position", "set_default_spawn_position"),
    ("Health", "play", "update_health", "set_health"),
    ("Abilities", "play", "abilities", "player_abilities"),
    ("HeldSlot", "play", "held_item_slot", "set_held_slot"),
    ("Chunk", "play", "map_chunk", "level_chunk_with_light"),
    ("UnloadChunk", "play", "unload_chunk", "forget_level_chunk"),
    ("Light", "play", "update_light", "light_update"),
    ("Acknowledge", "play", "acknowledge_player_digging", "block_changed_ack"),
    ("Attributes", "play", "entity_update_attributes", "update_attributes"),
    ("Block", "play", "block_change", "block_update"),
    ("Blocks", "play", "multi_block_change", "section_blocks_update"),
    ("WindowItems", "play", "window_items", "container_set_content"),
    ("SetSlot", "play", "set_slot", "container_set_slot"),
    ("SetCursor", "play", "set_cursor_item", "set_cursor_item"),
    ("OpenWindow", "play", "open_window", "open_screen"),
    ("CloseWindow", "play", "close_window", "container_close"),
    ("Transaction", "play", "transaction", ""),
    ("Objective", "play", "scoreboard_objective", "set_objective"),
    ("DisplayObjective", "play", "scoreboard_display_objective", "set_display_objective"),
    ("Score", "play", "scoreboard_score", "set_score"),
    ("ResetScore", "play", "reset_score", "reset_score"),
    ("SpawnEntity", "play", "spawn_entity", "add_entity"),
    ("SpawnMob", "play", "spawn_entity_living", ""),
    ("SpawnPlayer", "play", "named_entity_spawn", ""),
    ("Metadata", "play", "entity_metadata", "set_entity_data"),
    ("Equipment", "play", "entity_equipment", "set_equipment"),
    ("Move", "play", "rel_entity_move", "move_entity_pos"),
    ("MoveLook", "play", "entity_move_look", "move_entity_pos_rot"),
    ("Look", "play", "entity_look", "move_entity_rot"),
    ("Teleport", "play", "entity_teleport", "teleport_entity"),
    ("PositionSync", "play", "sync_entity_position", "entity_position_sync"),
    ("HeadYaw", "play", "entity_head_rotation", "rotate_head"),
    ("Velocity", "play", "entity_velocity", "set_entity_motion"),
    ("Animation", "play", "animation", "animate"),
    ("Swing", "play", "", "swing_animation"),
    ("Status", "play", "entity_status", "entity_event"),
    ("Damage", "play", "damage_event", "damage_event"),
    ("Destroy", "play", "entity_destroy destroy_entity", "remove_entities"),
    ("PlayerInfo", "play", "player_info", "player_info_update"),
    ("PlayerRemove", "play", "player_remove", "player_info_remove"),
    ("Commands", "play", "declare_commands", "commands"),
    ("Suggestions", "play", "tab_complete", "command_suggestions"),
    ("ViewPosition", "play", "update_view_position", "set_chunk_cache_center"),
    ("ViewDistance", "play", "update_view_distance", "set_chunk_cache_radius"),
    ("SimulationDistance", "play", "simulation_distance", "set_simulation_distance"),
    ("Tags", "play", "tags", "update_tags"),
    # Until 1.19.2 only the first of these two takes the name of a sound.
    ("Sound", "play", "named_sound_effect sound_effect", "sound"),
    ("Collect", "play", "collect", "take_item_entity"),
    ("WorldEvent", "play", "world_event", "level_event"),
    ("ConfigRegistry", "configuration", "registry_data", "registry_data"),
    ("ConfigFeatures", "configuration", "feature_flags", "update_enabled_features"),
    ("ConfigTags", "configuration", "tags", "update_tags"),
    ("ConfigFinish", "configuration", "finish_configuration", "finish_configuration"),
    ("ConfigPacks", "configuration", "select_known_packs", "select_known_packs"),
]

SERVERBOUND = [
    ("KeepAlive", "play", "keep_alive", "keep_alive"),
    ("ConfirmTeleport", "play", "teleport_confirm", "accept_teleportation"),
    ("Spectate", "play", "spectate", "teleport_to_entity"),
    ("Chat", "play", "chat", ""),
    ("ChatCommand", "play", "chat_command", "chat_command"),
    ("SignedChatCommand", "play", "chat_command_signed", "chat_command_signed"),
    ("UseEntity", "play", "use_entity", "interact"),
    ("Attack", "play", "attack", "attack"),
    ("Ground", "play", "flying", "move_player_status_only"),
    ("Position", "play", "position", "move_player_pos"),
    ("Look", "play", "look", "move_player_rot"),
    ("PositionLook", "play", "position_look", "move_player_pos_rot"),
    ("Dig", "play", "block_dig", "player_action"),
    ("Place", "play", "block_place", "use_item_on"),
    ("UseItem", "play", "use_item", "use_item"),
    ("HeldSlot", "play", "held_item_slot", "set_carried_item"),
    ("Swing", "play", "arm_animation", "swing punch"),
    ("Command", "play", "entity_action", "player_command"),
    ("Input", "play", "player_input", "player_input"),
    ("CloseWindow", "play", "close_window", "container_close"),
    ("Click", "play", "window_click", "container_click"),
    ("Settings", "play", "settings", "client_information"),
    ("Abilities", "play", "abilities", "player_abilities"),
    ("Suggest", "play", "tab_complete", "command_suggestion"),
    ("ConfigSettings", "configuration", "settings", "client_information"),
    ("ConfigFinish", "configuration", "finish_configuration", "finish_configuration"),
    ("ConfigPacks", "configuration", "select_known_packs", "select_known_packs"),
]

WOOL = ["red", "blue", "lime", "yellow", "cyan", "white", "pink", "gray"]
BLOCKS = [
    "air", "smooth_stone", "cobblestone", "oak_planks",
    *(f"{color}_wool" for color in WOOL),
    "gold_block", "obsidian", "diamond_block", "stone_bricks", "emerald_block",
    "terracotta", "stone", "red_bed",
]
ITEMS = [
    *(f"{color}_wool" for color in WOOL),
    "oak_planks", "obsidian", "furnace", "iron_sword", "wooden_sword",
    "wooden_pickaxe", "stone_sword", "diamond_pickaxe", "diamond", "iron_ingot",
    "gold_ingot", "shears", "emerald", "terracotta", "shield",
]
ENTITIES = ["player", "villager", "item"]
BED_FACINGS = ["north", "south", "west", "east"]

# The bed block entity: hanging signs moved it in 1.19.3, creaking hearts in
# 1.21.2, and 26.2 draws beds as ordinary blocks.
BED_ENTITY = [(757, 23), (761, 24), (768, 25), (776, -1)]


def tag(name):
    return f"minecraft:{name}"


def load(path):
    with open(path, encoding="utf-8") as file:
        return json.load(file)


class Nbt:
    """Reads and writes the unnamed binary NBT used by PicoLimbo."""

    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, kind):
        size = struct.calcsize(">" + kind)
        (value,) = struct.unpack_from(">" + kind, self.data, self.at)
        self.at += size
        return value

    def text(self):
        size = self.take("H")
        self.at += size
        return self.data[self.at - size:self.at].decode("utf-8", "surrogatepass")

    def value(self, kind):
        """Values are (kind, value) pairs, so that writing them is lossless."""
        if kind in (1, 2, 3, 4, 5, 6):
            return kind, self.take(" bhiqfd"[kind])
        if kind == 8:
            return kind, self.text()
        if kind == 9:
            inner, size = self.take("b"), self.take("i")
            return kind, (inner, [self.value(inner) for _ in range(size)])
        if kind == 10:
            fields = {}
            while inner := self.take("b"):
                name = self.text()
                fields[name] = self.value(inner)
            return kind, fields
        width = {7: "b", 11: "i", 12: "q"}[kind]
        return kind, [self.take(width) for _ in range(self.take("i"))]

    @classmethod
    def read(cls, data):
        reader = cls(data)
        root = reader.value(reader.take("b"))
        assert reader.at == len(data), "trailing NBT data"
        return root

    @staticmethod
    def write(pair, out):
        kind, value = pair
        if kind in (1, 2, 3, 4, 5, 6):
            out += struct.pack(">" + " bhiqfd"[kind], value)
        elif kind == 8:
            encoded = value.encode("utf-8")
            out += struct.pack(">H", len(encoded)) + encoded
        elif kind == 9:
            out += struct.pack(">bi", value[0], len(value[1]))
            for entry in value[1]:
                Nbt.write(entry, out)
        elif kind == 10:
            for name, entry in value.items():
                encoded = name.encode("utf-8")
                out += struct.pack(">bH", entry[0], len(encoded)) + encoded
                Nbt.write(entry, out)
            out.append(0)
        else:
            width = {7: "b", 11: "i", 12: "q"}[kind]
            out += struct.pack(f">i{len(value)}{width}", len(value), *value)


KINDS = {"byte": 1, "short": 2, "int": 3, "long": 4, "float": 5, "double": 6, "string": 8}


def from_json(node):
    """minecraft-data's typed JSON to (kind, value) pairs."""
    kind, value = node["type"], node["value"]
    if kind == "compound":
        return 10, {name: from_json(entry) for name, entry in value.items()}
    if kind == "list":
        inner = value["type"]
        wrapped = [from_json({"type": inner, "value": entry}) for entry in value["value"]]
        return 9, (wrapped[0][0] if wrapped else 0, wrapped)
    return KINDS[kind], value


class Sources:
    def __init__(self, minecraft_data, picolimbo, reports):
        self.data = Path(minecraft_data) / "data"
        self.paths = load(self.data / "dataPaths.json")["pc"]
        self.pico = Path(picolimbo) / "data_generator/data"
        self.reports = Path(reports)

    def community(self, name, file):
        return load(self.data / self.paths[name][file] / f"{file}.json")

    def report(self, folder, pico, file):
        for path in (self.reports / str(folder) / file, self.pico / str(pico) / file):
            if path.exists():
                return load(path)
        return None


def mapping(node, wanted):
    """Finds an ID in the protocol description, wherever the enum is declared."""
    if isinstance(node, dict):
        if isinstance(node.get("mappings"), dict):
            for key, value in node["mappings"].items():
                if value in wanted:
                    return int(key, 0)
        node = list(node.values())
    if isinstance(node, list):
        for entry in node:
            found = mapping(entry, wanted)
            if found is not None:
                return found
    return None


def packets(sources, version, table, side):
    _, _, community, _, report = version
    found = []
    official = sources.report(report, None, "packets.json") if report else None
    protocol = None if official else sources.community(community, "protocol")
    for _, state, names, official_names in table:
        packet = None
        if official:
            for name in official_names.split():
                entry = official.get(state, {}).get(side, {}).get(tag(name))
                packet = entry["protocol_id"] if entry else packet
        else:
            direction = {"clientbound": "toClient", "serverbound": "toServer"}[side]
            types = protocol.get(state, {}).get(direction, {}).get("types", {})
            if "packet" in types:
                ids = types["packet"][1][0]["type"][1]["mappings"]
                known = {value: int(key, 16) for key, value in ids.items()}
                packet = next((known[name] for name in names.split() if name in known), None)
        found.append(-1 if packet is None else packet)
    return found


def blocks(sources, version):
    protocol, _, _, pico, report = version
    if protocol < 393:
        return [], [], []
    data = sources.report(report, pico, "blocks.json")
    default = lambda block: next(s["id"] for s in block["states"] if s.get("default"))
    # State IDs are handed out in registry order.
    order = sorted(data, key=lambda name: data[name]["states"][0]["id"])
    if registries := sources.report(report, pico, "registries.json"):
        for name, entry in registries.get("minecraft:block", {}).get("entries", {}).items():
            assert order[entry["protocol_id"]] == name, f"{protocol}: block order"
    states = [default(data[tag(name)]) for name in BLOCKS]
    beds = []
    for facing in BED_FACINGS:
        for part in ("head", "foot"):
            wanted = {"facing": facing, "occupied": "false", "part": part}
            beds += [s["id"] for s in data["minecraft:red_bed"]["states"] if s["properties"] == wanted]
    assert len(beds) == 8, f"{protocol}: bed states"
    return states, beds, [order.index(tag(name)) for name in BLOCKS]


def registry(sources, version, name, file, wanted):
    protocol, _, community, pico, report = version
    found = {}
    if official := sources.report(report, pico, "registries.json"):
        if entries := official.get(tag(name), {}).get("entries"):
            found["report"] = [entries[tag(key)]["protocol_id"] for key in wanted]
    if community:
        ids = {entry["name"]: entry["id"] for entry in sources.community(community, file)}
        if all(key in ids for key in wanted):
            found["community"] = [ids[key] for key in wanted]
    values = list(found.values())
    assert values and all(value == values[0] for value in values), (protocol, name, found)
    return values[0]


def values(sources, version):
    """Component, attribute, command parser and block entity IDs."""
    protocol, _, community, pico, report = version
    found = {"custom_name": -1, "lore": -1, "attack_speed": -1, "string_parser": -1}
    description = sources.community(community, "protocol") if community else None
    official = sources.report(report, pico, "registries.json")

    def find(registry, names):
        ids = []
        if official and tag(registry) in official:
            entries = official[tag(registry)]["entries"]
            ids += [entries[tag(n)]["protocol_id"] for n in names if tag(n) in entries]
        if not ids and description:
            ids += [mapping(description, names)]
        assert ids and ids[0] is not None, (protocol, registry)
        return ids[0]

    if protocol >= 766:
        found["custom_name"] = find("data_component_type", ["custom_name"])
        found["lore"] = find("data_component_type", ["lore"])
        found["attack_speed"] = find("attribute", ["attack_speed", "generic.attack_speed"])
    if protocol >= 759:
        entries = (official or {}).get("minecraft:command_argument_type", {}).get("entries", {})
        parser = entries.get("brigadier:string") or entries.get("minecraft:word")
        found["string_parser"] = parser["protocol_id"] if parser else mapping(description, ["brigadier:string"])
    found["bed_entity"] = next((i for p, i in reversed(BED_ENTITY) if protocol >= p), -1)
    return found


def registry_data(sources, protocol):
    source = REGISTRIES.get(protocol)
    if not source:
        return None
    root = Nbt.read((sources.pico / source / "registries.nbt").read_bytes())
    if protocol == 759:
        # 1.19 looks up the kind of every system message in this registry.
        login = sources.community("1.19", "loginPacket")
        chat = from_json(login["dimensionCodec"]["value"]["minecraft:chat_type"])
        inner, entries = chat[1]["value"][1]
        chat[1]["value"] = 9, (inner, entries[:3])
        root[1]["minecraft:chat_type"] = chat
    suffix = "_chat" if protocol == 759 else ""
    if protocol >= 757:
        # PicoLimbo keeps the world as it was before 1.18. Vanilla, and Skyforge,
        # reach from -64 to 319.
        for _, dimension in root[1]["minecraft:dimension_type"][1]["value"][1][1]:
            element = dimension["element"][1]
            if dimension["name"][1] == "minecraft:overworld":
                for key, value in (("min_y", -64), ("height", 384), ("logical_height", 384)):
                    element[key] = 3, value
        if protocol in (757, 758):
            suffix = "_tall"
    ids = {}
    for name, (_, entry) in root[1].items():
        ids[name] = {e[1]["name"][1]: e[1]["id"][1] for e in entry["value"][1][1]}
    out = bytearray([10])
    Nbt.write(root, out)
    tags = (sources.pico / source / "tags.nbt").read_bytes()
    return source.lower() + suffix, bytes(out), tags, ids


def rust(name, values):
    return f"{name}: &[{', '.join(map(str, values))}],"


def enum(name, members, doc):
    lines = "\n".join(f"    {member}," for member in members)
    return f"/// {doc}\n#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub enum {name} {{\n{lines}\n}}\n"


def main():
    sources = Sources(*sys.argv[1:4])
    data = ROOT / "data"
    for old in data.glob("*.nbt"):
        old.unlink()
    written, rows = {}, []
    for version in VERSIONS:
        protocol, releases = version[:2]
        numbered = next(v for v in VERSIONS if v[0] == SAME_NUMBERS.get(protocol, protocol))
        states, beds, block_ids = blocks(sources, numbered)
        items = registry(sources, numbered, "item", "items", ITEMS) if protocol >= 393 else []
        entities = registry(sources, version, "entity_type", "entities", ENTITIES) if protocol >= 477 else []
        if 393 <= protocol < 477:
            # Players are not in this list of spawnable mobs.
            entities = [-1, *registry(sources, version, "entity_type", "entities", ["villager"]), -1]
        numbers = values(sources, version)
        numbers |= {"plains": 1, "player_attack": -1}
        registries = tags = None
        if bundled := registry_data(sources, protocol):
            name, content, tag_content, ids = bundled
            for suffix, blob in (("registries", content), ("tags", tag_content)):
                # Identical files are stored once.
                file = written.setdefault(blob, f"{name}.{suffix}.nbt")
                (data / file).write_bytes(blob)
                registries, tags = (file, tags) if suffix == "registries" else (registries, file)
            numbers["plains"] = ids.get("minecraft:worldgen/biome", {}).get("minecraft:plains", 1)
            numbers["player_attack"] = ids.get("minecraft:damage_type", {}).get("minecraft:player_attack", -1)
        include = lambda file: f'include_bytes!("data/{file}")' if file else "&[]"
        quoted = ", ".join(f'"{release}"' for release in releases)
        rows.append("\n".join("    " + line for line in [
            "Table {",
            f"    protocol: {protocol}, releases: &[{quoted}],",
            "    " + rust("clientbound", packets(sources, version, CLIENTBOUND, "clientbound")),
            "    " + rust("serverbound", packets(sources, version, SERVERBOUND, "serverbound")),
            "    " + rust("states", states) + " " + rust("beds", beds),
            "    " + rust("blocks", block_ids),
            "    " + rust("items", items) + " " + rust("entities", entities),
            "    " + " ".join(f"{key}: {value}," for key, value in numbers.items()),
            f"    registries: {include(registries)}, tags: {include(tags)},",
            "},",
        ]))
    listing = lambda names: ", ".join(f'"{name}"' for name in names)
    source = "\n".join([
        "// Generated by tools/protocol_tables.py. Do not edit.",
        "",
        "use super::table::Table;",
        "",
        enum("Out", [row[0] for row in CLIENTBOUND], "Packets sent to the client. Indexes `Table::clientbound`."),
        enum("In", [row[0] for row in SERVERBOUND], "Packets sent by the client. Indexes `Table::serverbound`."),
        "#[rustfmt::skip]",
        f"pub const IN: &[In] = &[{', '.join('In::' + row[0] for row in SERVERBOUND)}];",
        "",
        "/// Names of the entries in `Table::states` and `Table::blocks`.",
        "#[rustfmt::skip]",
        f"pub const BLOCKS: &[&str] = &[{listing(BLOCKS)}];",
        "",
        "/// Names of the entries in `Table::items`.",
        "#[rustfmt::skip]",
        f"pub const ITEMS: &[&str] = &[{listing(ITEMS)}];",
        "",
        "#[rustfmt::skip]",
        "pub static TABLES: &[Table] = &[",
        *rows,
        "];",
        "",
    ])
    (ROOT / "tables.rs").write_text(source)


if __name__ == "__main__":
    main()
