use super::*;
use valence::entity::EntityId;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::{
    CommandExecutionC2s, GameJoinS2c, PlayerActionC2s, PlayerInteractBlockC2s,
    PlayerInteractEntityC2s, UpdateSelectedSlotC2s,
};
use valence::protocol::{Bounded, FixedBitSet};
use valence::testing::{self, MockClientHelper};

fn tick(app: &mut App, count: i64) {
    for _ in 0..count {
        app.update();
    }
}

fn layer(app: &mut App) -> &ChunkLayer {
    let world = app.world_mut();
    let mut layers = world.query::<&ChunkLayer>();
    layers.single(world)
}

fn move_player(app: &mut App, entity: Entity, position: DVec3) {
    app.world_mut()
        .get_mut::<Position>(entity)
        .unwrap()
        .set(position);
}

fn dig_block(client: &mut MockClientHelper, pos: BlockPos) {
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
    }
}

#[test]
fn two_clients_play_a_round_and_start_a_rematch() {
    let mut app = App::new();
    testing::add_plugins(&mut app);
    app.add_plugins(GamePlugin);
    let (first, mut first_client) = testing::create_mock_client("First");
    let (second, mut second_client) = testing::create_mock_client("Second");
    let first = app.world_mut().spawn(first).id();
    let second = app.world_mut().spawn(second).id();
    app.update();

    for client in [&mut first_client, &mut second_client] {
        client.collect_received().assert_count::<GameJoinS2c<'_>>(1);
        client.clear_received();
    }
    tick(&mut app, START_DELAY);
    assert_eq!(
        app.world().get::<GameMode>(first),
        Some(&GameMode::Survival)
    );
    let team = app.world().get::<Player>(first).unwrap().team.unwrap();
    let enemy = app.world().get::<Player>(second).unwrap().team.unwrap();
    assert_ne!(team, enemy);

    let shop = team.shop();
    let bridge = shop.get_in_direction(Direction::Up);
    move_player(
        &mut app,
        first,
        arena::center(shop) + DVec3::new(0.0, 0.5, 1.0),
    );
    tick(&mut app, 80);
    assert_eq!(app.world().get::<Player>(first).unwrap().coins, 4);
    first_client.send(&CommandExecutionC2s {
        command: Bounded("buy wool"),
        timestamp: 0,
        salt: 0,
        argument_signatures: Vec::new(),
        message_count: VarInt(0),
        acknowledgement: FixedBitSet([0; 3]),
    });
    app.update();
    assert_eq!(app.world().get::<Player>(first).unwrap().coins, 0);
    assert_eq!(
        app.world().get::<Inventory>(first).unwrap().slot(37).count,
        32
    );

    first_client.send(&UpdateSelectedSlotC2s { slot: 1 });
    app.update();
    first_client.send(&PlayerInteractBlockC2s {
        hand: Hand::Main,
        position: shop,
        face: Direction::Up,
        cursor_pos: Vec3::splat(0.5),
        head_inside_block: false,
        sequence: VarInt(1),
    });
    app.update();
    assert_eq!(layer(&mut app).block(bridge).unwrap().state, team.wool().1);
    assert_eq!(
        app.world().get::<Inventory>(first).unwrap().slot(37).count,
        31
    );

    move_player(&mut app, second, DVec3::new(0.0, 49.0, 0.0));
    app.update();
    assert_eq!(
        app.world().get::<Position>(second).unwrap().0,
        DVec3::from(enemy.spawn())
    );
    assert!(app.world().get::<Player>(second).unwrap().alive);

    let [own_bed, _] = team.bed();
    move_player(&mut app, first, arena::center(own_bed) + DVec3::Z);
    dig_block(&mut first_client, own_bed);
    app.update();
    assert!(app.world().resource::<Round>().beds[team.index()]);

    let [enemy_foot, enemy_head] = enemy.bed();
    move_player(&mut app, first, arena::center(enemy_foot) + DVec3::Z);
    dig_block(&mut first_client, enemy_foot);
    app.update();
    assert!(!app.world().resource::<Round>().beds[enemy.index()]);
    assert_eq!(
        layer(&mut app).block(enemy_head).unwrap().state,
        BlockState::AIR
    );

    let target_id = app.world().get::<EntityId>(second).unwrap().get();
    let fight_position = DVec3::from(enemy.spawn());
    move_player(&mut app, first, fight_position + DVec3::Z);
    first_client.send(&UpdateSelectedSlotC2s { slot: 0 });
    tick(&mut app, 40);
    for _ in 0..5 {
        first_client.send(&PlayerInteractEntityC2s {
            entity_id: VarInt(target_id),
            interact: EntityInteraction::Attack,
            sneaking: false,
        });
        tick(&mut app, 12);
    }
    assert!(!app.world().get::<Player>(second).unwrap().alive);
    assert!(matches!(
        app.world().resource::<Round>().phase,
        Phase::Results { .. }
    ));

    app.world_mut().get_mut::<CursorItem>(first).unwrap().0 =
        ItemStack::new(ItemKind::StoneSword, 1, None);
    tick(&mut app, RESET_DELAY);
    assert!(app.world().get::<CursorItem>(first).unwrap().0.is_empty());
    assert_eq!(
        layer(&mut app).block(bridge).unwrap().state,
        BlockState::AIR
    );
    assert_ne!(
        layer(&mut app).block(enemy_head).unwrap().state,
        BlockState::AIR
    );
    assert_eq!(
        app.world().get::<Position>(first).unwrap().0,
        DVec3::from(LOBBY)
    );

    tick(&mut app, START_DELAY + 1);
    assert!(matches!(
        app.world().resource::<Round>().phase,
        Phase::Playing { .. }
    ));
    assert_eq!(
        app.world().get::<Inventory>(first).unwrap().slot(37).count,
        WOOL_PER_PURCHASE
    );
}

#[test]
fn lobby_countdown_stops_when_a_player_disconnects() {
    let mut app = App::new();
    testing::add_plugins(&mut app);
    app.add_plugins(GamePlugin);
    let (first, _) = testing::create_mock_client("First");
    let (second, _) = testing::create_mock_client("Second");
    app.world_mut().spawn(first);
    let second = app.world_mut().spawn(second).id();
    app.update();
    assert!(matches!(
        app.world().resource::<Round>().phase,
        Phase::Lobby { starts_at: Some(_) }
    ));
    app.world_mut().entity_mut(second).insert(Despawned);
    tick(&mut app, START_DELAY + 1);
    assert_eq!(
        app.world().resource::<Round>().phase,
        Phase::Lobby { starts_at: None }
    );
}
