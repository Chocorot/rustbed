//! Every translated release against the real loader and game, with a client that
//! reads each packet field by field. What the client expects comes from
//! `rustgate::testing`, which says where its numbers are from.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::Value as Json;
use valence::entity::{EntityKind, OnGround};
use valence::event_loop::PacketEvent;
use valence::keepalive::KeepaliveSettings;
use valence::math::{DVec3, IVec3, Vec3};
use valence::nbt::{Compound, List};
use valence::prelude::bevy_ecs::schedule::ExecutorKind;
use valence::prelude::*;
use valence::protocol::packets::play::chunk_delta_update_s2c::ChunkDeltaUpdateEntry;
use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
use valence::protocol::packets::play::entity_attributes_s2c::AttributeProperty;
use valence::protocol::packets::play::entity_equipment_update_s2c::EquipmentEntry;
use valence::protocol::packets::play::open_screen_s2c::WindowType;
use valence::protocol::packets::play::player_abilities_s2c::PlayerAbilitiesFlags;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::player_position_look_s2c::PlayerPositionLookFlags;
use valence::protocol::packets::play::scoreboard_display_s2c::ScoreboardPosition;
use valence::protocol::packets::play::scoreboard_objective_update_s2c::{
    ObjectiveMode, ObjectiveRenderType,
};
use valence::protocol::packets::play::scoreboard_player_update_s2c::ScoreboardPlayerUpdateAction;
use valence::protocol::packets::play::*;
use valence::protocol::sound::{Sound, SoundCategory, SoundId};
use valence::protocol::{
    Bounded, ByteAngle, ChunkSectionPos, Decode, Encode, FixedBitSet, Packet, RawBytes, VarInt,
    Velocity, WritePacket,
};

use rustgate::console::Console;
use rustgate::settings::Settings;
use rustgate::testing::table::*;
use rustgate::testing::tables::{In, Out};
use rustgate::testing::*;
use rustgate::{releases, Loader, Running};
use rustgate_sdk::link::folder::Folder;
use rustgate_sdk::link::scratch::Scratch;
use rustgate_sdk::testing::{self, MockClientHelper};
use rustgate_sdk::{Joined, LinkTo};

use crate::arena::{Mode, LOBBY};
use crate::game::bots::Crew;
use crate::game::GamePlugin;
use crate::server::{extension, ID};

mod extra;
mod pairs;
mod sold;

#[derive(Resource, Default)]
struct Heard(Vec<(Entity, i32, Vec<u8>)>);

fn listen(mut events: EventReader<PacketEvent>, mut heard: ResMut<Heard>) {
    for event in events.read() {
        heard
            .0
            .push((event.client, event.id, event.data.as_ref().to_vec()));
    }
}

/// One server, shared by all releases: a loader with the game inside it, as a
/// Rustbed that was started by itself.
struct Server {
    joined: Joined,
    /// Ends with the server.
    _loader: Running,
    address: SocketAddr,
    /// A player who stays in the lobby, so that the others see one.
    observer: MockClientHelper,
    _folder: Scratch,
}

impl Server {
    fn start() -> Result<Self> {
        let folder = Scratch::new("releases");
        let settings = Settings {
            address: "127.0.0.1:0".into(),
            name: "Rustbed".into(),
            // Nobody asks Mojang for the names of these players.
            skins: false,
            entry: ID.into(),
            ..Settings::default()
        };
        let again = settings.clone();
        let mut loader = Loader {
            folder: Folder::new(folder.path().to_owned()),
            settings,
            reread: Box::new(move || Ok((again.clone(), Vec::new()))),
            development: true,
            built_in: vec![extension().manifest().clone()],
            console: Console::channel().1,
        }
        .start()
        .map_err(|error| anyhow!(error))?;
        let link = LinkTo {
            address: loader.link,
            token: loader.token.clone(),
            folder: folder.path().to_owned(),
        };
        let build = |app: &mut App, _: &mut rustgate_sdk::Start| {
            app.add_plugins(GamePlugin)
                // For the guide to the bots.
                .insert_resource(Crew::Inside)
                // A mock client never answers, so it must not be asked.
                .insert_resource(KeepaliveSettings {
                    period: Duration::from_secs(3600),
                })
                .init_resource::<Heard>()
                .add_systems(Update, listen);
            Ok(())
        };
        let mut joined = extension()
            .join(link, build)
            .map_err(|error| anyhow!(error))?;
        loader.until_ready().context("the loader stopped")?;
        let app = &mut joined.app;
        app.update();
        // Many of these servers run at once. With the threads of Bevy they spend
        // most of the time waking each other. The tests of the game keep them, and
        // the first update has to start them.
        for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
            schedule.set_executor_kind(ExecutorKind::SingleThreaded);
        }
        let (client, observer) = testing::create_mock_client("Observer");
        app.world_mut().spawn(client);
        app.update();
        Ok(Self {
            address: loader.address,
            joined,
            _loader: loader,
            observer,
            _folder: folder,
        })
    }

    fn player(&mut self, name: &str) -> Option<Entity> {
        let world = self.app.world_mut();
        let mut players = world.query_filtered::<(Entity, &Username), With<Client>>();
        players
            .iter(world)
            .find_map(|(entity, username)| (username.0 == name).then_some(entity))
    }

    /// Waits until a player who was let in is in the game.
    fn arrival(&mut self, name: &str) -> Result<Entity> {
        let started = Instant::now();
        loop {
            self.tick();
            if let Some(player) = self.player(name) {
                return Ok(player);
            }
            ensure!(
                started.elapsed() < PATIENCE,
                "the player never reached the game"
            );
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// Waits until the game has noticed that a player is gone.
    fn departure(&mut self, name: &str) -> Result<()> {
        let started = Instant::now();
        while self.player(name).is_some() {
            ensure!(started.elapsed() < PATIENCE, "the player stays in the game");
            self.tick();
            std::thread::sleep(Duration::from_micros(200));
        }
        Ok(())
    }
}

/// The tests work on the game as if it were all there is.
impl std::ops::Deref for Server {
    type Target = Joined;

    fn deref(&self) -> &Joined {
        &self.joined
    }
}

impl std::ops::DerefMut for Server {
    fn deref_mut(&mut self) -> &mut Joined {
        &mut self.joined
    }
}

impl Game for Server {
    fn tick(&mut self) {
        self.app.update();
        self.observer.clear_received();
    }

    fn send(&mut self, player: Entity, packet: &(impl Packet + Encode)) -> Result<()> {
        let mut client = self
            .app
            .world_mut()
            .get_mut::<Client>(player)
            .context("the player left the game")?;
        client.write_packet(packet);
        Ok(())
    }

    fn address(&self) -> SocketAddr {
        self.address
    }
}

fn connect(server: &Server, table: &'static Table, next: i32) -> Result<Peer> {
    let mut peer = Peer::connect(server.address, table, next)?;
    peer.brand = "Rustbed".into();
    Ok(peer)
}

fn status(server: &mut Server, table: &'static Table) -> Result<()> {
    let mut peer = connect(server, table, 1)?;
    peer.send(0, |_| Ok(()))?;
    let response = peer.expect(server, 0, |body| body.string())?;
    let response: Json = serde_json::from_str(&response)?;
    ensure!(
        response["version"]["protocol"] == table.protocol,
        "status answers {}",
        response["version"]
    );
    ensure!(
        response["version"]["name"] == format!("Rustbed {}", releases()),
        "status names {}",
        response["version"]
    );
    peer.send(1, |out| 0x0102_0304_0506_0708i64.encode(out))?;
    let pong = peer.expect(server, 1, |body| body.i64())?;
    ensure!(pong == 0x0102_0304_0506_0708, "wrong pong");
    Ok(())
}

/// Logs in and reads everything the game sends to a new player.
fn join(server: &mut Server, peer: &mut Peer, name: &str) -> Result<Entity> {
    let protocol = peer.protocol;
    server.app.world_mut().resource_mut::<Heard>().0.clear();
    // Alternate, so that registries are sent both ways.
    peer.login(server, name, protocol % 2 == 0)?;
    let started = Instant::now();
    let player = server.arrival(name)?;
    if protocol < V1_20_2 {
        peer.settings(peer.table.serverbound[In::Settings as usize])?;
    }
    // The skin parts in the settings show up on the player, so wait for them.
    while !server
        .app
        .world()
        .resource::<Heard>()
        .0
        .iter()
        .any(|(from, id, _)| *from == player && *id == ClientSettingsC2s::ID)
    {
        ensure!(started.elapsed() < PATIENCE, "the settings got lost");
        server.tick();
        std::thread::sleep(Duration::from_micros(200));
    }
    for _ in 0..3 {
        server.tick();
    }
    let said = peer.flush(server, player)?;
    let count = |start: &str| said.iter().filter(|line| line.starts_with(start)).count();
    for required in [
        "login ",
        "position ",
        // The inventory is still empty; this is what holds the cursor.
        "slot -1/-1 empty",
        "attack speed ",
        "listed Observer",
        "brand Rustbed",
        "meta ",
        "chunk",
    ] {
        let required = required.trim_end_matches(' ');
        ensure!(
            count(required) > 0,
            "no {required:?} after joining: {said:?}"
        );
    }
    ensure!(count("login ") == 1, "joined twice");
    ensure!(count("say ") == 0, "talked to on joining: {said:?}");
    let spawns = |kind: &str| {
        said.iter()
            .filter(|line| line.starts_with("spawn ") && line.contains(kind))
            .count()
    };
    // The other player and the six lobby guides, who look like players.
    ensure!(spawns(" player ") == 7, "a player or a guide is missing");
    for (from, line) in [
        // The commands of the game come first, then those of other features.
        (V1_13, "commands help solo doubles "),
        (V1_20_3, "event 13 0"),
    ] {
        ensure!(
            protocol < from || said.iter().any(|said| said.starts_with(line)),
            "no {line:?} after joining"
        );
    }
    if (V1_13..V1_20_2).contains(&protocol) {
        ensure!(count("tags") == 1, "no tags after joining");
    }
    check_world(peer)?;
    let bricks = since(known::BRICKS, protocol);
    ensure!(
        peer.seen.states.contains(&bricks),
        "stone bricks ({bricks}) are not in the lobby: {:?}",
        peer.seen.states
    );
    let cobblestone = if protocol < V1_13 { 4 << 4 } else { 14 };
    ensure!(
        peer.seen.states.contains(&cobblestone),
        "no cobblestone in the lobby"
    );
    Ok(player)
}

fn check_world(peer: &Peer) -> Result<()> {
    let seen = &peer.seen;
    let plains = seen.index("minecraft:worldgen/biome", "minecraft:plains");
    // Before 1.16.2 biomes are numbered by the game itself.
    let plains = plains.unwrap_or(1);
    ensure!(
        seen.biomes.iter().eq([plains].iter()),
        "biomes {:?} instead of plains {plains}",
        seen.biomes
    );
    let lights = if (V1_14..V1_18).contains(&peer.protocol) {
        seen.chunks
    } else {
        0
    };
    ensure!(
        seen.lights == lights,
        "{} light packets for {} chunks",
        seen.lights,
        seen.chunks
    );
    Ok(())
}

/// Sends one of every kind of packet the game uses and reads the translations.
fn translations(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    let protocol = peer.protocol;
    let before = |first: i32| protocol < first;
    let sword = since(known::SWORD, protocol);
    let wool = since(known::WOOL, protocol);
    let lore = vec!["4 iron".to_owned()];
    let named = item(sword, 0, 1, "Sharp", &lore);
    let mut stack = ItemStack::new(ItemKind::WoodenSword, 1, None);
    let mut display = Compound::new();
    display.insert("Name", r#"{"text":"Sharp"}"#);
    display.insert(
        "Lore",
        List::String(vec![r#"{"text":"4 iron"}"#.to_owned()]),
    );
    let mut data = Compound::new();
    data.insert("display", display);
    stack.nbt = Some(data);
    let plain_sword = item(sword, 0, 1, "", &[]);

    macro_rules! step {
        ($label:expr, [$($packet:expr),+ $(,)?], $expected:expr) => {{
            $(server.send(player, &$packet)?;)+
            let expected: Vec<String> = $expected;
            peer.flush(server, player)
                .and_then(|said| check(&said, &expected))
                .context($label)?;
        }};
    }

    step!(
        "text",
        [
            GameMessageS2c {
                chat: Cow::Owned("Hello".into_text()),
                overlay: false,
            },
            GameMessageS2c {
                chat: Cow::Owned("Above".into_text()),
                overlay: true,
            },
            OverlayMessageS2c {
                action_bar_text: Cow::Owned("Respawning".into_text()),
            },
        ],
        vec![
            "say Hello".into(),
            "bar Above".into(),
            "bar Respawning".into()
        ]
    );
    step!(
        "player state",
        [
            PlayerSpawnPositionS2c {
                position: BlockPos::new(-7, 70, 9),
                angle: 90.0,
            },
            HealthUpdateS2c {
                health: 7.5,
                food: VarInt(20),
                food_saturation: 5.0,
            },
            UpdateSelectedSlotS2c { slot: 3 },
            GameStateChangeS2c {
                kind: game_state_change_s2c::GameEventKind::ChangeGameMode,
                value: 3.0,
            },
            KeepAliveS2c { id: 77 },
        ],
        vec![
            "spawnpoint -7 70 9".into(),
            "health 7.5 20 5".into(),
            "held 3".into(),
            "event 3 3".into(),
            "ping 77".into(),
        ]
    );
    step!(
        "abilities",
        [PlayerAbilitiesS2c {
            flags: PlayerAbilitiesFlags::new().with_allow_flying(true),
            flying_speed: 0.05,
            fov_modifier: 0.1,
        }],
        vec!["abilities 4 0.05 0.1".into()]
    );

    let position = BlockPos::new(-3, 66, 5);
    let changed = [ChunkDeltaUpdateEntry::new()
        .with_off_x(13)
        .with_off_y(2)
        .with_off_z(5)
        .with_block_state(BlockState::RED_WOOL.to_raw().into())];
    let mut expected = vec![
        format!("block -3 66 5 {wool}"),
        format!("blocks -3 66 5 {wool}"),
    ];
    if !before(V1_19) {
        expected.push("acknowledge 4".into());
    }
    expected.push("unload -2 3".into());
    if !before(V1_14) {
        expected.push("view -2 3".into());
        expected.push("view distance 4".into());
    }
    if !before(V1_18) {
        expected.push("simulation distance 6".into());
    }
    step!(
        "world",
        [
            BlockUpdateS2c {
                position,
                block_id: BlockState::RED_WOOL,
            },
            ChunkDeltaUpdateS2c {
                chunk_sect_pos: ChunkSectionPos::new(-1, 4, 0),
                blocks: Cow::Borrowed(&changed),
            },
            PlayerActionResponseS2c {
                sequence: VarInt(4),
            },
            UnloadChunkS2c {
                pos: ChunkPos::new(-2, 3),
            },
            ChunkRenderDistanceCenterS2c {
                chunk_x: VarInt(-2),
                chunk_z: VarInt(3),
            },
            ChunkLoadDistanceS2c {
                view_distance: VarInt(4),
            },
            SimulationDistanceS2c {
                simulation_distance: VarInt(6),
            },
        ],
        expected
    );

    let mut slots = vec![ItemStack::EMPTY; 46];
    slots[36] = stack.clone();
    let mut expected = vec![format!("contents 0/46 [36={named}]")];
    if before(V1_17_1) {
        // The carried item is not part of the contents yet.
        expected.push(format!("slot -1/-1 {plain_sword}"));
    } else {
        expected[0] += &format!(" cursor {plain_sword}");
    }
    expected.push(format!("slot 0/37 {named}"));
    expected.push(format!("slot -1/-1 {named}"));
    step!(
        "inventory",
        [
            InventoryS2c {
                window_id: 0,
                state_id: VarInt(5),
                slots: Cow::Borrowed(&slots),
                carried_item: Cow::Owned(ItemStack::new(ItemKind::WoodenSword, 1, None)),
            },
            ScreenHandlerSlotUpdateS2c {
                window_id: 0,
                state_id: VarInt(6),
                slot_idx: 37,
                slot_data: Cow::Borrowed(&stack),
            },
            ScreenHandlerSlotUpdateS2c {
                window_id: -1,
                state_id: VarInt(7),
                slot_idx: -1,
                slot_data: Cow::Borrowed(&stack),
            },
        ],
        expected
    );

    let mut shop = vec![ItemStack::EMPTY; 45];
    shop[0] = stack.clone();
    // A shop window shows its nine slots, then the player's own.
    let mut expected = vec![
        "open 1 Item Shop x9".to_owned(),
        format!("contents 1/45 [0={named}, 36={named}, 37={named}]"),
    ];
    if before(V1_17_1) {
        expected.push("slot -1/-1 empty".into());
    } else {
        expected[1] += " cursor empty";
    }
    expected.push("close 1".into());
    step!(
        "shop window",
        [
            OpenScreenS2c {
                window_id: VarInt(1),
                window_type: WindowType::Generic9x1,
                window_title: Cow::Owned("Item Shop".into_text()),
            },
            InventoryS2c {
                window_id: 1,
                state_id: VarInt(8),
                slots: Cow::Borrowed(&shop),
                carried_item: Cow::Owned(ItemStack::EMPTY),
            },
            CloseScreenS2c { window_id: 1 },
        ],
        expected
    );

    let update = |score| ScoreboardPlayerUpdateAction::Update {
        objective_name: "rustbed",
        objective_score: VarInt(score),
    };
    step!(
        "scoreboard",
        [
            ScoreboardObjectiveUpdateS2c {
                objective_name: "rustbed",
                mode: ObjectiveMode::Create {
                    objective_display_name: Cow::Owned("BED WARS".into_text()),
                    render_type: ObjectiveRenderType::Integer,
                },
            },
            ScoreboardDisplayS2c {
                position: ScoreboardPosition::Sidebar,
                score_name: "rustbed",
            },
            ScoreboardPlayerUpdateS2c {
                entity_name: "Red: Out",
                action: update(3),
            },
            ScoreboardPlayerUpdateS2c {
                entity_name: "Red: Out",
                action: ScoreboardPlayerUpdateAction::Remove {
                    objective_name: "rustbed",
                },
            },
            ScoreboardObjectiveUpdateS2c {
                objective_name: "rustbed",
                mode: ObjectiveMode::Remove,
            },
        ],
        {
            let mut shown = vec![
                "objective rustbed 0 BED WARS".into(),
                "display 1 rustbed".into(),
                "score Red: Out rustbed 3".into(),
                "unscore Red: Out rustbed".into(),
                "objective rustbed removed".into(),
            ];
            // The sidebar's red numbers are hidden where the release can.
            if !before(V1_20_3) {
                shown.insert(2, "objective rustbed 2 BED WARS blank".into());
            }
            shown
        }
    );

    entities(server, peer, player, &stack, &named).context("entities")?;

    let mut expected = Vec::new();
    let keep = if before(V1_19_3) { 1 } else { 3 };
    for keep in [0, keep] {
        if before(V1_16) {
            // The new player of those clients has no attributes of the old one.
            expected.push("respawn mode 1".to_owned());
            expected.push(format!(
                "attributes 0 [\"armor=0\", \"attack_speed=1024\", \"max_health=20\", \
                 \"movement_speed={}\"]",
                f64::from(0.1f32)
            ));
        } else {
            expected.push(format!("respawn mode 1 keep {keep}"));
        }
        if !before(V1_20_3) {
            expected.push("event 13 0".into());
        }
    }
    let sound = |sound: Sound, category| PlaySoundS2c {
        id: SoundId::Direct {
            id: sound.to_ident().into(),
            range: None,
        },
        category,
        position: IVec3::new(12, 520, -20),
        volume: 1.0,
        pitch: 1.0,
        seed: 5,
    };
    let [cloth, note, dragon] = if before(V1_13) {
        ["cloth", "note", "enderdragon"]
    } else {
        ["wool", "note_block", "ender_dragon"]
    };
    let broken = if before(V1_13) { 35 | 14 << 12 } else { wool };
    let own = peer.own;
    step!(
        "sounds",
        [
            sound(Sound::BlockWoolPlace, SoundCategory::Block),
            sound(Sound::BlockNoteBlockHat, SoundCategory::Player),
            sound(Sound::EntityEnderDragonGrowl, SoundCategory::Player),
            sound(Sound::EntityPlayerLevelup, SoundCategory::Player),
            WorldEventS2c {
                event: 2001,
                location: position,
                data: BlockState::RED_WOOL.to_raw().into(),
                disable_relative_volume: false,
            },
            ItemPickupAnimationS2c {
                collected_entity_id: VarInt(77),
                collector_entity_id: VarInt(78),
                pickup_item_count: VarInt(16),
            },
            ItemPickupAnimationS2c {
                collected_entity_id: VarInt(77),
                collector_entity_id: VarInt(0),
                pickup_item_count: VarInt(16),
            },
        ],
        vec![
            format!("sound minecraft:block.{cloth}.place 4 12 520 -20 1 1"),
            format!("sound minecraft:block.{note}.hat 7 12 520 -20 1 1"),
            format!("sound minecraft:entity.{dragon}.growl 7 12 520 -20 1 1"),
            "sound minecraft:entity.player.levelup 7 12 520 -20 1 1".into(),
            format!(
                "event 2001 {} {} {} {broken} false",
                position.x, position.y, position.z
            ),
            "collect 77 78 x16".into(),
            format!("collect 77 {own} x16"),
        ]
    );
    let respawn = |copy_metadata| PlayerRespawnS2c {
        dimension_type_name: ident!("overworld").into(),
        dimension_name: ident!("overworld").into(),
        hashed_seed: 9,
        game_mode: GameMode::Creative,
        previous_game_mode: Default::default(),
        is_debug: false,
        is_flat: true,
        copy_metadata,
        last_death_location: None,
        portal_cooldown: VarInt(0),
    };
    step!("respawn", [respawn(false), respawn(true)], expected);
    step!(
        "position",
        [PlayerPositionLookS2c {
            position: DVec3::new(1.5, 80.0, -2.5),
            yaw: 45.0,
            pitch: -10.0,
            flags: PlayerPositionLookFlags::new().with_y_rot(true),
            teleport_id: VarInt(9),
        }],
        vec!["position 1.5 80 -2.5 45 -10 flags 8 #9".into()]
    );
    Ok(())
}

fn entities(
    server: &mut Server,
    peer: &mut Peer,
    player: Entity,
    stack: &ItemStack,
    named: &str,
) -> Result<()> {
    let protocol = peer.protocol;
    const MOB: i32 = 9001;
    const DROP: i32 = 9002;
    const HUMAN: i32 = 9003;
    let at = DVec3::new(1.0, 65.0, 2.0);
    let spawn = |id, kind: EntityKind| EntitySpawnS2c {
        entity_id: VarInt(id),
        object_uuid: Uuid::from_u128(id as u128),
        kind: VarInt(kind.get()),
        position: at,
        pitch: ByteAngle(0),
        yaw: ByteAngle(64),
        head_yaw: ByteAngle(64),
        data: VarInt(0),
        velocity: Velocity([0; 3]),
    };
    let id = VarInt(MOB);
    let mut expected = Vec::new();
    for packet in [
        spawn(MOB, EntityKind::VILLAGER),
        spawn(DROP, EntityKind::ITEM),
    ] {
        server.send(player, &packet)?;
    }
    server.send(
        player,
        &PlayerSpawnS2c {
            entity_id: VarInt(HUMAN),
            player_uuid: Uuid::from_u128(1),
            position: at,
            yaw: ByteAngle(0),
            pitch: ByteAngle(0),
        },
    )?;
    expected.push(format!("spawn {MOB} villager 1 65 2"));
    expected.push(format!("spawn {DROP} item 1 65 2"));
    if (V1_14..V1_21_9).contains(&protocol) {
        // Or the client pushes it in a random direction.
        expected.push(format!("velocity {DROP} 0 0 0"));
    }
    expected.push(format!("spawn {HUMAN} player 1 65 2"));
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("spawning")?;

    // Metadata as the game encodes it: index, type, value.
    let tracked = |id: i32, fields: &[(u8, i32, &[u8])]| -> Result<(VarInt, Vec<u8>)> {
        let mut data = Vec::new();
        for (index, kind, value) in fields {
            index.encode(&mut data)?;
            VarInt(*kind).encode(&mut data)?;
            data.extend_from_slice(value);
        }
        data.push(255);
        Ok((VarInt(id), data))
    };
    let mut name = vec![1];
    r#"{"text":"Shop"}"#.encode(&mut name)?;
    let mut dropped = Vec::new();
    stack.encode(&mut dropped)?;
    let health = 7.5f32.to_be_bytes();
    for (id, data) in [
        tracked(
            MOB,
            &[(0, 0, &[2]), (2, 6, &name), (3, 8, &[1]), (4, 8, &[1])],
        )?,
        tracked(DROP, &[(8, 7, &dropped)])?,
        tracked(
            HUMAN,
            &[
                (0, 0, &[2]),
                (6, 20, &[5]),
                (8, 0, &[1]),
                (9, 3, &health),
                (17, 0, &[0x7f]),
                (18, 0, &[1]),
            ],
        )?,
    ] {
        server.send(
            player,
            &EntityTrackerUpdateS2c {
                entity_id: id,
                tracked_values: RawBytes(&data),
            },
        )?;
    }
    // Poses only arrived in 1.14.
    let pose = if protocol < V1_14 { "" } else { "6=5, " };
    let expected = vec![
        format!("meta {MOB} [flags=2, 2=Shop, 3=true, 4=true]"),
        format!("meta {DROP} [first={named}]"),
        format!("meta {HUMAN} [flags=2, {pose}first=1, second=7.5, skin=127, hand=1]"),
    ];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("metadata")?;

    server.send(
        player,
        &EntityEquipmentUpdateS2c {
            entity_id: VarInt(HUMAN),
            equipment: vec![
                EquipmentEntry {
                    slot: 0,
                    item: stack.clone(),
                },
                EquipmentEntry {
                    slot: 5,
                    item: ItemStack::EMPTY,
                },
            ],
        },
    )?;
    let expected = if protocol < V1_16 {
        vec![
            format!("equip {HUMAN} 0={named}"),
            format!("equip {HUMAN} 5=empty"),
        ]
    } else {
        vec![format!("equip {HUMAN} 0={named}, 5=empty")]
    };
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("equipment")?;

    server.send(
        player,
        &MoveRelativeS2c {
            entity_id: id,
            delta: [100, -200, 300],
            on_ground: true,
        },
    )?;
    server.send(
        player,
        &RotateAndMoveRelativeS2c {
            entity_id: id,
            delta: [1, 2, 3],
            yaw: ByteAngle(64),
            pitch: ByteAngle(32),
            on_ground: true,
        },
    )?;
    server.send(
        player,
        &RotateS2c {
            entity_id: id,
            yaw: ByteAngle(128),
            pitch: ByteAngle(16),
            on_ground: true,
        },
    )?;
    server.send(
        player,
        &EntitySetHeadYawS2c {
            entity_id: id,
            head_yaw: ByteAngle(32),
        },
    )?;
    server.send(
        player,
        &EntityPositionS2c {
            entity_id: id,
            position: at,
            yaw: ByteAngle(64),
            pitch: ByteAngle(0),
            on_ground: true,
        },
    )?;
    server.send(
        player,
        &EntityVelocityUpdateS2c {
            entity_id: id,
            velocity: Velocity([4000, -8000, 0]),
        },
    )?;
    for animation in [0, 4] {
        server.send(
            player,
            &EntityAnimationS2c {
                entity_id: id,
                animation,
            },
        )?;
    }
    server.send(
        player,
        &EntityStatusS2c {
            entity_id: MOB,
            entity_status: 3,
        },
    )?;
    server.send(
        player,
        &EntityDamageS2c {
            entity_id: id,
            source_type_id: VarInt(0),
            source_cause_id: VarInt(HUMAN + 1),
            source_direct_id: VarInt(HUMAN + 1),
            source_pos: None,
        },
    )?;
    server.send(
        player,
        &EntityAttributesS2c {
            entity_id: id,
            properties: vec![AttributeProperty {
                key: ident!("generic.attack_speed").into(),
                value: 1024.0,
                modifiers: Vec::new(),
            }],
        },
    )?;
    let expected = vec![
        format!("move {MOB} [100, -200, 300]"),
        format!("move {MOB} [1, 2, 3] turn 64 32"),
        format!("look {MOB} 128 16"),
        format!("head {MOB} 32"),
        format!("teleport {MOB} 1 65 2 90 0"),
        format!("velocity {MOB} 4000 -8000 0"),
        format!("animation {MOB} swing"),
        format!("animation {MOB} crit"),
        format!("status {MOB} 3"),
        format!("status {MOB} 2"),
        format!("attack speed {MOB} 1024"),
    ];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("movement and effects")?;

    // Valence calls every client's own player 0.
    server.send(
        player,
        &EntityStatusS2c {
            entity_id: 0,
            entity_status: 3,
        },
    )?;
    server.send(
        player,
        &EntityVelocityUpdateS2c {
            entity_id: VarInt(0),
            velocity: Velocity([4000, -8000, 0]),
        },
    )?;
    server.send(
        player,
        &EntityTrackerUpdateS2c {
            entity_id: VarInt(0),
            tracked_values: RawBytes(&[0, 0, 2, 255]),
        },
    )?;
    let own = peer.own;
    let expected = vec![
        format!("status {own} 3"),
        format!("velocity {own} 4000 -8000 0"),
        format!("meta {own} [flags=2]"),
    ];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("the client's own player")?;

    let listed = Uuid::from_u128(2);
    let entry = player_list_s2c::PlayerListEntry {
        player_uuid: listed,
        username: "Bob",
        properties: Cow::Borrowed(&[]),
        chat_data: None,
        listed: true,
        ping: 42,
        game_mode: GameMode::Survival,
        display_name: None,
    };
    server.send(
        player,
        &PlayerListS2c {
            actions: player_list_s2c::PlayerListActions::new()
                .with_add_player(true)
                .with_update_game_mode(true)
                .with_update_listed(true)
                .with_update_latency(true),
            entries: Cow::Borrowed(std::slice::from_ref(&entry)),
        },
    )?;
    server.send(
        player,
        &PlayerRemoveS2c {
            uuids: Cow::Borrowed(&[listed]),
        },
    )?;
    server.send(
        player,
        &EntitiesDestroyS2c {
            entity_ids: Cow::Borrowed(&[VarInt(MOB), VarInt(DROP), VarInt(HUMAN)]),
        },
    )?;
    let mut expected = vec!["listed Bob 0 42".to_owned(), "unlisted 1".into()];
    // 1.17 alone removes one entity at a time.
    if protocol == V1_17 {
        expected.extend([MOB, DROP, HUMAN].map(|id| format!("destroy [{id}]")));
    } else {
        expected.push(format!("destroy [{MOB}, {DROP}, {HUMAN}]"));
    }
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("player list and removal")
}

fn said<P>(packet: &P) -> (i32, String)
where
    P: Packet + std::fmt::Debug,
{
    (P::ID, format!("{packet:?}"))
}

/// Prints what the adapter handed to the game.
fn printed(id: i32, mut data: &[u8]) -> Result<String> {
    macro_rules! any {
        ($($packet:ty),+) => {
            match id {
                $(<$packet>::ID => {
                    let packet = <$packet>::decode(&mut data)?;
                    ensure!(data.is_empty(), "the game gets bytes left over: {packet:?}");
                    format!("{packet:?}")
                })+
                other => bail!("the game gets packet {other}"),
            }
        };
    }
    Ok(any!(
        ClientSettingsC2s<'_>,
        TeleportConfirmC2s,
        PositionAndOnGroundC2s,
        LookAndOnGroundC2s,
        FullC2s,
        OnGroundOnlyC2s,
        KeepAliveC2s,
        UpdateSelectedSlotC2s,
        HandSwingC2s,
        CommandExecutionC2s<'_>,
        ClientCommandC2s,
        PlayerActionC2s,
        PlayerInteractBlockC2s,
        PlayerInteractItemC2s,
        PlayerInteractEntityC2s,
        CloseHandledScreenC2s,
        SpectatorTeleportC2s,
        ClickSlotC2s<'_>
    ))
}

/// Writes every kind of packet a client of this release sends and checks what
/// the game receives.
fn serverbound(server: &mut Server, peer: &mut Peer, player: Entity, joined: &[i32]) -> Result<()> {
    let protocol = peer.protocol;
    let table = peer.table;
    let id = |packet: In| table.serverbound[packet as usize];
    let known = |ids: Since| since(ids, protocol);
    let mut expected = Vec::new();
    server.app.world_mut().resource_mut::<Heard>().0.clear();

    // Movement only counts once the teleports of joining are confirmed.
    for &teleport in joined {
        peer.send(known(known::CONFIRM), |out| VarInt(teleport).encode(out))?;
        expected.push(said(&TeleportConfirmC2s {
            teleport_id: VarInt(teleport),
        }));
    }

    let spot = DVec3::from(LOBBY) + DVec3::new(0.5, 0.0, 0.25);
    peer.send(known(known::MOVE), |out| {
        spot.encode(&mut *out)?;
        1u8.encode(out)
    })?;
    expected.push(said(&PositionAndOnGroundC2s {
        position: spot,
        on_ground: true,
    }));
    peer.send(id(In::Look), |out| {
        30f32.encode(&mut *out)?;
        15f32.encode(&mut *out)?;
        1u8.encode(out)
    })?;
    expected.push(said(&LookAndOnGroundC2s {
        yaw: 30.0,
        pitch: 15.0,
        on_ground: true,
    }));
    peer.send(id(In::PositionLook), |out| {
        spot.encode(&mut *out)?;
        40f32.encode(&mut *out)?;
        5f32.encode(&mut *out)?;
        1u8.encode(out)
    })?;
    expected.push(said(&FullC2s {
        position: spot,
        yaw: 40.0,
        pitch: 5.0,
        on_ground: true,
    }));
    peer.send(id(In::Ground), |out| 1u8.encode(out))?;
    expected.push(said(&OnGroundOnlyC2s { on_ground: true }));

    peer.send(id(In::HeldSlot), |out| 3i16.encode(out))?;
    expected.push(said(&UpdateSelectedSlotC2s { slot: 3 }));
    peer.send(id(In::Swing), |out| {
        if protocol < V26_3 {
            VarInt(0).encode(out)?;
        }
        Ok(())
    })?;
    expected.push(said(&HandSwingC2s { hand: Hand::Main }));

    peer.send(known(known::SAY), |out| {
        if protocol < V1_19 {
            return "/rejoin".encode(out);
        }
        "rejoin".encode(&mut *out)?;
        if protocol < V1_20_5 {
            0i64.encode(&mut *out)?; // Time.
            0i64.encode(&mut *out)?; // Salt.
            VarInt(0).encode(&mut *out)?; // No signatures.
            if protocol < V1_19_1 {
                false.encode(out)?; // No signed preview.
            } else if protocol < V1_19_3 {
                false.encode(&mut *out)?;
                VarInt(0).encode(&mut *out)?; // Earlier messages.
                false.encode(out)?; // Rejected message.
            } else {
                VarInt(0).encode(&mut *out)?;
                [0u8; 3].encode(out)?;
            }
        }
        Ok(())
    })?;
    expected.push(said(&CommandExecutionC2s {
        command: Bounded("rejoin"),
        timestamp: 0,
        salt: 0,
        argument_signatures: Vec::new(),
        message_count: VarInt(0),
        acknowledgement: FixedBitSet([0; 3]),
    }));

    // The numbers of sprinting and sneaking moved as 1.21.6 dropped sneaking
    // from this list, and moved it to the input packet.
    let command = |peer: &mut Peer, action: i32| {
        peer.send(id(In::Command), |out| {
            VarInt(5).encode(&mut *out)?;
            VarInt(action).encode(&mut *out)?;
            VarInt(0).encode(out)
        })
    };
    let sprint = if protocol < V1_21_6 { 3 } else { 1 };
    for (action, kind) in [
        (sprint, ClientCommand::StartSprinting),
        (sprint + 1, ClientCommand::StopSprinting),
    ] {
        command(peer, action)?;
        expected.push(said(&ClientCommandC2s {
            entity_id: VarInt(5),
            action: kind,
            jump_boost: VarInt(0),
        }));
    }
    for (pressed, kind) in [
        (true, ClientCommand::StartSneaking),
        (false, ClientCommand::StopSneaking),
    ] {
        if protocol < V1_21_6 {
            command(peer, i32::from(!pressed))?;
        } else {
            peer.send(id(In::Input), |out| (u8::from(pressed) << 5).encode(out))?;
        }
        expected.push(said(&ClientCommandC2s {
            entity_id: VarInt(0),
            action: kind,
            jump_boost: VarInt(0),
        }));
    }

    let block = BlockPos::new(2, 64, -3);
    let pack = |out: &mut Vec<u8>| {
        let (x, y, z) = (block.x as u64, block.y as u64, block.z as u64);
        let (x, y, z) = (x & 0x3ff_ffff, y & 0xfff, z & 0x3ff_ffff);
        if protocol < V1_14 {
            (x << 38 | y << 26 | z).encode(out)
        } else {
            (x << 38 | z << 12 | y).encode(out)
        }
    };
    // 1.19 numbers the client's actions itself.
    let mut sequence = 0;
    let mut next = || {
        sequence += 1;
        VarInt(sequence)
    };
    // 26.3 added a change of direction after the first action.
    let finished = if protocol < V26_3 { 2 } else { 3 };
    for (number, action) in [
        (0, PlayerAction::StartDestroyBlock),
        (finished, PlayerAction::StopDestroyBlock),
    ] {
        let sequence = next();
        peer.send(id(In::Dig), |out| {
            VarInt(number).encode(&mut *out)?;
            pack(out)?;
            1u8.encode(&mut *out)?; // Top face.
            if protocol >= V1_19 {
                sequence.encode(out)?;
            }
            Ok(())
        })?;
        expected.push(said(&PlayerActionC2s {
            action,
            position: block,
            direction: Direction::Up,
            sequence,
        }));
    }
    let placed = next();
    peer.send(known(known::PLACE), |out| {
        if protocol >= V1_14 {
            VarInt(0).encode(&mut *out)?; // Main hand.
        }
        pack(out)?;
        VarInt(1).encode(&mut *out)?;
        if protocol < V1_14 {
            VarInt(0).encode(&mut *out)?;
        }
        if protocol < V1_11 {
            [8u8, 16, 4].encode(&mut *out)?;
        } else {
            Vec3::new(0.5, 1.0, 0.25).encode(&mut *out)?;
        }
        if protocol >= V1_14 {
            false.encode(&mut *out)?; // Inside the block.
        }
        if protocol >= V1_21_2 {
            false.encode(&mut *out)?; // World border.
        }
        if protocol >= V1_19 {
            placed.encode(out)?;
        }
        Ok(())
    })?;
    expected.push(said(&PlayerInteractBlockC2s {
        hand: Hand::Main,
        position: block,
        face: Direction::Up,
        cursor_pos: Vec3::new(0.5, 1.0, 0.25),
        head_inside_block: false,
        sequence: placed,
    }));
    let used = next();
    peer.send(id(In::UseItem), |out| {
        VarInt(1).encode(&mut *out)?; // Off hand.
        if protocol >= V1_19 {
            used.encode(&mut *out)?;
        }
        if protocol >= V1_21 {
            [-70f32, 12.0].encode(out)?;
        }
        Ok(())
    })?;
    if protocol >= V1_21 {
        // The aim came in a packet of its own before.
        expected.push(said(&LookAndOnGroundC2s {
            yaw: -70.0,
            pitch: 12.0,
            on_ground: true,
        }));
    }
    expected.push(said(&PlayerInteractItemC2s {
        hand: Hand::Off,
        sequence: used,
    }));

    // Nothing has this ID, so the game ignores the click.
    let target = VarInt(9999);
    if protocol < V26_1 {
        peer.send(id(In::UseEntity), |out| {
            target.encode(&mut *out)?;
            VarInt(1).encode(&mut *out)?; // Attack.
            if protocol >= V1_16 {
                false.encode(out)?;
            }
            Ok(())
        })?;
    } else {
        peer.send(id(In::Attack), |out| target.encode(out))?;
    }
    expected.push(said(&PlayerInteractEntityC2s {
        entity_id: target,
        interact: EntityInteraction::Attack,
        sneaking: false,
    }));
    peer.send(id(In::UseEntity), |out| {
        target.encode(&mut *out)?;
        if protocol < V26_1 {
            VarInt(0).encode(&mut *out)?; // Interact.
            VarInt(0).encode(&mut *out)?;
        } else {
            VarInt(0).encode(&mut *out)?;
            0u8.encode(&mut *out)?; // No offset.
        }
        if protocol >= V1_16 {
            false.encode(out)?;
        }
        Ok(())
    })?;
    expected.push(said(&PlayerInteractEntityC2s {
        entity_id: target,
        interact: EntityInteraction::Interact(Hand::Main),
        sneaking: false,
    }));
    peer.send(id(In::Spectate), |out| Uuid::from_u128(3).encode(out))?;
    expected.push(said(&SpectatorTeleportC2s {
        target: Uuid::from_u128(3),
    }));
    peer.send(id(In::CloseWindow), |out| 0u8.encode(out))?;
    expected.push(said(&CloseHandledScreenC2s { window_id: 0 }));

    hear(server, player, &expected)?;
    let position = server
        .app
        .world()
        .get::<Position>(player)
        .context("no position")?;
    ensure!(position.0 == spot, "the player did not move: {position:?}");
    ensure!(
        server.app.world().get::<OnGround>(player).is_some(),
        "no ground state"
    );

    let answers = peer.flush(server, player)?;
    ensure!(
        answers
            .iter()
            .any(|line| line.starts_with("say ") && line.contains("There is no match to rejoin.")),
        "the command got no answer: {answers:?}"
    );
    // Releases before 1.13 ask for the commands too, later ones only for what
    // the command tree leaves to the server.
    let (typed, expected) = if protocol < V1_13 {
        ("/pl", "\"/play\"")
    } else {
        ("/stats ", "Suggested")
    };
    let other = Username("Suggested".into());
    let other = server.app.world_mut().spawn(other).id();
    peer.send(id(In::Suggest), |out| {
        if protocol >= V1_13 {
            VarInt(5).encode(&mut *out)?;
        }
        typed.encode(&mut *out)?;
        if (V1_9_1..V1_13).contains(&protocol) {
            false.encode(&mut *out)?;
        }
        if protocol < V1_13 {
            false.encode(out)?;
        }
        Ok(())
    })?;
    let (packet, line) = peer.next(server)?;
    ensure!(
        packet == Out::Suggestions && line.contains(expected),
        "suggestions: {line}"
    );
    server.app.world_mut().despawn(other);
    click(server, peer, player).context("click")
}

/// Waits until the game has received exactly these packets.
fn hear(server: &mut Server, player: Entity, expected: &[(i32, String)]) -> Result<()> {
    let started = Instant::now();
    loop {
        let heard = &server.app.world().resource::<Heard>().0;
        let found: Vec<_> = heard
            .iter()
            // Settings are checked by their effect on joining.
            .filter(|(from, id, _)| *from == player && *id != ClientSettingsC2s::ID)
            .map(|(_, id, data)| Ok((*id, printed(*id, data)?)))
            .collect::<Result<_>>()?;
        let matching = found.iter().zip(expected).all(|(a, b)| a == b);
        ensure!(
            matching && found.len() <= expected.len(),
            "expected {expected:#?}\nbut the game got {found:#?}"
        );
        if found.len() == expected.len() {
            return Ok(());
        }
        ensure!(
            started.elapsed() < PATIENCE,
            "the game only got {found:#?}\nof {expected:#?}"
        );
        server.tick();
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// Takes an item out of the own inventory.
fn click(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    let protocol = peer.protocol;
    let table = peer.table;
    let sword = ItemStack::new(ItemKind::WoodenSword, 1, None);
    server
        .app
        .world_mut()
        .get_mut::<Inventory>(player)
        .context("no inventory")?
        .set_slot(36, sword.clone());
    server.tick();
    server.tick();
    // The revision that came with the slot.
    let mut revision = 0;
    loop {
        let (id, data) = peer.receive(server)?;
        if id == table.clientbound[Out::SetSlot as usize] {
            let mut body = Body(&data);
            body.u8()?;
            if protocol >= V1_17_1 {
                revision = body.var()?;
            }
            if body.i16()? == 36 {
                break;
            }
        }
    }
    // Before 1.17.1 clients send no revision and the adapter fills it in.
    if protocol < V1_17_1 {
        revision = server
            .app
            .world()
            .get::<valence::inventory::ClientInventoryState>(player)
            .context("no inventory state")?
            .state_id()
            .0;
    }
    server.app.world_mut().resource_mut::<Heard>().0.clear();
    let empty = |out: &mut Vec<u8>| {
        if protocol < V1_13_2 {
            (-1i16).encode(out)
        } else {
            false.encode(out) // Also a count of zero, and an absent hash.
        }
    };
    peer.send(table.serverbound[In::Click as usize], |out| {
        0u8.encode(&mut *out)?; // The player's own window.
        if protocol >= V1_17_1 {
            VarInt(revision).encode(&mut *out)?;
        }
        36i16.encode(&mut *out)?;
        0i8.encode(&mut *out)?; // Left button.
        if protocol < V1_17 {
            7i16.encode(&mut *out)?; // Transaction.
        }
        VarInt(0).encode(&mut *out)?; // A plain click.
        if protocol >= V1_17 {
            VarInt(0).encode(&mut *out)?; // No predicted changes.
        }
        empty(out)
    })?;
    hear(
        server,
        player,
        &[said(&ClickSlotC2s {
            window_id: 0,
            state_id: VarInt(revision),
            slot_idx: 36,
            button: 0,
            mode: ClickMode::Click,
            slot_changes: Cow::Borrowed(&[SlotChange {
                idx: 36,
                stack: ItemStack::EMPTY,
            }]),
            carried_item: sword,
        })],
    )?;
    let answers = peer.flush(server, player)?;
    ensure!(
        protocol >= V1_17 || answers.iter().any(|line| line == "transaction 0 7 true"),
        "the click was not confirmed: {answers:?}"
    );
    Ok(())
}

/// Moves to an arena, whose chunks hold beds.
fn arena(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    let protocol = peer.protocol;
    let layer = crate::game::matches::create(server.app.world_mut(), Mode::Solo);
    let game = server.app.world().get::<crate::game::matches::Match>(layer);
    let spawn = game.context("match")?.base(0).spawn;
    let world = server.app.world_mut();
    world.get_mut::<EntityLayerId>(player).context("layer")?.0 = layer;
    world
        .get_mut::<VisibleChunkLayer>(player)
        .context("chunk layer")?
        .0 = layer;
    let mut visible = world
        .get_mut::<VisibleEntityLayers>(player)
        .context("entity layers")?;
    visible.0.clear();
    visible.0.insert(layer);
    world
        .get_mut::<Position>(player)
        .context("position")?
        .set(spawn);
    peer.seen.states.clear();
    peer.seen.beds.clear();
    peer.seen.chunks = 0;
    peer.seen.lights = 0;
    for _ in 0..3 {
        server.tick();
    }
    peer.flush(server, player)?;
    check_world(peer)?;
    ensure!(peer.seen.chunks > 0, "no arena chunks");
    // Bed states differ by facing and part, and lie north of each other.
    let block = BlockState::RED_BED.set(PropName::Facing, PropValue::North);
    for part in [PropValue::Head, PropValue::Foot] {
        let state = if protocol < V1_13 {
            // Bed, facing north (2), plus 8 for the head.
            (26 << 4) | 2 | i32::from(part == PropValue::Head) << 3
        } else {
            world::state_id(peer.table, block.set(PropName::Part, part))
        };
        ensure!(
            peer.seen.states.contains(&state),
            "no bed state {state} in the arena: {:?}",
            peer.seen.states
        );
    }
    // 1.12 turned beds into block entities, until 26.2 made them blocks again.
    let entities = protocol >= V1_12 && since(known::BED, protocol.max(V1_18)) >= 0;
    ensure!(
        peer.seen.beds.is_empty() != entities,
        "{} bed entities",
        peer.seen.beds.len()
    );
    Ok(())
}

fn play(server: &mut Server, table: &'static Table) -> Result<()> {
    status(server, table).context("status")?;
    let name = format!("p{}", table.protocol);
    let mut peer = connect(server, table, 2)?;
    let player = join(server, &mut peer, &name).context("join")?;
    let teleports = peer.teleports.clone();
    translations(server, &mut peer, player).context("clientbound")?;
    serverbound(server, &mut peer, player, &teleports).context("serverbound")?;
    extra::overlays(server, &mut peer, player).context("overlays")?;
    arena(server, &mut peer, player).context("arena")?;
    server.send(
        player,
        &DisconnectS2c {
            reason: Cow::Owned("Goodbye".into_text()),
        },
    )?;
    let mut after = peer.flush_until(server, "kicked Goodbye")?;
    // The characters nearby may turn to the player at any moment.
    after.retain(|line| !line.starts_with("look ") && !line.starts_with("head "));
    ensure!(after.is_empty(), "unexpected packets: {after:?}");
    server.departure(&name).context("after a kick")?;
    keep_alive(server, table, &name).context("keep-alive")
}

/// The game never asks for this itself, so it drops the player who answers.
fn keep_alive(server: &mut Server, table: &'static Table, name: &str) -> Result<()> {
    let mut peer = connect(server, table, 2)?;
    let player = join(server, &mut peer, name).context("the second time")?;
    server.send(player, &KeepAliveS2c { id: 77 })?;
    peer.flush(server, player)?;
    server.app.world_mut().resource_mut::<Heard>().0.clear();
    peer.send(since(known::PONG, table.protocol), |out| {
        if table.protocol < V1_12_2 {
            VarInt(77).encode(out)
        } else {
            77u64.encode(out)
        }
    })?;
    hear(server, player, &[said(&KeepAliveC2s { id: 77 })])?;
    server.departure(name)
}

#[test]
fn every_release_joins_plays_and_leaves() {
    let mut server = Server::start().unwrap();
    let mut failures = Vec::new();
    for table in Table::all() {
        if let Err(error) = play(&mut server, table) {
            failures.push(format!(
                "protocol {} ({}): {error:#}",
                table.protocol, table.releases[0]
            ));
        }
        // A player left over from a failure would confuse the next release.
        let _ = server.departure(&format!("p{}", table.protocol));
    }
    assert!(
        failures.is_empty(),
        "{} releases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
