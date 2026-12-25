// Packet IDs from the 26.4.1 protocol report. See data/README.md.

pub(super) mod config_out {
    pub const REGISTRY_DATA: i32 = 0x07;
    pub const FINISH_CONFIGURATION: i32 = 0x03;
    pub const UPDATE_TAGS: i32 = 0x0e;
    pub const SELECT_KNOWN_PACKS: i32 = 0x0f;
    pub const UPDATE_ENABLED_FEATURES: i32 = 0x0d;
}

pub(super) mod config_in {
    pub const FINISH_CONFIGURATION: i32 = 0x03;
    pub const SELECT_KNOWN_PACKS: i32 = 0x07;
}

pub(super) mod login_out {
    pub const LOGIN_FINISHED: i32 = 0x02;
    pub const APPLY_OPTIONS: i32 = 0x06;
    pub const KEY: i32 = 0x01;
}

pub(super) mod login_in {
    pub const LOGIN_ACKNOWLEDGED: i32 = 0x03;
    pub const OPTIONS_APPLIED: i32 = 0x05;
    pub const KEY: i32 = 0x01;
}

pub(super) mod play_out {
    pub const LOGIN: i32 = 0x33;
    pub const RESPAWN: i32 = 0x55;
    pub const PLAYER_POSITION: i32 = 0x4a;
    pub const GAME_EVENT: i32 = 0x28;
    pub const SYSTEM_CHAT: i32 = 0x7d;
    pub const SET_ACTION_BAR_TEXT: i32 = 0x5a;
    pub const DISCONNECT: i32 = 0x21;
    pub const KEEP_ALIVE: i32 = 0x2e;
    pub const SET_DEFAULT_SPAWN_POSITION: i32 = 0x64;
    pub const SET_HEALTH: i32 = 0x6b;
    pub const PLAYER_ABILITIES: i32 = 0x42;
    pub const SET_HELD_SLOT: i32 = 0x6c;
    pub const LEVEL_CHUNK_WITH_LIGHT: i32 = 0x2f;
    pub const FORGET_LEVEL_CHUNK: i32 = 0x27;
    pub const BLOCK_CHANGED_ACK: i32 = 0x5;
    pub const UPDATE_ATTRIBUTES: i32 = 0x87;
    pub const BLOCK_UPDATE: i32 = 0x09;
    pub const SECTION_BLOCKS_UPDATE: i32 = 0x57;
    pub const CONTAINER_SET_CONTENT: i32 = 0x13;
    pub const CONTAINER_SET_SLOT: i32 = 0x15;
    pub const SET_CURSOR_ITEM: i32 = 0x63;
    pub const OPEN_SCREEN: i32 = 0x3d;
    pub const CONTAINER_CLOSE: i32 = 0x12;
    pub const SET_OBJECTIVE: i32 = 0x6d;
    pub const SET_DISPLAY_OBJECTIVE: i32 = 0x65;
    pub const SET_SCORE: i32 = 0x71;
    pub const RESET_SCORE: i32 = 0x51;
    pub const ADD_ENTITY: i32 = 0x01;
    pub const SET_ENTITY_DATA: i32 = 0x66;
    pub const SET_EQUIPMENT: i32 = 0x69;
    pub const MOVE_ENTITY_POS: i32 = 0x37;
    pub const MOVE_ENTITY_POS_ROT: i32 = 0x38;
    pub const MOVE_ENTITY_ROT: i32 = 0x3a;
    pub const ENTITY_POSITION_SYNC: i32 = 0x24;
    pub const ROTATE_HEAD: i32 = 0x56;
    pub const SET_ENTITY_MOTION: i32 = 0x68;
    pub const ANIMATE: i32 = 0x03;
    pub const SWING_ANIMATION: i32 = 0x7c;
    pub const ENTITY_EVENT: i32 = 0x23;
    pub const DAMAGE_EVENT: i32 = 0x1a;
    pub const REMOVE_ENTITIES: i32 = 0x4f;
    pub const PLAYER_INFO_UPDATE: i32 = 0x48;
    pub const PLAYER_INFO_REMOVE: i32 = 0x47;
    pub const COMMANDS: i32 = 0x11;
    pub const SET_CHUNK_CACHE_CENTER: i32 = 0x61;
    pub const SET_CHUNK_CACHE_RADIUS: i32 = 0x62;
    pub const SET_SIMULATION_DISTANCE: i32 = 0x72;
}

pub(super) mod play_in {
    pub const KEEP_ALIVE: i32 = 0x1c;
    pub const CHAT_COMMAND: i32 = 0x07;
    pub const CHAT_COMMAND_SIGNED: i32 = 0x08;
    pub const INTERACT: i32 = 0x1a;
    pub const ATTACK: i32 = 0x01;
    pub const MOVE_PLAYER_STATUS_ONLY: i32 = 0x21;
    pub const MOVE_PLAYER_POS: i32 = 0x1e;
    pub const MOVE_PLAYER_ROT: i32 = 0x20;
    pub const MOVE_PLAYER_POS_ROT: i32 = 0x1f;
    pub const TELEPORT_TO_ENTITY: i32 = 0x40;
    pub const ACCEPT_TELEPORTATION: i32 = 0x00;
    pub const PLAYER_ACTION: i32 = 0x29;
    pub const USE_ITEM_ON: i32 = 0x42;
    pub const USE_ITEM: i32 = 0x43;
    pub const SET_CARRIED_ITEM: i32 = 0x36;
    pub const PLAYER_COMMAND: i32 = 0x2a;
    pub const CONTAINER_CLOSE: i32 = 0x13;
    pub const CONTAINER_CLICK: i32 = 0x12;
    pub const CLIENT_INFORMATION: i32 = 0x0e;
    pub const PLAYER_ABILITIES: i32 = 0x28;
    pub const PLAYER_INPUT: i32 = 0x2b;
    pub const PUNCH: i32 = 0x2e;
}
