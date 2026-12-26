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
import zlib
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
    ("HurtAnimation", "play", "hurt_animation", "hurt_animation"),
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
    # Before 1.17 one packet did all of these.
    ("OldTitle", "play", "title", ""),
    ("Title", "play", "set_title_text", "set_title_text"),
    ("Subtitle", "play", "set_title_subtitle", "set_subtitle_text"),
    ("TitleTimes", "play", "set_title_time", "set_titles_animation"),
    ("ClearTitles", "play", "clear_titles", "clear_titles"),
    ("ListHeader", "play", "playerlist_header", "tab_list"),
    ("Team", "play", "teams scoreboard_team", "set_player_team"),
    ("BossBar", "play", "boss_bar", "boss_event"),
    ("BlockEvent", "play", "block_action", "block_event"),
    ("BlockBreak", "play", "block_break_animation", "block_destruction"),
    ("Particle", "play", "world_particles", "level_particles"),
    ("Effect", "play", "entity_effect", "update_mob_effect"),
    ("RemoveEffect", "play", "remove_entity_effect", "remove_mob_effect"),
    ("Experience", "play", "experience", "set_experience"),
    ("Camera", "play", "camera", "set_camera"),
    ("Passengers", "play", "set_passengers", "set_passengers"),
    ("Cooldown", "play", "set_cooldown", "cooldown"),
    ("Time", "play", "update_time", "set_time"),
    # Lightning, until 1.16.
    ("SpawnGlobal", "play", "spawn_entity_weather", ""),
    ("Payload", "play", "custom_payload", "custom_payload"),
    ("ConfigRegistry", "configuration", "registry_data", "registry_data"),
    ("ConfigFeatures", "configuration", "feature_flags", "update_enabled_features"),
    ("ConfigTags", "configuration", "tags", "update_tags"),
    ("ConfigFinish", "configuration", "finish_configuration", "finish_configuration"),
    ("ConfigPacks", "configuration", "select_known_packs", "select_known_packs"),
    ("ConfigPayload", "configuration", "custom_payload", "custom_payload"),
]

SERVERBOUND = [
    ("KeepAlive", "play", "keep_alive", "keep_alive"),
    ("ConfirmTeleport", "play", "teleport_confirm", "accept_teleportation"),
    ("Spectate", "play", "spectate", "teleport_to_entity"),
    ("Chat", "play", "chat chat_message", "chat"),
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

# The entity kinds Rustbed uses, in the order of `Table::entities`, with the other
# names the sources give them.
ENTITIES = [
    ("player",), ("villager",), ("item",), ("armor_stand",), ("arrow",), ("fireball",),
    ("small_fireball",), ("egg",), ("snowball",), ("ender_pearl",), ("tnt",),
    ("iron_golem", "iron_golem}"), ("silverfish",), ("ender_dragon",), ("firework_rocket",),
    ("lightning_bolt",), ("falling_block",),
]
# The item components Rustbed writes from 1.20.5, in the order of `Table::components`.
COMPONENTS = [
    "custom_name", "lore", "enchantments", "enchantment_glint_override", "dyed_color",
    "potion_contents", "unbreakable", "hide_additional_tooltip", "tooltip_display",
    "attribute_modifiers", "profile",
]
ATTRIBUTES = ["attack_speed", "movement_speed", "max_health", "armor", "mining_efficiency"]

# Particles of 1.20.1 that older releases lack, and the nearest ones they have.
PARTICLE_FALLBACKS = {
    "ambient_entity_effect": ["entity_effect"],
    "block_marker": ["block"], "dust_color_transition": ["dust"], "sonic_boom": ["explosion_emitter"],
    "cherry_leaves": ["happy_villager"], "sculk_soul": ["smoke"], "soul_fire_flame": ["flame"],
    "soul": ["smoke"], "flash": ["firework"], "composter": ["happy_villager"],
    "item_snowball": ["snowflake"], "snowflake": ["item_snowball", "poof"],
    "campfire_cosy_smoke": ["large_smoke"], "campfire_signal_smoke": ["large_smoke"],
    "reverse_portal": ["portal"], "white_ash": ["smoke"], "small_flame": ["flame"],
    "wax_on": ["happy_villager"], "wax_off": ["crit"], "electric_spark": ["crit"],
    "scrape": ["crit"], "glow": ["end_rod", "firework"], "egg_crack": ["happy_villager"],
    "sneeze": ["cloud"], "spit": ["cloud"], "squid_ink": ["large_smoke"],
    "glow_squid_ink": ["squid_ink", "large_smoke"], "falling_dust": ["block"],
    "totem_of_undying": ["happy_villager"], "sweep_attack": ["crit"],
    "damage_indicator": ["crit"], "end_rod": ["firework"], "dragon_breath": ["witch"],
}
# The numbers of particles before 1.13, and the 1.20.1 names they stand for. The
# last five came after 1.8.
OLD_PARTICLES = {
    "poof": 0, "explosion": 1, "explosion_emitter": 2, "firework": 3, "bubble": 4,
    "splash": 5, "fishing": 6, "underwater": 7, "crit": 9, "enchanted_hit": 10, "smoke": 11,
    "large_smoke": 12, "effect": 13, "instant_effect": 14, "entity_effect": 15,
    "ambient_entity_effect": 16, "witch": 17, "dripping_water": 18, "dripping_lava": 19,
    "angry_villager": 20, "happy_villager": 21, "mycelium": 22, "note": 23, "portal": 24,
    "enchant": 25, "flame": 26, "lava": 27, "cloud": 29, "dust": 30, "item_snowball": 31,
    "item_slime": 33, "heart": 34, "item": 36, "block": 37, "rain": 39, "elder_guardian": 41,
    "dragon_breath": 42, "end_rod": 43, "damage_indicator": 44, "sweep_attack": 45,
    "falling_dust": 46,
}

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


def enumeration(node, wanted):
    """All of the enum in the protocol description that has this name."""
    if isinstance(node, dict):
        if isinstance(node.get("mappings"), dict) and wanted in node["mappings"].values():
            return {value: int(key, 0) for key, value in node["mappings"].items()}
        node = list(node.values())
    if isinstance(node, list):
        for entry in node:
            if found := enumeration(entry, wanted):
                return found
    return {}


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


def key(name):
    return name.removeprefix("minecraft:")


# --- Blocks and items ---------------------------------------------------------
# Every block state and item of 1.20.1 is given the nearest thing a release has.
# A list of candidates is tried in turn, and each of them falls back the same way.

COLORS = [
    "light_blue", "light_gray", "white", "orange", "magenta", "yellow", "lime", "pink",
    "gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
]
WOODS = {
    "cherry": "birch", "bamboo": "birch", "mangrove": "acacia", "crimson": "acacia",
    "warped": "dark_oak", "dark_oak": "spruce", "acacia": "jungle", "jungle": "oak",
    "spruce": "oak", "birch": "oak",
}
# The shapes that come in many materials, and the plainest block of each.
SHAPES = {
    "stairs": "cobblestone_stairs", "slab": "cobblestone_slab", "wall": "cobblestone_wall",
    "fence": "oak_fence", "fence_gate": "oak_fence_gate", "door": "oak_door",
    "trapdoor": "oak_trapdoor", "button": "stone_button", "pressure_plate": "stone_pressure_plate",
    "wall_hanging_sign": "oak_wall_sign", "hanging_sign": "oak_sign", "wall_sign": "oak_wall_sign",
    "sign": "oak_sign",
}
# The nearest material for stairs, slabs and walls.
MATERIALS = {
    "stone": "cobblestone", "smooth_stone": "stone", "andesite": "cobblestone",
    "polished_andesite": "stone_brick", "diorite": "quartz", "polished_diorite": "quartz",
    "granite": "brick", "polished_granite": "brick", "mossy_cobblestone": "cobblestone",
    "mossy_stone_brick": "stone_brick", "stone_brick": "cobblestone", "smooth_quartz": "quartz",
    "end_stone_brick": "sandstone", "smooth_sandstone": "sandstone", "cut_sandstone": "sandstone",
    "red_sandstone": "sandstone", "smooth_red_sandstone": "red_sandstone",
    "cut_red_sandstone": "red_sandstone", "prismarine": "stone_brick",
    "prismarine_brick": "prismarine", "dark_prismarine": "prismarine_brick",
    "nether_brick": "brick", "red_nether_brick": "nether_brick", "mud_brick": "brick",
    "purpur": "quartz", "cobbled_deepslate": "cobblestone", "polished_deepslate": "polished_andesite",
    "deepslate_brick": "stone_brick", "deepslate_tile": "stone_brick", "blackstone": "cobblestone",
    "polished_blackstone": "polished_andesite", "polished_blackstone_brick": "stone_brick",
    "bamboo_mosaic": "bamboo", "smooth_stone_": "stone", "cut_copper": "acacia",
    "exposed_cut_copper": "jungle", "weathered_cut_copper": "prismarine_brick",
    "oxidized_cut_copper": "prismarine",
}
# Blocks with no rule, and what may stand in for them.
BLOCK_HAND = """
cave_air air; void_air air; structure_void air; light air; bubble_column water
grass_block dirt; dirt stone; coarse_dirt dirt; rooted_dirt coarse_dirt; podzol dirt
mud brown_terracotta; packed_mud brown_terracotta; muddy_mangrove_roots dirt
dirt_path grass_block; mycelium dirt; moss_block green_wool; moss_carpet green_carpet
smooth_stone stone; deepslate stone; cobbled_deepslate cobblestone; reinforced_deepslate obsidian
polished_deepslate polished_andesite; polished_andesite stone; polished_diorite diorite
polished_granite granite; andesite cobblestone; diorite stone; granite stone
deepslate_bricks stone_bricks; deepslate_tiles stone_bricks
cracked_deepslate_bricks cracked_stone_bricks; cracked_deepslate_tiles cracked_stone_bricks
chiseled_deepslate chiseled_stone_bricks; infested_deepslate infested_stone
tuff andesite; calcite diorite; dripstone_block brown_terracotta; pointed_dripstone air
basalt gray_terracotta; smooth_basalt basalt; polished_basalt basalt
blackstone cobblestone; gilded_blackstone blackstone; polished_blackstone polished_andesite
polished_blackstone_bricks stone_bricks; cracked_polished_blackstone_bricks cracked_stone_bricks
chiseled_polished_blackstone chiseled_stone_bricks; chiseled_nether_bricks nether_bricks
cracked_nether_bricks nether_bricks; red_nether_bricks nether_bricks; mud_bricks bricks
quartz_bricks quartz_block; chiseled_sandstone sandstone; smooth_sandstone sandstone
cut_sandstone sandstone; red_sandstone sandstone; smooth_red_sandstone red_sandstone
cut_red_sandstone red_sandstone; chiseled_red_sandstone red_sandstone
end_stone sandstone; end_stone_bricks end_stone; purpur_block magenta_terracotta
purpur_pillar purpur_block; prismarine cyan_terracotta; prismarine_bricks prismarine
dark_prismarine prismarine_bricks; sea_lantern glowstone; shroomlight glowstone
ochre_froglight sea_lantern; verdant_froglight sea_lantern; pearlescent_froglight sea_lantern
magma_block netherrack; nether_wart_block red_wool; warped_wart_block cyan_wool
crimson_nylium netherrack; warped_nylium netherrack; soul_soil soul_sand
nether_gold_ore nether_quartz_ore; ancient_debris netherrack; netherite_block coal_block
coal_block black_wool; crying_obsidian obsidian; respawn_anchor obsidian
lodestone chiseled_stone_bricks; target hay_block; hay_block yellow_wool
bone_block quartz_pillar; quartz_pillar quartz_block; dried_kelp_block green_wool
amethyst_block purpur_block; budding_amethyst amethyst_block; calibrated_sculk_sensor sculk_sensor stone_brick_slab
sculk black_wool; sculk_catalyst black_wool; sculk_shrieker nether_brick_slab black_wool; sculk_sensor stone_brick_slab cyan_wool
sculk_vein air; copper_ore iron_ore; raw_iron_block iron_block; raw_gold_block gold_block
raw_copper_block orange_terracotta; copper_block orange_terracotta
exposed_copper light_gray_terracotta; weathered_copper cyan_terracotta
oxidized_copper prismarine; cut_copper copper_block; exposed_cut_copper exposed_copper
weathered_cut_copper weathered_copper; oxidized_cut_copper oxidized_copper
lightning_rod end_rod; end_rod cobblestone_wall; honey_block slime_block
slime_block lime_stained_glass; honeycomb_block orange_wool; bee_nest oak_planks
beehive oak_planks; blue_ice packed_ice; packed_ice ice; frosted_ice ice; powder_snow snow_block
tinted_glass black_stained_glass; barrel chest; smoker furnace; blast_furnace furnace
cartography_table crafting_table; fletching_table crafting_table
smithing_table crafting_table; loom crafting_table; composter cauldron; lectern bookshelf
chiseled_bookshelf bookshelf; decorated_pot flower_pot; suspicious_sand sand
suspicious_gravel gravel; grindstone stone_slab; stonecutter stone_slab; bell gold_block
conduit sea_lantern; campfire nether_brick_slab netherrack; soul_campfire campfire; soul_fire fire
soul_torch torch; soul_wall_torch wall_torch; soul_lantern lantern; lantern torch
chain iron_bars; scaffolding ladder; observer dispenser; chain_command_block command_block
repeating_command_block command_block; jigsaw command_block; end_gateway end_portal
azalea oak_leaves; flowering_azalea azalea; azalea_leaves oak_leaves
flowering_azalea_leaves azalea_leaves; mangrove_roots oak_leaves; bamboo sugar_cane
stripped_bamboo_block bamboo_block; bamboo_block oak_log; bamboo_mosaic bamboo_planks
crimson_stem acacia_log; warped_stem dark_oak_log; stripped_crimson_stem stripped_acacia_log
stripped_warped_stem stripped_dark_oak_log; crimson_hyphae acacia_wood
warped_hyphae dark_oak_wood; stripped_crimson_hyphae stripped_acacia_wood
stripped_warped_hyphae stripped_dark_oak_wood; mangrove_propagule oak_sapling
crimson_fungus red_mushroom; warped_fungus brown_mushroom; crimson_roots dead_bush
warped_roots dead_bush; nether_sprouts dead_bush; weeping_vines vine; twisting_vines vine
weeping_vines_plant vine; twisting_vines_plant vine; cave_vines vine; cave_vines_plant vine
glow_lichen vine; hanging_roots dead_bush; spore_blossom air; big_dripleaf lily_pad
small_dripleaf fern; big_dripleaf_stem air; seagrass water; tall_seagrass water; kelp water
kelp_plant water; sweet_berry_bush dead_bush; torchflower dandelion; wither_rose poppy
cornflower dandelion; lily_of_the_valley dandelion; torchflower_crop wheat
pitcher_crop wheat; pitcher_plant sunflower; pink_petals dandelion; frogspawn lily_pad
sniffer_egg turtle_egg; turtle_egg air; sea_pickle air; small_amethyst_bud air
medium_amethyst_bud air; large_amethyst_bud air; amethyst_cluster air
ochre_froglight_ air; honey_cauldron cauldron; water_cauldron cauldron
lava_cauldron cauldron; powder_snow_cauldron cauldron; piglin_head skeleton_skull
piglin_wall_head skeleton_wall_skull; dragon_head skeleton_skull
dragon_wall_head skeleton_wall_skull; torchflower_seeds wheat
pumpkin carved_pumpkin; wither_skeleton_skull skeleton_skull; wither_skeleton_wall_skull skeleton_wall_skull
zombie_head skeleton_skull; zombie_wall_head skeleton_wall_skull; player_head skeleton_skull
player_wall_head skeleton_wall_skull; creeper_head skeleton_skull
creeper_wall_head skeleton_wall_skull; candle torch; chorus_plant purple_wool
chorus_flower purple_wool; structure_block command_block; mushroom_stem brown_mushroom_block
smooth_quartz quartz_block
"""
# The same for items that are no blocks.
ITEM_HAND = """
netherite_sword diamond_sword; netherite_pickaxe diamond_pickaxe; netherite_axe diamond_axe
netherite_shovel diamond_shovel; netherite_hoe diamond_hoe; netherite_helmet diamond_helmet
netherite_chestplate diamond_chestplate; netherite_leggings diamond_leggings
netherite_boots diamond_boots; netherite_ingot iron_ingot; netherite_scrap brick
copper_ingot brick; raw_copper brick; raw_iron iron_ingot; raw_gold gold_ingot
amethyst_shard quartz; echo_shard quartz; disc_fragment_5 quartz; crossbow bow
trident iron_sword; spyglass stick; goat_horn stick; bundle leather; brush feather
elytra leather_chestplate; turtle_helmet chainmail_helmet; scute slime_ball
shield iron_chestplate; totem_of_undying gold_ingot; lingering_potion splash_potion
splash_potion potion; tipped_arrow arrow; spectral_arrow arrow; dragon_breath glass_bottle
honey_bottle potion; honeycomb gold_nugget; sweet_berries apple; glow_berries apple
suspicious_stew mushroom_stew; beetroot_soup mushroom_stew; beetroot carrot
beetroot_seeds wheat_seeds; torchflower_seeds wheat_seeds; pitcher_pod wheat_seeds
chorus_fruit apple; popped_chorus_fruit apple; dried_kelp bread; knowledge_book book
debug_stick stick; recovery_compass compass; end_crystal nether_star
nautilus_shell slime_ball; heart_of_the_sea ender_pearl; phantom_membrane leather
rabbit_hide leather; glow_ink_sac ink_sac; powder_snow_bucket milk_bucket
cod_bucket water_bucket; salmon_bucket water_bucket; pufferfish_bucket water_bucket
tropical_fish_bucket water_bucket; axolotl_bucket water_bucket; tadpole_bucket water_bucket
glow_item_frame item_frame; warped_fungus_on_a_stick carrot_on_a_stick
nether_wart_block red_wool; chest_minecart minecart; ominous_bottle potion
white_dye bone_meal; blue_dye lapis_lazuli; brown_dye cocoa_beans; black_dye ink_sac
leather_horse_armor leather; iron_nugget gold_nugget; shulker_shell slime_ball
small_amethyst_bud quartz; medium_amethyst_bud quartz; large_amethyst_bud quartz
amethyst_cluster quartz; pointed_dripstone flint
"""


def hand_list(text):
    return {pair.split()[0]: pair.split()[1:] for pair in text.replace("\n", ";").split(";") if pair.strip()}


BLOCK_HAND_LIST = hand_list(BLOCK_HAND)
ITEM_HAND_LIST = hand_list(ITEM_HAND)
# Names that 1.13 used, as minecraft-data's list of old numbers still does.
RENAMED = {
    "stone_slab": "smooth_stone_slab", "sign": "oak_sign", "wall_sign": "oak_wall_sign",
    "grass_path": "dirt_path", "cactus_green": "green_dye", "dandelion_yellow": "yellow_dye",
    "rose_red": "red_dye",
}


def color_of(name):
    for color in COLORS:
        if name.startswith(color + "_"):
            return color, name[len(color) + 1:]
    return None, name


def candidates(name, empty):
    """What may stand in for a block or an item that a release lacks, best first."""
    found = list(BLOCK_HAND_LIST.get(name, [])) + ITEM_HAND_LIST.get(name, [])
    if name.startswith("waxed_"):
        found.append(name.removeprefix("waxed_"))
    for ore in ("coal", "iron", "gold", "diamond", "redstone", "lapis", "emerald", "copper"):
        if name == f"deepslate_{ore}_ore":
            found.append(f"{ore}_ore")
    color, kind = color_of(name)
    if color:
        other = {
            "concrete": "terracotta", "concrete_powder": "wool", "glazed_terracotta": "terracotta",
            "terracotta": "wool", "stained_glass": "glass", "stained_glass_pane": "glass_pane",
            "shulker_box": "wool", "carpet": None, "banner": None, "wall_banner": None,
            "candle": None, "candle_cake": None, "bed": None, "wool": None, "dye": None,
        }.get(kind)
        if kind == "candle":
            found.append("torch")
        if other:
            found.append(other if other.startswith("glass") else f"{color}_{other}")
        if kind == "bed":
            found += ["red_bed"]
        if kind in ("banner", "wall_banner"):
            # One block until 1.13, whose color is in the block entity.
            found.append(f"white_{kind}")
    if name == "shulker_box":
        found.append("purple_wool")
    if name == "candle_cake" or kind == "candle_cake":
        found.append("cake")
    stripped = name.removeprefix("stripped_")
    if stripped != name:
        found.append(stripped)
    for suffix, log in (("_wood", "_log"), ("_hyphae", "_stem")):
        if name.endswith(suffix):
            found.append(name.removesuffix(suffix).removeprefix("stripped_") + log)
    for wood, plainer in WOODS.items():
        if name.startswith(wood + "_") or name.startswith("stripped_" + wood + "_"):
            found.append(name.replace(wood, plainer, 1))
            break
    for shape, plain in SHAPES.items():
        if name.endswith("_" + shape):
            material = name[: -len(shape) - 1].removeprefix("waxed_")
            if material in MATERIALS:
                found.append(f"{MATERIALS[material]}_{shape}")
            found.append(plain)
            break
    if name.startswith("potted_"):
        found.append("flower_pot")
    for suffix, plain in (
        ("_spawn_egg", "pig_spawn_egg"), ("_boat", "oak_boat"), ("_raft", "oak_boat"),
        ("_banner_pattern", "paper"), ("_pottery_sherd", "brick"), ("_smithing_template", "paper"),
        ("_coral_fan", "air"), ("_coral_wall_fan", "air"), ("_coral", "air"),
        ("_sapling", "oak_sapling"), ("_leaves", "oak_leaves"),
    ):
        if name.endswith(suffix) and not name.startswith("dead_"):
            found.append(plain)
    if name.startswith("music_disc_"):
        found.append("music_disc_13")
    if name.endswith("_coral_block"):
        coral = {"tube": "blue", "brain": "pink", "bubble": "magenta", "fire": "red", "horn": "yellow"}
        kind = name.removesuffix("_coral_block").removeprefix("dead_")
        found.append("stone" if name.startswith("dead_") else f"{coral[kind]}_wool")
    if "dead_" in name and "coral" in name and not name.endswith("_block"):
        found.append("air")
    if name != "air" and name in empty:
        found.append("air")
    return found


def stand_in(name, known, empty):
    """The nearest of the names that a release knows."""
    queue, seen = [name], {name}
    for current in queue:
        if current in known:
            return current
        for other in candidates(current, empty):
            if other not in seen:
                seen.add(other)
                queue.append(other)
    return None


# How much a property matters when a release cannot show a state exactly.
WEIGHTS = {"facing": 8, "half": 8, "type": 8, "part": 8, "axis": 8, "rotation": 6, "open": 4, "shape": 3}


def closeness(wanted, offered):
    score = 0
    for name, value in offered.items():
        if name in wanted:
            score += WEIGHTS.get(name, 2) * (1 if wanted[name] == value else -1)
        elif value in ("false", "0", "none", "bottom", "lower", "foot", "straight", "single"):
            score += 1
    return score


def properties(text):
    name, _, rest = key(text).partition("[")
    pairs = (pair.split("=") for pair in rest.rstrip("]").split(",") if pair)
    return RENAMED.get(name, name), dict(pairs)


class Blocks:
    """The block states of 1.20.1, which the game speaks, in the order of their IDs."""

    def __init__(self, sources):
        self.sources = sources
        data = sources.report(None, "V1_20", "blocks.json")
        states = sorted(
            (state["id"], key(name), state.get("properties", {}))
            for name, block in data.items() for state in block["states"]
        )
        assert [state[0] for state in states] == list(range(len(states)))
        self.states = [(name, values) for _, name, values in states]
        self.order = list(dict.fromkeys(name for name, _ in self.states))
        community = sources.community("1.20", "blocks")
        self.empty = {b["name"] for b in community if b["boundingBox"] == "empty"}
        legacy = load(sources.data / "pc/common/legacy.json")
        self.legacy = {
            tuple(map(int, number.split(":"))): properties(value)
            for number, value in legacy["blocks"].items()
        }

    def translate(self, offered):
        """For each state the number of the nearest of `offered`, a list of
        (number, properties) for each block name a release has."""
        found, choice, targets = [], {}, {}
        for name, values in self.states:
            if not (target := targets.get(name)):
                target = stand_in(name, offered, self.empty)
                target = targets[name] = target or ("air" if name in self.empty else "stone")
            if target not in choice:
                # Most states exist exactly, which saves comparing them all.
                choice[target] = {}
                for number, offer in offered[target]:
                    choice[target].setdefault(frozenset(offer.items()), number)
            signature = frozenset(values.items())
            if signature not in choice[target]:
                best = max(offered[target], key=lambda entry: closeness(values, entry[1]))
                choice[target][signature] = best[0]
            found.append(choice[target][signature])
        return found

    def numbered(self, community):
        """Block ID and data value, as used until 1.12.2."""
        available = {b["id"] for b in self.sources.community(community, "blocks")} | {0}
        offered = {}
        for (number, data), (name, values) in sorted(self.legacy.items()):
            if number in available:
                offered.setdefault(name, []).append((number << 4 | data, values))
        return self.translate(offered)

    def flattened(self, version):
        """The state IDs of a release, and the registry ID of each 1.20.1 block."""
        protocol, _, _, pico, report = version
        data = self.sources.report(report, pico, "blocks.json")
        offered = {}
        for name, block in data.items():
            # The default comes first, so that it wins between equals.
            entries = sorted(block["states"], key=lambda s: (not s.get("default"), s["id"]))
            offered[RENAMED.get(key(name), key(name)) if protocol < 477 else key(name)] = [
                (s["id"], s.get("properties", {})) for s in entries
            ]
        # State IDs are handed out in registry order.
        order = sorted(data, key=lambda name: data[name]["states"][0]["id"])
        if registries := self.sources.report(report, pico, "registries.json"):
            for name, entry in registries.get("minecraft:block", {}).get("entries", {}).items():
                assert order[entry["protocol_id"]] == name, f"{protocol}: block order"
        numbers = {
            (RENAMED.get(key(n), key(n)) if protocol < 477 else key(n)): i for i, n in enumerate(order)
        }
        registry = [numbers[stand_in(name, numbers, self.empty) or "stone"] for name in self.order]
        return self.translate(offered), registry


class Items:
    """The items of 1.20.1 in the order of their IDs."""

    def __init__(self, sources, blocks):
        self.sources, self.blocks = sources, blocks
        listed = sorted(sources.community("1.20", "items"), key=lambda item: item["id"])
        assert [item["id"] for item in listed] == list(range(len(listed)))
        self.names = [item["name"] for item in listed]
        legacy = load(sources.data / "pc/common/legacy.json")
        self.legacy = {}
        for number, value in legacy["items"].items():
            name = properties(value)[0]
            number = tuple(map(int, number.split(":")))
            self.legacy.setdefault(name, []).append(number)

    def translate(self, offered):
        found = []
        for name in self.names:
            target = stand_in(name, offered, self.blocks.empty)
            # Something always shows: a block as stone, anything else as paper.
            if target is None or (target == "air" and name != "air"):
                target = "stone" if name in self.blocks.order else "paper"
            found.append(offered[target])
        return found

    def numbered(self, community):
        """Item ID and damage, in the high and low half."""
        available = {i["id"] for i in self.sources.community(community, "items")}
        available |= {b["id"] for b in self.sources.community(community, "blocks")}
        offered = {"air": 0}
        for name, numbers in self.legacy.items():
            for number, damage in sorted(numbers):
                if number in available:
                    offered.setdefault(name, number << 16 | damage)
        return self.translate(offered)

    def flattened(self, version):
        offered = entries(self.sources, version, "item", "items")
        if version[0] < 477:
            offered = {RENAMED.get(name, name): number for name, number in offered.items()}
        # minecraft-data leaves air out of some releases' item lists.
        offered.setdefault("air", 0)
        return self.translate(offered)


def pack(states, items, blocks):
    """Three lists of IDs as differences from the one before, which compresses well."""
    out = bytearray()
    for values in (states, items, blocks):
        out += struct.pack("<I", len(values))
        last = 0
        for value in values:
            out += struct.pack("<i", value - last)
            last = value
    return zlib.compress(bytes(out), 9)



def entries(sources, version, name, file):
    """The IDs of a registry by name, from the official reports or minecraft-data."""
    protocol, _, community, pico, report = version
    if official := sources.report(report, pico, "registries.json"):
        if found := official.get(tag(name), {}).get("entries"):
            return {key(entry): value["protocol_id"] for entry, value in found.items()}
    if community and file:
        return {entry["name"]: entry["id"] for entry in sources.community(community, file)}
    return {}


def component_ids(sources, version):
    protocol, _, community, pico, report = version
    if protocol < 766:
        return {}
    if found := entries(sources, version, "data_component_type", None):
        return found
    mapper = sources.community(community, "protocol")["types"]["SlotComponentType"]
    return {name: int(number) for number, name in mapper[1]["mappings"].items()}


def attribute_ids(sources, version):
    protocol, _, community, pico, report = version
    if protocol < 766:
        return [-1] * len(ATTRIBUTES)
    found = entries(sources, version, "attribute", None)
    if not found:
        # Other lists have an "armor" too.
        found = enumeration(sources.community(community, "protocol"), "generic.armor")
    ids = []
    for name in ATTRIBUTES:
        # Until 1.21.1 the names said whose attribute it is.
        numbers = [found.get(prefix + name) for prefix in ("", "generic.", "player.")]
        number = next((number for number in numbers if number is not None), None)
        # 1.21 brought the one for Efficiency.
        ids.append(-1 if number is None and protocol < 767 else number)
    assert None not in ids and -1 not in ids[:4], (protocol, "attribute", ids)
    return ids


def entity_ids(sources, version):
    protocol = version[0]
    if protocol < 393:
        return []
    found = entries(sources, version, "entity_type", "entities")
    ids = [next((found[n] for n in names if n in found), -1) for names in ENTITIES]
    # Players are not in 1.13's list of spawnable mobs.
    assert all(i >= 0 for i in ids[1:]), (protocol, "entity", ids)
    return ids


def particle_ids(sources, version):
    protocol, _, community, pico, report = version
    wanted = [p["name"] for p in sources.community("1.20", "particles")]
    if protocol < 393:
        limit = 41 if protocol < 107 else 45 if protocol < 210 else 46
        known = {name: number for name, number in OLD_PARTICLES.items() if number <= limit}
    else:
        known = entries(sources, version, "particle_type", "particles")

    def find(name, seen):
        if name in known:
            return known[name]
        for other in PARTICLE_FALLBACKS.get(name, []):
            if other not in seen and (found := find(other, seen | {name})) >= 0:
                return found
        return -1

    return [find(name, set()) for name in wanted]


def enchantment_ids(sources, version):
    """Only 1.20.5 and 1.20.6 have enchantments built in. Later releases learn them
    from a registry that Rustbed does not send, so it lists them in the lore."""
    if version[0] != 766:
        return []
    old = sorted(sources.community("1.20", "enchantments"), key=lambda e: e["id"])
    found = {e["name"]: e["id"] for e in sources.community(version[2], "enchantments")}
    renamed = {"sweeping": "sweeping_edge"}
    return [found[renamed.get(e["name"], e["name"])] for e in old]


def check_registry_order(sources, version):
    """The code takes effect and potion IDs from 1.20.5 to be those of 1.20.1 less one."""
    protocol = version[0]
    if protocol < 766:
        return
    for name in ("mob_effect", "potion"):
        found = entries(sources, version, name, None)
        if not found:
            continue
        old = sources.report(None, "V1_20", "registries.json")[tag(name)]["entries"]
        for entry, value in old.items():
            if key(entry) != "empty":
                expected = value["protocol_id"] - 1
                assert found[key(entry)] == expected, (protocol, name, entry)


def values(sources, version):
    """The command parser and block entity IDs."""
    protocol, _, community, pico, report = version
    found = {"string_parser": -1}
    if protocol >= 759:
        official = sources.report(report, pico, "registries.json")
        known = (official or {}).get("minecraft:command_argument_type", {}).get("entries", {})
        parser = known.get("brigadier:string") or known.get("minecraft:word")
        description = sources.community(community, "protocol") if community else None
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
        # PicoLimbo keeps the world as it was before 1.18. Vanilla, and Rustbed,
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
    for old in [*data.glob("*.nbt"), *data.glob("*.ids")]:
        old.unlink()
    written, rows = {}, []

    def store(name, blob):
        # Identical files are stored once.
        file = written.setdefault(blob, name)
        (data / file).write_bytes(blob)
        return file

    blocks = Blocks(sources)
    items = Items(sources, blocks)
    legacy = store("v1_8.ids", pack(blocks.numbered("1.8"), items.numbered("1.8"), []))
    for version in VERSIONS:
        protocol, releases, community = version[:3]
        numbered = next(v for v in VERSIONS if v[0] == SAME_NUMBERS.get(protocol, protocol))
        if protocol < 393:
            lists = blocks.numbered(community), items.numbered(community), []
        else:
            states, registry_ids = blocks.flattened(numbered)
            lists = states, items.flattened(numbered), registry_ids
        ids = store(f"v{releases[0].replace('.', '_')}.ids", pack(*lists))
        check_registry_order(sources, version)
        numbers = values(sources, version)
        numbers |= {"plains": 1, "player_attack": -1, "overworld_clock": -1}
        registries = tags = None
        entry_ids = {}
        if bundled := registry_data(sources, protocol):
            name, content, tag_content, entry_ids = bundled
            registries = store(f"{name}.registries.nbt", content)
            tags = store(f"{name}.tags.nbt", tag_content)
            numbers["plains"] = entry_ids.get("minecraft:worldgen/biome", {}).get("minecraft:plains", 1)
            numbers["player_attack"] = entry_ids.get("minecraft:damage_type", {}).get("minecraft:player_attack", -1)
            numbers["overworld_clock"] = entry_ids.get("minecraft:world_clock", {}).get("minecraft:overworld", -1)
        components = component_ids(sources, version)
        include = lambda file: f'include_bytes!("data/{file}")' if file else "&[]"
        quoted = ", ".join(f'"{release}"' for release in releases)
        rows.append("\n".join("    " + line for line in [
            "Table {",
            f"    protocol: {protocol}, releases: &[{quoted}],",
            "    " + rust("clientbound", packets(sources, version, CLIENTBOUND, "clientbound")),
            "    " + rust("serverbound", packets(sources, version, SERVERBOUND, "serverbound")),
            f"    ids: Ids::new(include_bytes!(\"data/{ids}\")),",
            "    " + rust("entities", entity_ids(sources, version)),
            "    " + rust("particles", particle_ids(sources, version)),
            "    " + rust("components", [components.get(n, -1) for n in COMPONENTS] if components else []),
            "    " + rust("attributes", attribute_ids(sources, version)),
            "    " + rust("enchantments", enchantment_ids(sources, version)),
            "    " + " ".join(f"{name}: {value}," for name, value in numbers.items()),
            f"    registries: {include(registries)}, tags: {include(tags)},",
            "},",
        ]))
    particle_names = [p["name"] for p in sources.community("1.20", "particles")]
    source = "\n".join([
        "// Generated by tools/protocol_tables.py. Do not edit.",
        "",
        "use super::table::{Ids, Table};",
        "",
        enum("Out", [row[0] for row in CLIENTBOUND], "Packets sent to the client. Indexes `Table::clientbound`."),
        enum("In", [row[0] for row in SERVERBOUND], "Packets sent by the client. Indexes `Table::serverbound`."),
        "#[rustfmt::skip]",
        f"pub const IN: &[In] = &[{', '.join('In::' + row[0] for row in SERVERBOUND)}];",
        "",
        "/// The particles of 1.20.1 in the order of their IDs.",
        "#[rustfmt::skip]",
        f"pub const PARTICLES: &[&str] = &[{', '.join(chr(34) + n + chr(34) for n in particle_names)}];",
        "",
        "#[rustfmt::skip]",
        f"pub static TABLES: [Table; {len(rows)}] = [",
        *rows,
        "];",
        "",
    ])
    (ROOT / "tables.rs").write_text(source)


if __name__ == "__main__":
    main()
