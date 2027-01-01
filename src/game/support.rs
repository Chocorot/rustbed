//! What the tests of every module share: a game with mock clients. Import it
//! with `use crate::game::support::*;`.

#![allow(dead_code, unused_imports)] // Not every test uses every helper.

pub(crate) use std::borrow::Cow;

pub(crate) use valence::entity::EntityId;
pub(crate) use valence::prelude::*;
pub(crate) use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
pub(crate) use valence::protocol::packets::play::player_action_c2s::PlayerAction;
pub(crate) use valence::protocol::packets::play::{
    BlockUpdateS2c, ClickSlotC2s, CloseHandledScreenC2s, CommandExecutionC2s, CommandTreeS2c,
    FullC2s, GameJoinS2c, HealthUpdateS2c, InventoryS2c, ItemPickupAnimationS2c, PlaySoundS2c,
    PlayerActionC2s, PlayerInteractBlockC2s, PlayerInteractEntityC2s, PlayerInteractItemC2s,
    PlayerPositionLookS2c, PlayerRespawnS2c, ScreenHandlerSlotUpdateS2c, TeleportConfirmC2s,
    UpdateSelectedSlotC2s, UpdateSelectedSlotS2c, WorldEventS2c,
};
pub(crate) use valence::protocol::sound::SoundId;
pub(crate) use valence::protocol::{Bounded, FixedBitSet, Packet, VarInt};

pub(crate) use super::bots::{self, plain_feed as feed, Answers, Crew, FeedSet, Now};
pub(crate) use super::matches::{self, Match, MatchId, Phase};
pub(crate) use super::player::{Life, Player};
pub(crate) use super::{drops, signals, GamePlugin, Layers};
pub(crate) use crate::arena::{self, Mode, LOBBY};
pub(crate) use crate::config::{Gameplay, Settings};
pub(crate) use crate::map::Base;
pub(crate) use rustgate_sdk::gate::{self, Admins, Gate};
pub(crate) use rustgate_sdk::link::message::{self, ToExtension, ToLoader};
pub(crate) use rustgate_sdk::testing::{self, MockClientHelper};

/// The defaults, in ticks.
pub const START_DELAY: i64 = 200;
pub const RESET_DELAY: i64 = 120;
pub const RESPAWN_DELAY: i64 = 100;
pub const STARTING_HEALTH: f32 = 20.0;

pub fn setup(development: bool) -> App {
    let mut app = testing::app();
    app.insert_resource(super::Development(development));
    app.add_plugins(GamePlugin);
    app
}

/// What bots do that stay where they are put: they only say that they are there.
pub fn stay_put(frame: &feed::Frame) -> feed::Answer {
    let acts = |bot: &feed::Bot| {
        let mut packets = Vec::new();
        for told in &bot.told {
            let feed::Told::Teleport {
                position,
                yaw,
                pitch,
                id,
                ..
            } = *told
            else {
                continue;
            };
            packets.extend(bots::packet(&TeleportConfirmC2s {
                teleport_id: VarInt(id),
            }));
            packets.extend(bots::packet(&FullC2s {
                position: position.into(),
                yaw,
                pitch,
                on_ground: true,
            }));
        }
        feed::Acts {
            id: bot.id,
            ping: 0,
            packets,
        }
    };
    feed::Answer {
        tick: frame.tick,
        bots: frame.bots.iter().map(acts).collect(),
    }
}

/// Somebody who plays the bots, as far as the game needs it.
pub fn stand_in(app: &mut App) {
    let play = |now: Res<Now>, mut answers: ResMut<Answers>| answers.0.push(stay_put(&now.0));
    let when = play.after(FeedSet::Tell).before(FeedSet::Obey);
    app.insert_resource(Crew::Inside)
        .add_systems(PreUpdate, when);
}

pub fn tick(app: &mut App, count: i64) {
    for _ in 0..count {
        app.update();
    }
}

pub fn connect(app: &mut App, name: &str) -> (Entity, MockClientHelper) {
    let (client, helper) = testing::create_mock_client(name);
    (app.world_mut().spawn(client).id(), helper)
}

pub fn command(client: &mut MockClientHelper, command: &str) {
    client.send(&CommandExecutionC2s {
        command: Bounded(command),
        timestamp: 0,
        salt: 0,
        argument_signatures: Vec::new(),
        message_count: VarInt(0),
        acknowledgement: FixedBitSet([0; 3]),
    });
}

/// Makes a player an admin, as the loader says after `op`.
pub fn make_admin(app: &mut App, name: &str) {
    let mut admins = app.world_mut().resource_mut::<Admins>();
    admins.0.push(name.to_owned());
}

/// Puts players who are here into one party, led by the first, as the loader says.
pub fn make_party(app: &mut App, members: &[Entity]) {
    let members = members.iter().map(|member| uuid(app, *member)).collect();
    let mut parties = app.world_mut().resource_mut::<gate::Parties>();
    let id = parties.0.len() as u64 + 1;
    parties.0.push(message::Party {
        id,
        members,
        led: true,
    });
}

pub fn uuid(app: &App, player: Entity) -> Uuid {
    app.world().get::<UniqueId>(player).unwrap().0
}

/// Lets a test read what the game tells the loader.
pub fn overhear(app: &mut App) -> Overheard {
    let (gate, messages) = Gate::channel();
    app.insert_resource(gate);
    Overheard(messages)
}

pub struct Overheard(tokio::sync::mpsc::UnboundedReceiver<ToLoader>);

impl Overheard {
    /// What came since the last call.
    pub fn take(&mut self) -> Vec<ToLoader> {
        std::iter::from_fn(|| self.0.try_recv().ok()).collect()
    }
}

/// What the loader says to the game.
pub fn hear(app: &mut App, message: ToExtension) {
    gate::understand(app.world_mut(), message);
}

pub fn queue(client: &mut MockClientHelper, mode: Mode) {
    command(client, &format!("play {}", mode.short()));
}

/// The oldest match of a mode that is not being removed.
pub fn match_of(app: &App, mode: Mode) -> MatchId {
    let mut found: Vec<_> = app
        .world()
        .iter_entities()
        .filter(|entity| {
            entity
                .get::<Match>()
                .is_some_and(|game| game.mode == mode && !matches!(game.phase, Phase::Closing(_)))
        })
        .map(|entity| entity.id())
        .collect();
    found.sort();
    *found.first().expect("a match of the mode")
}

pub fn round(app: &App, mode: Mode) -> &Match {
    app.world().get::<Match>(match_of(app, mode)).unwrap()
}

pub fn arena_layer(app: &App, mode: Mode) -> &ChunkLayer {
    app.world().get::<ChunkLayer>(match_of(app, mode)).unwrap()
}

pub fn set_block(app: &mut App, mode: Mode, pos: BlockPos, state: BlockState) {
    let id = match_of(app, mode);
    matches::change(app.world_mut(), id, pos, state);
}

pub fn player(app: &App, entity: Entity) -> &Player {
    app.world().get::<Player>(entity).unwrap()
}

/// A base of the map that a mode is played on.
pub fn base_of(mode: Mode, team: usize) -> Base {
    let map = arena::maps()
        .into_iter()
        .find(|map| map.modes.contains(&mode));
    map.expect("a map for the mode").bases.swap_remove(team)
}

pub fn move_player(app: &mut App, entity: Entity, position: DVec3) {
    app.world_mut()
        .get_mut::<Position>(entity)
        .unwrap()
        .set(position);
}

/// A mock client never says that it stands, and digging in the air is slow.
pub fn stand(app: &mut App) {
    let world = app.world_mut();
    for mut ground in world
        .query::<&mut valence::entity::OnGround>()
        .iter_mut(world)
    {
        ground.0 = true;
    }
}

pub fn dig_block(app: &mut App, client: &mut MockClientHelper, pos: BlockPos) {
    stand(app);
    for (sequence, action) in [
        (2, PlayerAction::StartDestroyBlock),
        (3, PlayerAction::StopDestroyBlock),
    ] {
        client.send(&PlayerActionC2s {
            action,
            position: pos,
            direction: Direction::Up,
            sequence: VarInt(sequence),
        });
        tick(app, 4);
    }
}

pub fn attack(client: &mut MockClientHelper, target: i32) {
    client.send(&PlayerInteractEntityC2s {
        entity_id: VarInt(target),
        interact: EntityInteraction::Attack,
        sneaking: false,
    });
}

/// Two players in a Solo match, with the tick already past spawn protection.
pub fn solo(app: &mut App) -> [(Entity, MockClientHelper, Base); 2] {
    let players = ["First", "Second"].map(|name| connect(app, name));
    let mut players = players.map(|(entity, mut client)| {
        queue(&mut client, Mode::Solo);
        (entity, client)
    });
    tick(app, START_DELAY + 42);
    for (_, client) in &mut players {
        client.collect_received();
        client.clear_received();
    }
    players.map(|(entity, client)| {
        let base = base_of(Mode::Solo, player(app, entity).seat().unwrap().team);
        (entity, client, base)
    })
}

pub fn give(app: &mut App, entity: Entity, slot: u16, item: ItemKind, count: i8) {
    let mut inventory = app.world_mut().get_mut::<Inventory>(entity).unwrap();
    inventory.set_slot(slot, ItemStack::new(item, count, None));
}

pub fn item(app: &App, entity: Entity, slot: u16) -> (ItemKind, i8) {
    let stack = app.world().get::<Inventory>(entity).unwrap().slot(slot);
    (stack.item, stack.count)
}

pub fn place(client: &mut MockClientHelper, hand: Hand, position: BlockPos, face: Direction) {
    client.send(&PlayerInteractBlockC2s {
        hand,
        position,
        face,
        cursor_pos: Vec3::splat(0.5),
        head_inside_block: false,
        sequence: VarInt(1),
    });
}

pub fn block(app: &App, pos: BlockPos) -> BlockState {
    arena_layer(app, Mode::Solo).block(pos).unwrap().state
}

/// The blocks and the player slots that the server sent since the last call.
pub fn corrections(client: &mut MockClientHelper) -> (Vec<BlockPos>, Vec<(i16, i8)>) {
    let frames = client.collect_received().0;
    client.clear_received();
    let blocks = frames
        .iter()
        .filter(|frame| frame.id == BlockUpdateS2c::ID)
        .map(|frame| frame.decode::<BlockUpdateS2c>().unwrap().position);
    let slots = frames
        .iter()
        .filter(|frame| frame.id == ScreenHandlerSlotUpdateS2c::ID)
        .map(|frame| {
            let packet = frame.decode::<ScreenHandlerSlotUpdateS2c>().unwrap();
            (packet.slot_idx, packet.slot_data.count)
        });
    (blocks.collect(), slots.collect())
}

pub fn click(
    app: &App,
    entity: Entity,
    slot_idx: i16,
    button: i8,
    mode: ClickMode,
) -> ClickSlotC2s<'static> {
    let state = app
        .world()
        .get::<valence::inventory::ClientInventoryState>(entity);
    let state = state.unwrap();
    let open = app.world().get::<OpenInventory>(entity).is_some();
    ClickSlotC2s {
        window_id: if open { state.window_id() } else { 0 },
        state_id: VarInt(state.state_id().0),
        slot_idx,
        button,
        mode,
        slot_changes: Cow::Borrowed(&[]),
        carried_item: ItemStack::EMPTY,
    }
}

pub fn thrown(app: &mut App) -> Vec<(DVec3, ItemKind, i8)> {
    let world = app.world_mut();
    let mut drops = world.query::<(&drops::Drop, &Position, &valence::entity::item::Stack)>();
    drops
        .iter(world)
        .filter(|(_, _, stack)| {
            !matches!(
                stack.0.item,
                ItemKind::IronIngot | ItemKind::GoldIngot | ItemKind::Diamond | ItemKind::Emerald
            )
        })
        .map(|(_, position, stack)| (position.0, stack.0.item, stack.0.count))
        .collect()
}

/// The sounds a client got since the last call, and the blocks it saw break.
pub fn heard(client: &mut MockClientHelper) -> Vec<String> {
    let frames = client.collect_received().0;
    client.clear_received();
    let describe = |frame: &valence::protocol::decode::PacketFrame| match frame.id {
        PlaySoundS2c::ID => match frame.decode::<PlaySoundS2c>().unwrap().id {
            SoundId::Direct { id, .. } => Some(id.path().to_owned()),
            SoundId::Reference { .. } => None,
        },
        WorldEventS2c::ID => {
            let packet = frame.decode::<WorldEventS2c>().unwrap();
            Some(format!("event {}", packet.event))
        }
        ItemPickupAnimationS2c::ID => {
            let packet = frame.decode::<ItemPickupAnimationS2c>().unwrap();
            let own = packet.collector_entity_id.0 == 0;
            Some(format!("pickup x{} own {own}", packet.pickup_item_count.0))
        }
        _ => None,
    };
    frames.iter().filter_map(describe).collect()
}

/// A real client forgets its position, items and selected slot at a respawn, so
/// all of them must be sent again after the last one.
#[track_caller]
pub fn assert_placed_after_respawn(client: &mut MockClientHelper, position: DVec3, items: usize) {
    let frames = client.collect_received().0;
    client.clear_received();
    let respawn = frames
        .iter()
        .rposition(|frame| frame.id == PlayerRespawnS2c::ID)
        .expect("the client changed world");
    assert_placed(&frames[respawn..], position, items);
}

/// The last teleport and inventory among these packets.
#[track_caller]
pub fn assert_placed(
    after: &[valence::protocol::decode::PacketFrame],
    position: DVec3,
    items: usize,
) {
    let teleport = after
        .iter()
        .rfind(|frame| frame.id == PlayerPositionLookS2c::ID)
        .expect("a teleport follows the respawn");
    assert_eq!(
        teleport.decode::<PlayerPositionLookS2c>().unwrap().position,
        position
    );
    let inventory = after
        .iter()
        .rfind(|frame| frame.id == InventoryS2c::ID)
        .expect("the inventory follows the respawn");
    let inventory = inventory.decode::<InventoryS2c>().unwrap();
    let held = inventory.slots.iter().filter(|item| !item.is_empty());
    assert_eq!(held.count(), items);
}

/// Every event of one kind since `record` was called for it.
#[derive(Resource)]
struct Recorded<T>(Vec<T>);

pub fn record<T: Event + Clone>(app: &mut App) {
    app.insert_resource(Recorded::<T>(Vec::new())).add_systems(
        Last,
        |mut events: EventReader<T>, mut recorded: ResMut<Recorded<T>>| {
            recorded.0.extend(events.read().cloned());
        },
    );
}

pub fn recorded<T: Event + Clone>(app: &App) -> &[T] {
    &app.world().resource::<Recorded<T>>().0
}

/// A data folder of its own, removed when dropped.
pub struct Folder(pub std::path::PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let folder = format!("rustbed-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A game that keeps its files in a folder, as a hosted server does.
pub fn hosted(folder: &Folder) -> App {
    let mut app = setup(true);
    app.insert_resource(crate::server::DataDir::new(folder.0.clone()));
    app.insert_resource(crate::server::Saver::start().unwrap());
    app
}

/// Ticks until something that another thread does has happened.
#[track_caller]
pub fn tick_until(app: &mut App, what: impl Fn(&App) -> bool) {
    for _ in 0..2000 {
        app.update();
        if what(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("it never happened");
}

/// The chat messages a client got since the last call.
pub fn said(client: &mut MockClientHelper) -> Vec<String> {
    use valence::protocol::packets::play::GameMessageS2c;
    let frames = client.collect_received().0;
    client.clear_received();
    frames
        .iter()
        .filter(|frame| frame.id == GameMessageS2c::ID)
        .map(|frame| frame.decode::<GameMessageS2c>().unwrap())
        .filter(|packet| !packet.overlay)
        .map(|packet| packet.chat.to_legacy_lossy())
        .collect()
}

pub fn chat(client: &mut MockClientHelper, message: &str) {
    client.send(&valence::protocol::packets::play::ChatMessageC2s {
        message: Bounded(message),
        timestamp: 0,
        salt: 0,
        signature: None,
        message_count: VarInt(0),
        acknowledgement: FixedBitSet([0; 3]),
    });
}

/// Forgets everything that clients have been sent.
pub fn hush<'a>(clients: impl IntoIterator<Item = &'a mut MockClientHelper>) {
    for client in clients {
        client.collect_received();
        client.clear_received();
    }
}

/// Puts a player below the island, to die.
pub fn drop_into_void(app: &mut App, entity: Entity) {
    move_player(app, entity, DVec3::new(0.0, -20.0, 0.0));
}

/// Moves the steps of the timeline to the given ticks of a match.
pub fn timeline(app: &mut App, steps: &[(crate::config::TimelineStep, i64)]) {
    let mut gameplay = app.world_mut().resource_mut::<Gameplay>();
    for entry in &mut gameplay.timeline.events {
        if let Some((_, seconds)) = steps.iter().find(|(step, _)| *step == entry.step) {
            entry.at_seconds = *seconds;
        }
    }
}

/// Stands a player at their item shop and opens it, or the upgrades menu.
pub fn visit(app: &mut App, entity: Entity, upgrades: bool) {
    let seat = player(app, entity).seat().expect("a running match");
    let game = app.world().get::<Match>(seat.id).unwrap();
    let keeper = game.base(seat.team).keeper(upgrades);
    move_player(app, entity, arena::feet(keeper));
    open_shop(app, entity, upgrades);
    tick(app, 2);
}

pub fn open_shop(app: &mut App, player: Entity, upgrades: bool) {
    let request = super::shop::OpenShop { player, upgrades };
    app.world_mut().send_event(request);
}

/// Buys something by its `id`, without a menu.
pub fn buy(app: &mut App, player: Entity, product: &str) {
    app.world_mut().send_event(super::shop::BuyRequest {
        player,
        product: product.into(),
        slot: None,
    });
}

pub fn stack(app: &App, entity: Entity, slot: u16) -> ItemStack {
    app.world()
        .get::<Inventory>(entity)
        .unwrap()
        .slot(slot)
        .clone()
}

/// Leaving ends the match at once, for tests of what comes after it.
pub fn leaving_is_final(app: &mut App) {
    app.world_mut()
        .resource_mut::<Gameplay>()
        .rounds
        .rejoin_ticks = 0;
}
