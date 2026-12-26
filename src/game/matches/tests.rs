use std::sync::Arc;

use crate::game::queue::JoinQueue;
use crate::game::signals::MatchEnded;
use crate::game::support::*;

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
    let team = base_of(Mode::Solo, player(&app, first).seat().unwrap().team);
    let enemy = base_of(Mode::Solo, player(&app, second).seat().unwrap().team);
    assert_ne!(team.index, enemy.index);
    assert_eq!(
        app.world().get::<GameMode>(first),
        Some(&GameMode::Survival)
    );

    move_player(&mut app, first, arena::feet(team.forge));
    // Four seconds, and the moment the last one lies there.
    tick(&mut app, 92);
    assert_eq!(
        app.world().get::<Inventory>(first).unwrap().slot(37).count,
        4
    );
    move_player(&mut app, first, arena::feet(team.keeper(false)));
    first_client.collect_received();
    first_client.clear_received();
    open_shop(&mut app, first, false);
    app.update();
    let menu = first_client.collect_received();
    let menu = menu.first::<InventoryS2c<'_>>();
    assert_ne!(menu.window_id, 0);
    assert!(app.world().get::<OpenInventory>(first).is_some());
    first_client.send(&ClickSlotC2s {
        window_id: menu.window_id,
        state_id: menu.state_id,
        slot_idx: 19,
        button: 0,
        mode: ClickMode::Click,
        slot_changes: Cow::Borrowed(&[SlotChange {
            idx: 19,
            stack: ItemStack::EMPTY,
        }]),
        carried_item: menu.slots[19].clone(),
    });
    app.update();
    let inventory = app.world().get::<Inventory>(first).unwrap();
    // The iron is spent first, so the wool takes its place.
    assert_eq!(inventory.slot(37).item, team.wool().0);
    assert_eq!(inventory.slot(37).count, 16);

    move_player(&mut app, first, arena::feet(team.keeper(true)));
    app.world_mut()
        .get_mut::<Inventory>(first)
        .unwrap()
        .set_slot(10, ItemStack::new(ItemKind::Diamond, 5, None));
    buy(&mut app, first, "forge");
    buy(&mut app, first, "forge");
    app.update();
    assert!(round(&app, Mode::Solo).teams[team.index].upgrades.forge == 1);
    assert_eq!(
        app.world().get::<Inventory>(first).unwrap().slot(10).count,
        3
    );

    let edge = team
        .forge
        .get_in_direction(Direction::Down)
        .get_in_direction(Direction::West);
    let bridge = edge.get_in_direction(Direction::Up);
    move_player(&mut app, first, arena::feet(bridge) + DVec3::Z);
    first_client.send(&UpdateSelectedSlotC2s { slot: 1 });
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
        DVec3::from(enemy.spawn)
    );
    assert_eq!(player(&app, second).life, Life::Alive);

    let [own_bed, _] = team.bed_blocks();
    move_player(&mut app, first, arena::feet(own_bed) + DVec3::Z);
    dig_block(&mut app, &mut first_client, own_bed);
    assert!(round(&app, Mode::Solo).teams[team.index].bed);
    let [enemy_foot, enemy_head] = enemy.bed_blocks();
    let cover = enemy_foot.get_in_direction(Direction::South);
    set_block(&mut app, Mode::Solo, cover, BlockState::BLUE_WOOL);
    move_player(&mut app, first, arena::feet(enemy_foot) + DVec3::Z * 2.0);
    dig_block(&mut app, &mut first_client, enemy_foot);
    assert!(round(&app, Mode::Solo).teams[enemy.index].bed);
    set_block(&mut app, Mode::Solo, cover, BlockState::AIR);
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

    move_player(&mut app, first, DVec3::from(enemy.spawn) + DVec3::Z);
    first_client.send(&UpdateSelectedSlotC2s { slot: 0 });
    let target = app.world().get::<EntityId>(second).unwrap().get();
    tick(&mut app, 40);
    // One hit more than the damage alone needs, as health comes back.
    for _ in 0..7 {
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
    let finished = match_of(&app, Mode::Solo);
    tick(&mut app, RESET_DELAY + 1);
    assert!(app.world().get::<CursorItem>(first).unwrap().0.is_empty());
    assert!(app.world().get::<OpenInventory>(first).is_none());
    assert_eq!(
        app.world().get::<Position>(first).unwrap().0,
        DVec3::from(LOBBY)
    );

    // The world is gone, and the next match starts on a fresh map.
    tick(&mut app, 3);
    assert!(app.world().get_entity(finished).is_none());
    queue(&mut first_client, Mode::Solo);
    app.update();
    assert_eq!(round(&app, Mode::Solo).phase, Phase::Waiting);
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
            let (entity, mut client) = connect(&mut app, &format!("P{}_{i}", mode.short()));
            queue(&mut client, mode);
            group.push((entity, client));
        }
        groups.push((mode, teams, size, group));
    }
    app.update();
    tick(&mut app, START_DELAY);
    let mut worlds = std::collections::HashSet::new();
    for (mode, teams, size, group) in &groups {
        let id = match_of(&app, *mode);
        worlds.insert(id);
        let game = round(&app, *mode);
        assert!(game.playing());
        assert_eq!(game.roster.len(), teams * size);
        let mut counts = [0; 8];
        for (entity, _) in group {
            let seat = player(&app, *entity).seat().unwrap();
            assert_eq!(seat.id, id);
            counts[seat.team] += 1;
            assert_eq!(app.world().get::<EntityLayerId>(*entity).unwrap().0, id);
        }
        assert_eq!(&counts[..*teams], vec![*size; *teams].as_slice());
    }
    assert_eq!(worlds.len(), 5);
}

#[test]
fn every_chunk_that_players_reach_is_surrounded_by_chunks() {
    let mut app = setup(true);
    tick(&mut app, 1);
    for &mode in Mode::all() {
        let id = matches::create(app.world_mut(), mode);
        let map = app.world().get::<Match>(id).unwrap().map.clone();
        let layer = app.world().get::<ChunkLayer>(id).unwrap();
        for x in (-80..=80).step_by(8) {
            for z in (-80..=80).step_by(8) {
                if !map.build.contains(BlockPos::new(x, 65, z)) {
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

#[test]
fn several_matches_of_one_mode_run_side_by_side() {
    let mut app = setup(true);
    leaving_is_final(&mut app);
    let [(first, mut first_client, _), (second, _, _)] = solo(&mut app);
    let running = match_of(&app, Mode::Solo);
    let [(third, mut third_client), (fourth, mut fourth_client)] =
        ["Third", "Fourth"].map(|name| connect(&mut app, name));
    queue(&mut third_client, Mode::Solo);
    queue(&mut fourth_client, Mode::Solo);
    tick(&mut app, START_DELAY + 3);
    let other = player(&app, third).seat().unwrap().id;
    assert_ne!(other, running);
    assert_eq!(player(&app, fourth).seat().unwrap().id, other);
    for entity in [first, second] {
        assert_eq!(player(&app, entity).seat().unwrap().id, running);
    }

    // One ends without touching the other.
    command(&mut first_client, "lobby");
    tick(&mut app, RESET_DELAY + 5);
    assert!(app.world().get_entity(running).is_none());
    assert!(app.world().get::<Match>(other).unwrap().playing());
    assert_eq!(player(&app, third).life, Life::Alive);
    assert_eq!(player(&app, second).life, Life::Lobby);
}

#[test]
fn a_full_match_makes_the_next_player_start_another() {
    let mut app = setup(false);
    let players: Vec<_> = (0..9)
        .map(|index| {
            let (entity, mut client) = connect(&mut app, &format!("P{index}"));
            queue(&mut client, Mode::Solo);
            (entity, client)
        })
        .collect();
    tick(&mut app, 3);
    let joined: Vec<_> = players
        .iter()
        .map(|(entity, _)| player(&app, *entity).match_id.unwrap())
        .collect();
    assert!(joined[..8].iter().all(|id| *id == joined[0]), "{joined:?}");
    assert_ne!(joined[8], joined[0]);
}

#[test]
fn a_chosen_map_is_the_one_played() {
    let mut app = setup(true);
    let mut copy = arena::maps().swap_remove(0);
    copy.name = "other".into();
    app.world_mut()
        .resource_mut::<matches::Maps>()
        .0
        .push(std::sync::Arc::new(copy));
    let [(first, mut first_client), (second, _)] =
        ["First", "Second"].map(|name| connect(&mut app, name));
    queue(&mut first_client, Mode::Solo);
    app.update();
    app.world_mut().send_event(crate::game::queue::JoinQueue {
        player: second,
        mode: Mode::Solo,
        map: Some("other".into()),
    });
    app.update();
    let id = |entity| player(&app, entity).match_id.unwrap();
    assert_ne!(id(first), id(second));
    let map = |entity| {
        app.world()
            .get::<Match>(id(entity))
            .unwrap()
            .map
            .name
            .clone()
    };
    assert_eq!((map(first), map(second)), ("eight".into(), "other".into()));
}

#[test]
fn matches_leave_nothing_behind() {
    let mut app = setup(true);
    leaving_is_final(&mut app);
    let [(first, mut first_client), (_, mut second_client)] =
        ["First", "Second"].map(|name| connect(&mut app, name));
    tick(&mut app, 3);
    let mut counts = Vec::new();
    for _ in 0..8 {
        queue(&mut first_client, Mode::Solo);
        queue(&mut second_client, Mode::Solo);
        // Long enough for generators to drop something.
        tick(&mut app, START_DELAY + 90);
        assert!(app
            .world()
            .get::<Match>(match_of(&app, Mode::Solo))
            .is_some());
        command(&mut first_client, "lobby");
        tick(&mut app, RESET_DELAY + 6);
        assert_eq!(player(&app, first).life, Life::Lobby);
        first_client.clear_received();
        second_client.clear_received();
        counts.push(app.world().entities().len());
    }
    assert!(counts.iter().all(|count| *count == counts[0]), "{counts:?}");
}

#[test]
fn queued_players_wait_on_a_platform_until_the_start() {
    let mut app = setup(true);
    let (first, mut first_client) = connect(&mut app, "First");
    queue(&mut first_client, Mode::Solo);
    tick(&mut app, 3);
    let id = match_of(&app, Mode::Solo);
    let spawn = DVec3::from(round(&app, Mode::Solo).map.waiting_spawn);
    // A shop and an upgrade keeper at each of the eight bases.
    let world = app.world();
    let keepers = world
        .iter_entities()
        .filter(|entity| {
            entity.contains::<crate::game::npc::Npc>()
                && entity.get::<EntityLayerId>().is_some_and(|at| at.0 == id)
        })
        .count();
    assert_eq!(keepers, 16);
    let floor = BlockPos::new(0, 100, 0);
    assert_eq!(player(&app, first).life, Life::Waiting);
    assert_eq!(app.world().get::<EntityLayerId>(first).unwrap().0, id);
    assert_eq!(app.world().get::<Position>(first).unwrap().0, spawn);
    assert_eq!(
        app.world().get::<GameMode>(first),
        Some(&GameMode::Adventure)
    );
    assert!(!arena_layer(&app, Mode::Solo)
        .block(floor)
        .unwrap()
        .state
        .is_air());

    move_player(&mut app, first, spawn - DVec3::Y * 30.0);
    app.update();
    assert_eq!(app.world().get::<Position>(first).unwrap().0, spawn);
    assert_eq!(player(&app, first).health, STARTING_HEALTH);

    let (_, mut second_client) = connect(&mut app, "Second");
    queue(&mut second_client, Mode::Solo);
    tick(&mut app, START_DELAY + 3);
    assert_eq!(player(&app, first).life, Life::Alive);
    assert!(arena_layer(&app, Mode::Solo)
        .block(floor)
        .unwrap()
        .state
        .is_air());
}

#[test]
fn leaving_the_waiting_area_returns_to_the_lobby_and_removes_the_match() {
    let mut app = setup(true);
    let (first, mut client) = connect(&mut app, "First");
    queue(&mut client, Mode::Solo);
    tick(&mut app, 3);
    let id = match_of(&app, Mode::Solo);
    command(&mut client, "lobby");
    tick(&mut app, 6);
    assert_eq!(player(&app, first).life, Life::Lobby);
    assert!(app.world().get_entity(id).is_none());
}

#[test]
fn a_match_reports_what_happens_in_it() {
    let mut app = setup(true);
    record::<signals::MatchCreated>(&mut app);
    record::<signals::PlayerJoinedMatch>(&mut app);
    record::<signals::MatchStarted>(&mut app);
    record::<signals::PlayerHurt>(&mut app);
    record::<signals::PlayerDied>(&mut app);
    record::<signals::PlayerRespawned>(&mut app);
    record::<signals::BedBroken>(&mut app);
    record::<signals::TeamEliminated>(&mut app);
    record::<signals::MatchEnded>(&mut app);
    record::<signals::PlayerLeft>(&mut app);
    let [(first, mut client, base), (second, _, enemy)] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    assert_eq!(recorded::<signals::MatchCreated>(&app).len(), 1);
    assert_eq!(recorded::<signals::PlayerJoinedMatch>(&app).len(), 2);
    assert_eq!(recorded::<signals::MatchStarted>(&app).len(), 1);

    // A hit, then a fall into the void, which counts for the one who hit.
    let target = app.world().get::<EntityId>(second).unwrap().get();
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 9.5));
    move_player(&mut app, second, DVec3::new(1.5, 65.0, 9.5));
    attack(&mut client, target);
    app.update();
    move_player(&mut app, second, DVec3::new(30.0, 30.0, 0.0));
    app.update();
    let hurt = recorded::<signals::PlayerHurt>(&app);
    // 5, less what leather armor holds back.
    assert_eq!(hurt[0].attacker, Some(first));
    assert!((hurt[0].amount - 3.6).abs() < 0.001);
    assert!((hurt[1].amount - 16.4).abs() < 0.001 && hurt[1].lethal);
    let died = recorded::<signals::PlayerDied>(&app);
    assert_eq!((died[0].victim, died[0].killer), (second, Some(first)));
    assert!(!died[0].final_kill && died[0].assists.is_empty());
    tick(&mut app, RESPAWN_DELAY);
    assert_eq!(recorded::<signals::PlayerRespawned>(&app)[0].player, second);

    move_player(&mut app, first, arena::feet(enemy.bed.foot) + DVec3::Z);
    dig_block(&mut app, &mut client, enemy.bed.foot);
    let bed = &recorded::<signals::BedBroken>(&app)[0];
    assert_eq!((bed.team, bed.breaker), (enemy.index, first));

    move_player(&mut app, second, DVec3::new(30.0, 30.0, 0.0));
    app.update();
    assert!(recorded::<signals::PlayerDied>(&app)[1].final_kill);
    assert_eq!(
        recorded::<signals::TeamEliminated>(&app)[0].team,
        enemy.index
    );
    let ended = &recorded::<signals::MatchEnded>(&app)[0];
    assert_eq!((ended.id, ended.winner), (id, Some(base.index)));
    assert_eq!(ended.players.len(), 2);

    command(&mut client, "lobby");
    tick(&mut app, 2);
    assert_eq!(recorded::<signals::PlayerLeft>(&app)[0].player, first);
}

/// Modes of a host, on an included map with two bases.
#[test]
fn own_modes_are_played_from_the_queue_to_the_result() {
    for (id, size) in [("1v1", 1), ("2v2", 2)] {
        let spec = format!("id = \"{id}\"\nname = \"{id}\"\nteams = 2\nplayers = {size}");
        let mode = Mode::of(&toml::from_str(&spec).unwrap());
        let mut app = setup(false);
        leaving_is_final(&mut app);
        let maps = crate::maps::included().into_iter();
        let mut maps = maps.filter_map(|report| report.map);
        let map = maps.find(|map| map.bases.len() == 2).unwrap();
        let map = crate::map::Map {
            modes: vec![mode],
            ..Arc::unwrap_or_clone(map)
        };
        app.insert_resource(matches::Maps(vec![Arc::new(map)]));
        record::<MatchEnded>(&mut app);
        let mut players = Vec::new();
        for number in 0..2 * size {
            let (player, client) = connect(&mut app, &format!("P{number}"));
            app.world_mut().send_event(JoinQueue {
                player,
                mode,
                map: None,
            });
            tick(&mut app, 2);
            players.push((player, client));
        }
        // Full, so it starts.
        tick(&mut app, 10 * 20 + 60);
        let match_id = player(&app, players[0].0).match_id.unwrap();
        let game = app.world().get::<Match>(match_id).unwrap();
        assert!(game.playing() && game.teams.len() == 2, "{id}");
        let teams = players.iter().map(|(p, _)| player(&app, *p).team.unwrap());
        let teams: Vec<_> = teams.collect();
        for team in 0..2 {
            assert_eq!(teams.iter().filter(|t| **t == team).count(), size, "{id}");
        }
        for (index, (_, client)) in players.iter_mut().enumerate() {
            if teams[index] == 1 {
                command(client, "lobby");
            }
        }
        tick(&mut app, 5);
        let ended = recorded::<MatchEnded>(&app);
        assert_eq!(ended.len(), 1, "{id}");
        assert_eq!(ended[0].winner, Some(0), "{id}");
    }
}
