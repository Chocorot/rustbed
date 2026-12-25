use super::*;
use std::borrow::Cow;
use valence::entity::EntityId;
use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::{
    BlockUpdateS2c, ClickSlotC2s, CloseHandledScreenC2s, CommandExecutionC2s, CommandTreeS2c,
    GameJoinS2c, InventoryS2c, ItemPickupAnimationS2c, PlaySoundS2c, PlayerActionC2s,
    PlayerInteractBlockC2s, PlayerInteractEntityC2s, PlayerInteractItemC2s, PlayerPositionLookS2c,
    PlayerRespawnS2c, ScreenHandlerSlotUpdateS2c, UpdateSelectedSlotC2s, UpdateSelectedSlotS2c,
    WorldEventS2c,
};
use valence::protocol::sound::SoundId;
use valence::protocol::{Bounded, FixedBitSet, Packet};
use valence::testing::{self, MockClientHelper};

fn setup(development: bool) -> App {
    let mut app = App::new();
    testing::add_plugins(&mut app);
    app.add_plugins(GamePlugin { development });
    app
}

fn tick(app: &mut App, count: i64) {
    for _ in 0..count {
        app.update();
    }
}

fn connect(app: &mut App, name: &str) -> (Entity, MockClientHelper) {
    let (client, helper) = testing::create_mock_client(name);
    (app.world_mut().spawn(client).id(), helper)
}

fn command(client: &mut MockClientHelper, command: &str) {
    client.send(&CommandExecutionC2s {
        command: Bounded(command),
        timestamp: 0,
        salt: 0,
        argument_signatures: Vec::new(),
        message_count: VarInt(0),
        acknowledgement: FixedBitSet([0; 3]),
    });
}

fn queue(client: &mut MockClientHelper, mode: Mode) {
    command(client, &format!("play {}", mode.command()));
}

fn arena_layer(app: &App, mode: Mode) -> &ChunkLayer {
    let layer = app.world().resource::<Layers>().arenas[mode.index()];
    app.world().get::<ChunkLayer>(layer).unwrap()
}

fn player(app: &App, entity: Entity) -> &Player {
    app.world().get::<Player>(entity).unwrap()
}

fn round(app: &App, mode: Mode) -> &Round {
    app.world().resource::<Matches>().round(mode)
}

fn move_player(app: &mut App, entity: Entity, position: DVec3) {
    app.world_mut()
        .get_mut::<Position>(entity)
        .unwrap()
        .set(position);
}

fn dig_block(app: &mut App, client: &mut MockClientHelper, pos: BlockPos) {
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

fn attack(client: &mut MockClientHelper, target: i32) {
    client.send(&PlayerInteractEntityC2s {
        entity_id: VarInt(target),
        interact: EntityInteraction::Attack,
        sneaking: false,
    });
}

#[test]
fn two_clients_buy_bridge_break_a_bed_and_finish_a_round() {
    let mut app = setup(true);
    let (first, mut first_client) = connect(&mut app, "First");
    let (second, mut second_client) = connect(&mut app, "Second");
    for client in [&mut first_client, &mut second_client] {
        queue(client, Mode::Solo);
    }
    app.update();
    for client in [&mut first_client, &mut second_client] {
        let received = client.collect_received();
        received.assert_count::<GameJoinS2c<'_>>(1);
        received.assert_count::<CommandTreeS2c>(1);
        client.clear_received();
    }
    tick(&mut app, START_DELAY + 1);
    let team = Mode::Solo.base(player(&app, first).seat.unwrap().team);
    let enemy = Mode::Solo.base(player(&app, second).seat.unwrap().team);
    assert_ne!(team.index, enemy.index);
    assert_eq!(
        app.world().get::<GameMode>(first),
        Some(&GameMode::Survival)
    );

    move_player(&mut app, first, arena::feet(team.forge()));
    tick(&mut app, 80);
    assert_eq!(
        app.world().get::<Inventory>(first).unwrap().slot(37).count,
        4
    );
    move_player(&mut app, first, arena::feet(team.shop(false)));
    first_client.collect_received();
    first_client.clear_received();
    command(&mut first_client, "shop");
    app.update();
    let menu = first_client.collect_received();
    let menu = menu.first::<InventoryS2c<'_>>();
    assert_ne!(menu.window_id, 0);
    assert!(app.world().get::<OpenInventory>(first).is_some());
    first_client.send(&ClickSlotC2s {
        window_id: menu.window_id,
        state_id: menu.state_id,
        slot_idx: 0,
        button: 0,
        mode: ClickMode::Click,
        slot_changes: Cow::Borrowed(&[SlotChange {
            idx: 0,
            stack: ItemStack::EMPTY,
        }]),
        carried_item: menu.slots[0].clone(),
    });
    app.update();
    let inventory = app.world().get::<Inventory>(first).unwrap();
    assert_eq!(inventory.slot(39).item, team.wool().0);
    assert_eq!(inventory.slot(39).count, 16);
    assert!(inventory.slot(37).is_empty());

    move_player(&mut app, first, arena::feet(team.shop(true)));
    app.world_mut()
        .get_mut::<Inventory>(first)
        .unwrap()
        .set_slot(10, ItemStack::new(ItemKind::Diamond, 5, None));
    command(&mut first_client, "buy forge");
    command(&mut first_client, "buy forge");
    app.update();
    assert!(round(&app, Mode::Solo).teams[team.index].forge);
    assert_eq!(
        app.world().get::<Inventory>(first).unwrap().slot(10).count,
        3
    );

    let edge = team
        .forge()
        .get_in_direction(Direction::Down)
        .get_in_direction(Direction::West);
    let bridge = edge.get_in_direction(Direction::Up);
    move_player(&mut app, first, arena::feet(bridge) + DVec3::Z);
    first_client.send(&UpdateSelectedSlotC2s { slot: 3 });
    app.update();
    first_client.send(&PlayerInteractBlockC2s {
        hand: Hand::Main,
        position: edge,
        face: Direction::Up,
        cursor_pos: Vec3::splat(0.5),
        head_inside_block: false,
        sequence: VarInt(1),
    });
    app.update();
    assert_eq!(
        arena_layer(&app, Mode::Solo).block(bridge).unwrap().state,
        team.wool().1
    );

    move_player(&mut app, second, DVec3::new(0.0, 44.0, 0.0));
    app.update();
    assert!(matches!(player(&app, second).life, Life::Respawning(_)));
    tick(&mut app, RESPAWN_DELAY);
    assert_eq!(
        app.world().get::<Position>(second).unwrap().0,
        DVec3::from(enemy.spawn())
    );
    assert_eq!(player(&app, second).life, Life::Alive);

    let [own_bed, _] = team.bed();
    move_player(&mut app, first, arena::feet(own_bed) + DVec3::Z);
    dig_block(&mut app, &mut first_client, own_bed);
    assert!(round(&app, Mode::Solo).teams[team.index].bed);
    let [enemy_foot, enemy_head] = enemy.bed();
    let cover = enemy_foot.get_in_direction(Direction::South);
    let layer = app.world().resource::<Layers>().arenas[Mode::Solo.index()];
    app.world_mut()
        .get_mut::<ChunkLayer>(layer)
        .unwrap()
        .set_block(cover, BlockState::BLUE_WOOL);
    move_player(&mut app, first, arena::feet(enemy_foot) + DVec3::Z * 2.0);
    dig_block(&mut app, &mut first_client, enemy_foot);
    assert!(round(&app, Mode::Solo).teams[enemy.index].bed);
    app.world_mut()
        .get_mut::<ChunkLayer>(layer)
        .unwrap()
        .set_block(cover, BlockState::AIR);
    move_player(&mut app, first, arena::feet(enemy_foot) + DVec3::Z);
    dig_block(&mut app, &mut first_client, enemy_foot);
    assert!(!round(&app, Mode::Solo).teams[enemy.index].bed);
    assert_eq!(
        arena_layer(&app, Mode::Solo)
            .block(enemy_head)
            .unwrap()
            .state,
        BlockState::AIR
    );

    move_player(&mut app, first, DVec3::from(enemy.spawn()) + DVec3::Z);
    first_client.send(&UpdateSelectedSlotC2s { slot: 0 });
    let target = app.world().get::<EntityId>(second).unwrap().get();
    tick(&mut app, 40);
    for _ in 0..4 {
        attack(&mut first_client, target);
        tick(&mut app, 10);
    }
    assert_eq!(player(&app, second).life, Life::Eliminated);
    assert!(matches!(
        round(&app, Mode::Solo).phase,
        Phase::Results { .. }
    ));

    app.world_mut().get_mut::<CursorItem>(first).unwrap().0 =
        ItemStack::new(ItemKind::StoneSword, 1, None);
    tick(&mut app, RESET_DELAY + 1);
    assert!(app.world().get::<CursorItem>(first).unwrap().0.is_empty());
    assert!(app.world().get::<OpenInventory>(first).is_none());
    assert_eq!(
        arena_layer(&app, Mode::Solo).block(bridge).unwrap().state,
        BlockState::AIR
    );
    assert_ne!(
        arena_layer(&app, Mode::Solo)
            .block(enemy_head)
            .unwrap()
            .state,
        BlockState::AIR
    );
    assert_eq!(
        app.world().get::<Position>(first).unwrap().0,
        DVec3::from(LOBBY)
    );
    assert_eq!(round(&app, Mode::Solo).phase, Phase::Waiting);
}

/// A real client forgets its position, items and selected slot at a respawn, so
/// all of them must be sent again after the last one.
#[track_caller]
fn assert_placed_after_respawn(client: &mut MockClientHelper, position: DVec3, items: usize) {
    let frames = client.collect_received().0;
    client.clear_received();
    let respawn = frames
        .iter()
        .rposition(|frame| frame.id == PlayerRespawnS2c::ID)
        .expect("the client changed world");
    let after = &frames[respawn..];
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

#[test]
fn changing_world_sends_the_position_and_items_after_the_respawn() {
    let mut app = setup(true);
    let (first, mut first_client) = connect(&mut app, "First");
    let (_, mut second_client) = connect(&mut app, "Second");
    queue(&mut first_client, Mode::Solo);
    queue(&mut second_client, Mode::Solo);
    first_client.send(&UpdateSelectedSlotC2s { slot: 4 });
    tick(&mut app, START_DELAY + 3);
    let base = Mode::Solo.base(player(&app, first).seat.unwrap().team);
    let selected = first_client.collect_received();
    let mut selected = selected.0.iter();
    let selected = selected.rfind(|frame| frame.id == UpdateSelectedSlotS2c::ID);
    let selected = selected.unwrap().decode::<UpdateSelectedSlotS2c>().unwrap();
    assert_eq!(selected.slot, 0);
    // The sword and the shield.
    first_client.clear_received();
    assert_placed_after_respawn(&mut second_client, Mode::Solo.base(1).spawn().into(), 2);
    assert_eq!(
        app.world().get::<Position>(first).unwrap().0,
        DVec3::from(base.spawn())
    );

    command(&mut first_client, "lobby");
    tick(&mut app, 3);
    assert_placed_after_respawn(&mut first_client, LOBBY.into(), 0);
    assert_eq!(
        app.world().get::<GameMode>(first),
        Some(&GameMode::Adventure)
    );

    // Already in the lobby: a respawn would move the client to 0, 0.
    command(&mut first_client, "lobby");
    tick(&mut app, 3);
    let received = first_client.collect_received();
    received.assert_count::<PlayerRespawnS2c>(0);
}

#[test]
fn players_reach_the_lobby_with_full_health() {
    let mut app = setup(true);
    let (_, mut client) = connect(&mut app, "First");
    tick(&mut app, 5);
    let received = client.collect_received();
    let health: Vec<_> = received
        .0
        .iter()
        .filter(|frame| frame.id == HealthUpdateS2c::ID)
        .map(|frame| frame.decode::<HealthUpdateS2c>().unwrap().health)
        .collect();
    assert_eq!(health.last(), Some(&STARTING_HEALTH), "sent {health:?}");
}

#[test]
fn lobby_countdown_stops_when_a_player_switches_queues_or_disconnects() {
    let mut app = setup(true);
    let (_, mut first_client) = connect(&mut app, "First");
    let (second, mut second_client) = connect(&mut app, "Second");
    queue(&mut first_client, Mode::Solo);
    queue(&mut second_client, Mode::Solo);
    app.update();
    assert!(round(&app, Mode::Solo).countdown.is_some());
    queue(&mut second_client, Mode::Doubles);
    app.update();
    assert!(round(&app, Mode::Solo).countdown.is_none());
    assert_eq!(round(&app, Mode::Doubles).queue.len(), 1);
    queue(&mut second_client, Mode::Solo);
    app.update();
    assert!(round(&app, Mode::Solo).countdown.is_some());
    app.world_mut().entity_mut(second).insert(Despawned);
    app.update();
    assert!(round(&app, Mode::Solo).countdown.is_none());
}

#[test]
fn all_public_modes_fill_exact_rosters_and_use_separate_layers() {
    let mut app = setup(false);
    let mut groups = Vec::new();
    for (mode, teams, size) in [
        (Mode::Solo, 8, 1),
        (Mode::Doubles, 8, 2),
        (Mode::Threes, 4, 3),
        (Mode::Fours, 4, 4),
        (Mode::FourVsFour, 2, 4),
    ] {
        let mut group = Vec::new();
        for i in 0..(teams * size) {
            let (entity, mut client) = connect(&mut app, &format!("P{}_{i}", mode.index()));
            queue(&mut client, mode);
            group.push((entity, client));
        }
        groups.push((mode, teams, size, group));
    }
    app.update();
    tick(&mut app, START_DELAY);
    let layers = app.world().resource::<Layers>();
    assert_eq!(layers.arenas.into_iter().collect::<HashSet<_>>().len(), 5);
    for (mode, teams, size, group) in &groups {
        let mut counts = [0; 8];
        for (entity, _) in group {
            let seat = player(&app, *entity).seat.unwrap();
            assert_eq!(seat.mode, *mode);
            counts[seat.team] += 1;
            assert_eq!(
                app.world().get::<EntityLayerId>(*entity).unwrap().0,
                layers.arenas[mode.index()]
            );
        }
        assert_eq!(&counts[..*teams], vec![*size; *teams].as_slice());
        assert!(round(&app, *mode).queue.is_empty());
    }
}

#[test]
fn combat_checks_blocking_hurt_window_and_independent_matches() {
    let mut app = setup(true);
    let (first, mut attacker) = connect(&mut app, "First");
    let (second, mut victim) = connect(&mut app, "Second");
    let (third, mut outsider) = connect(&mut app, "Third");
    let (_, mut fourth) = connect(&mut app, "Fourth");
    queue(&mut attacker, Mode::Solo);
    queue(&mut victim, Mode::Solo);
    queue(&mut outsider, Mode::Doubles);
    queue(&mut fourth, Mode::Doubles);
    tick(&mut app, START_DELAY + 41);
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 0.5));
    move_player(&mut app, second, DVec3::new(0.5, 65.0, 1.5));
    move_player(&mut app, third, DVec3::new(0.5, 65.0, 0.5));

    let entity_id = app.world().get::<EntityId>(second).unwrap().get();
    victim.send(&PlayerInteractItemC2s {
        hand: Hand::Off,
        sequence: VarInt(1),
    });
    attack(&mut attacker, entity_id);
    attack(&mut outsider, entity_id);
    app.update();
    assert_eq!(player(&app, second).health, 17.0);

    victim.send(&PlayerActionC2s {
        action: PlayerAction::ReleaseUseItem,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(2),
    });
    attack(&mut attacker, entity_id);
    app.update();
    assert_eq!(player(&app, second).health, 15.0);
    attack(&mut attacker, entity_id);
    tick(&mut app, 9);
    assert_eq!(player(&app, second).health, 15.0);
    attack(&mut attacker, entity_id);
    app.update();
    assert_eq!(player(&app, second).health, 10.0);
}

/// Two players in a Solo match, with the tick already past spawn protection.
fn solo(app: &mut App) -> [(Entity, MockClientHelper, Base); 2] {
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
        let base = Mode::Solo.base(player(app, entity).seat.unwrap().team);
        (entity, client, base)
    })
}

fn give(app: &mut App, entity: Entity, slot: u16, item: ItemKind, count: i8) {
    let mut inventory = app.world_mut().get_mut::<Inventory>(entity).unwrap();
    inventory.set_slot(slot, ItemStack::new(item, count, None));
}

fn item(app: &App, entity: Entity, slot: u16) -> (ItemKind, i8) {
    let stack = app.world().get::<Inventory>(entity).unwrap().slot(slot);
    (stack.item, stack.count)
}

fn place(client: &mut MockClientHelper, hand: Hand, position: BlockPos, face: Direction) {
    client.send(&PlayerInteractBlockC2s {
        hand,
        position,
        face,
        cursor_pos: Vec3::splat(0.5),
        head_inside_block: false,
        sequence: VarInt(1),
    });
}

fn block(app: &App, pos: BlockPos) -> BlockState {
    arena_layer(app, Mode::Solo).block(pos).unwrap().state
}

/// The blocks and the player slots that the server sent since the last call.
fn corrections(client: &mut MockClientHelper) -> (Vec<BlockPos>, Vec<(i16, i8)>) {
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

#[test]
fn a_sneaking_player_can_bridge_from_an_edge() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    give(&mut app, first, 36, base.wool().0, 16);
    let [x, _, z] = base.spawn().map(|value| value.floor() as i32);
    let edge = BlockPos::new(x + 8, 64, z);
    let bridge = edge.get_in_direction(Direction::East);
    assert_eq!(block(&app, bridge), BlockState::AIR);
    // The center of the player hangs over the edge.
    move_player(
        &mut app,
        first,
        arena::feet(edge) + DVec3::new(0.75, 1.0, 0.0),
    );
    place(&mut client, Hand::Main, edge, Direction::East);
    app.update();
    assert_eq!(block(&app, bridge), base.wool().1);
    assert_eq!(item(&app, first, 36).1, 15);
}

#[test]
fn a_refused_block_returns_to_the_stack() {
    let mut app = setup(true);
    let [(first, mut client, base), (second, _, _)] = solo(&mut app);
    give(&mut app, first, 36, base.wool().0, 16);
    let [x, _, z] = base.spawn().map(|value| value.floor() as i32);
    let floor = BlockPos::new(x + 2, 64, z);
    let above = floor.get_in_direction(Direction::Up);
    move_player(&mut app, first, arena::feet(above));
    app.update();
    client.collect_received();
    client.clear_received();

    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(block(&app, above), BlockState::AIR);
    let (blocks, slots) = corrections(&mut client);
    assert!(blocks.contains(&above));
    assert_eq!(slots, [(36, 16)]);

    // Another player is in the way.
    move_player(&mut app, first, arena::feet(above) + DVec3::X * 2.0);
    move_player(&mut app, second, arena::feet(above) + DVec3::X * 0.7);
    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(block(&app, above), BlockState::AIR);
    assert_eq!(corrections(&mut client).1, [(36, 16)]);

    move_player(&mut app, second, arena::feet(above) + DVec3::X * 0.81);
    place(&mut client, Hand::Main, floor, Direction::Up);
    // Scrolling right after placing must not change which stack was used.
    client.send(&UpdateSelectedSlotC2s { slot: 1 });
    app.update();
    assert_eq!(block(&app, above), base.wool().1);
    assert_eq!(item(&app, first, 36).1, 15);
}

#[test]
fn any_wool_can_be_placed_from_either_hand() {
    let mut app = setup(true);
    let [(first, mut client, base), (_, _, enemy)] = solo(&mut app);
    give(&mut app, first, 45, enemy.wool().0, 2);
    let [x, _, z] = base.spawn().map(|value| value.floor() as i32);
    let floor = BlockPos::new(x + 2, 64, z);
    place(&mut client, Hand::Off, floor, Direction::Up);
    app.update();
    let placed = floor.get_in_direction(Direction::Up);
    assert_eq!(block(&app, placed), enemy.wool().1);
    assert_eq!(item(&app, first, 45).1, 1);
}

#[test]
fn blocks_break_as_fast_as_the_client_breaks_them() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    let [x, _, z] = base.spawn().map(|value| value.floor() as i32);
    let floor = BlockPos::new(x + 2, 64, z);
    let clay = floor.get_in_direction(Direction::Up);
    give(&mut app, first, 36, ItemKind::Terracotta, 1);
    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(block(&app, clay), BlockState::TERRACOTTA);

    // Only the top is visible past this block.
    let cover = clay.get_in_direction(Direction::West);
    let layer = app.world().resource::<Layers>().arenas[Mode::Solo.index()];
    let mut chunks = app.world_mut().get_mut::<ChunkLayer>(layer).unwrap();
    chunks.set_block(cover, BlockState::BLUE_WOOL);
    move_player(&mut app, first, arena::feet(clay) - DVec3::X * 2.0);
    give(&mut app, first, 36, ItemKind::DiamondPickaxe, 1);
    dig_block(&mut app, &mut client, clay);
    assert_eq!(block(&app, clay), BlockState::AIR);

    let [foot, head] = base.bed();
    move_player(&mut app, first, arena::feet(foot) + DVec3::Z);
    app.update();
    corrections(&mut client);
    dig_block(&mut app, &mut client, foot);
    let (blocks, _) = corrections(&mut client);
    assert!(blocks.contains(&foot) && blocks.contains(&head));
}

#[test]
fn hits_reach_as_far_as_the_client_allows() {
    let mut app = setup(true);
    let [(first, mut client, _), (second, _, _)] = solo(&mut app);
    let target = app.world().get::<EntityId>(second).unwrap().get();
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 0.5));
    for (distance, hits) in [(4.5, false), (3.29, true)] {
        move_player(&mut app, second, DVec3::new(0.5, 65.0, 0.5 + distance));
        attack(&mut client, target);
        app.update();
        let hurt = player(&app, second).health < STARTING_HEALTH;
        assert_eq!(hurt, hits, "{distance} blocks away");
    }
}

fn click(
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

fn thrown(app: &mut App) -> Vec<(DVec3, ItemKind, i8)> {
    let world = app.world_mut();
    let mut drops = world.query::<(&shop::Drop, &Position, &valence::entity::item::Stack)>();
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

#[test]
fn closing_a_window_returns_loose_items() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    let wool = base.wool().0;
    give(&mut app, first, 40, wool, 60);
    give(&mut app, first, 2, wool, 10);
    app.world_mut().get_mut::<CursorItem>(first).unwrap().0 =
        ItemStack::new(ItemKind::Obsidian, 3, None);
    client.send(&CloseHandledScreenC2s { window_id: 0 });
    app.update();
    assert_eq!(item(&app, first, 2).1.max(0), 0);
    assert_eq!(item(&app, first, 40), (wool, 64));
    let total: i32 = (9..45)
        .map(|slot| item(&app, first, slot))
        .filter(|(kind, _)| *kind == wool)
        .map(|(_, count)| i32::from(count))
        .sum();
    assert_eq!(total, 70);
    assert!((9..45).any(|slot| item(&app, first, slot) == (ItemKind::Obsidian, 3)));
    assert!(app.world().get::<CursorItem>(first).unwrap().0.is_empty());

    // Without room, the item lies on the ground instead.
    for slot in 9..45 {
        give(&mut app, first, slot, ItemKind::OakPlanks, 64);
    }
    app.world_mut().get_mut::<CursorItem>(first).unwrap().0 =
        ItemStack::new(ItemKind::Obsidian, 3, None);
    client.send(&CloseHandledScreenC2s { window_id: 0 });
    app.update();
    let drops = thrown(&mut app);
    assert_eq!(drops.len(), 1);
    assert_eq!((drops[0].1, drops[0].2), (ItemKind::Obsidian, 3));
}

#[test]
fn thrown_items_land_ahead_and_the_shield_comes_back() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    give(&mut app, first, 36, base.wool().0, 5);
    app.update();
    corrections(&mut client);
    let drop = |action| PlayerActionC2s {
        action,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(0),
    };
    client.send(&drop(PlayerAction::DropItem));
    app.update();
    // Clients until 1.12 wait for the new count.
    let frames = client.collect_received();
    assert_eq!(frames.first::<InventoryS2c>().slots[36].count, 4);
    let drops = thrown(&mut app);
    assert_eq!((drops[0].1, drops[0].2), (base.wool().0, 1));
    let position = app.world().get::<Position>(first).unwrap().0;
    assert!(drops[0].0.distance(position) > 1.9);

    // It stays there while its owner stands still, and can be fetched.
    tick(&mut app, 60);
    assert_eq!(item(&app, first, 36).1, 4);
    move_player(&mut app, first, drops[0].0);
    app.update();
    assert_eq!(item(&app, first, 36).1, 5);
    app.update();
    assert!(thrown(&mut app).is_empty());

    client.send(&click(&app, first, 45, 1, ClickMode::DropKey));
    app.update();
    assert_eq!(item(&app, first, 45), (ItemKind::Shield, 1));
    assert!(thrown(&mut app).is_empty());
}

#[test]
fn a_right_click_outside_the_window_drops_one_item() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    app.world_mut().get_mut::<CursorItem>(first).unwrap().0 =
        ItemStack::new(ItemKind::Obsidian, 3, None);
    let mut packet = click(&app, first, -999, 1, ClickMode::Click);
    packet.carried_item = ItemStack::new(ItemKind::Obsidian, 2, None);
    client.send(&packet);
    app.update();
    assert_eq!(app.world().get::<CursorItem>(first).unwrap().0.count, 2);
    assert_eq!(thrown(&mut app)[0].2, 1);
}

#[test]
fn shift_click_buys_and_uses_every_free_place() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    move_player(&mut app, first, arena::feet(base.shop(false)));
    for slot in 9..45 {
        give(&mut app, first, slot, ItemKind::OakPlanks, 64);
    }
    give(&mut app, first, 9, ItemKind::IronIngot, 8);
    give(&mut app, first, 20, base.wool().0, 55);
    give(&mut app, first, 38, base.wool().0, 57);
    command(&mut client, "shop");
    app.update();
    client.send(&click(&app, first, 0, 0, ClickMode::ShiftClick));
    app.update();
    assert_eq!(item(&app, first, 38), (base.wool().0, 64));
    assert_eq!(item(&app, first, 20), (base.wool().0, 64));
    assert_eq!(item(&app, first, 9), (ItemKind::IronIngot, 4));
}

/// The sounds a client got since the last call, and the blocks it saw break.
fn heard(client: &mut MockClientHelper) -> Vec<String> {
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

#[test]
fn players_hear_what_happens_but_nothing_twice() {
    let mut app = setup(true);
    let [(first, mut client, base), (second, mut other, enemy)] = solo(&mut app);
    // Away from the forges.
    let floor = BlockPos::new(0, 64, 6);
    let wool = floor.get_in_direction(Direction::Up);
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 9.5));
    move_player(&mut app, second, DVec3::new(2.5, 65.0, 9.5));
    give(&mut app, first, 36, base.wool().0, 1);
    tick(&mut app, 2);
    heard(&mut client);
    heard(&mut other);

    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(heard(&mut client), [""; 0]);
    assert_eq!(heard(&mut other), ["block.wool.place"]);

    client.send(&PlayerActionC2s {
        action: PlayerAction::StartDestroyBlock,
        position: wool,
        direction: Direction::Up,
        sequence: VarInt(2),
    });
    tick(&mut app, 12);
    client.send(&PlayerActionC2s {
        action: PlayerAction::StopDestroyBlock,
        position: wool,
        direction: Direction::Up,
        sequence: VarInt(3),
    });
    app.update();
    assert_eq!(heard(&mut client), [""; 0]);
    assert_eq!(heard(&mut other), ["event 2001"]);

    let target = app.world().get::<EntityId>(second).unwrap().get();
    move_player(&mut app, second, DVec3::new(1.5, 65.0, 9.5));
    attack(&mut client, target);
    app.update();
    assert_eq!(heard(&mut client), ["entity.player.hurt"]);
    assert_eq!(heard(&mut other), [""; 0]);

    move_player(&mut app, first, arena::feet(enemy.bed()[0]) + DVec3::Z);
    dig_block(&mut app, &mut client, enemy.bed()[0]);
    assert_eq!(heard(&mut client), ["entity.ender_dragon.growl"]);
    assert_eq!(
        heard(&mut other),
        ["event 2001", "entity.ender_dragon.growl"]
    );

    move_player(&mut app, first, arena::feet(base.shop(false)));
    command(&mut client, "buy wool");
    app.update();
    give(&mut app, first, 9, ItemKind::IronIngot, 4);
    command(&mut client, "buy wool");
    app.update();
    let sounds = ["entity.villager.no", "entity.experience_orb.pickup"];
    assert_eq!(heard(&mut client), sounds);

    let drop = PlayerActionC2s {
        action: PlayerAction::DropAllItems,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(0),
    };
    give(&mut app, first, 36, ItemKind::Obsidian, 3);
    client.send(&drop);
    app.update();
    let [(landed, _, _)] = thrown(&mut app)[..] else {
        panic!("one item on the ground");
    };
    tick(&mut app, 45);
    heard(&mut client);
    heard(&mut other);
    move_player(&mut app, first, landed);
    app.update();
    assert!(heard(&mut client).contains(&"pickup x3 own true".to_owned()));
    assert!(heard(&mut other).contains(&"pickup x3 own false".to_owned()));
}

#[test]
fn a_match_starts_and_ends_with_a_sound() {
    let mut app = setup(true);
    let players = ["First", "Second"].map(|name| connect(&mut app, name));
    let [(_, mut first), (_, mut second)] = players;
    queue(&mut first, Mode::Solo);
    queue(&mut second, Mode::Solo);
    tick(&mut app, START_DELAY + 3);
    let mut expected = vec!["block.note_block.hat"; 5];
    expected.push("entity.player.levelup");
    assert_eq!(heard(&mut first), expected);
    assert_eq!(heard(&mut second), expected);

    command(&mut second, "lobby");
    tick(&mut app, 3);
    assert_eq!(heard(&mut first), ["entity.player.levelup"]);
    assert_eq!(heard(&mut second), [""; 0]);
}

#[test]
fn every_chunk_that_players_reach_is_surrounded_by_chunks() {
    let mut app = setup(true);
    tick(&mut app, 1);
    for mode in Mode::ALL {
        let layer = arena_layer(&app, mode);
        for x in (-80..=80).step_by(8) {
            for z in (-80..=80).step_by(8) {
                if !arena::buildable(BlockPos::new(x, 65, z)) {
                    continue;
                }
                let middle = ChunkPos::from(BlockPos::new(x, 65, z));
                for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz))) {
                    let near = ChunkPos::new(middle.x + dx, middle.z + dz);
                    assert!(layer.chunk(near).is_some(), "{mode:?}: no {near:?}");
                }
            }
        }
    }
}
