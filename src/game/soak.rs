//! Eight players who do anything at any time, on an included map. Nothing may
//! panic, and nothing may stay behind when they are gone.

use std::time::{Duration, Instant};

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use super::matches::Maps;
use super::physics;
use super::support::*;

const PLAYERS: usize = 8;
const GOODS: [ItemKind; 14] = [
    ItemKind::RedWool,
    ItemKind::EndStone,
    ItemKind::Tnt,
    ItemKind::FireCharge,
    ItemKind::EnderPearl,
    ItemKind::Egg,
    ItemKind::Snowball,
    ItemKind::Bow,
    ItemKind::Arrow,
    ItemKind::WaterBucket,
    ItemKind::Sponge,
    ItemKind::Chest,
    ItemKind::IronGolemSpawnEgg,
    ItemKind::GoldenApple,
];
const BUYS: [&str; 10] = [
    "wool",
    "iron_sword",
    "pickaxe",
    "axe",
    "iron_armor",
    "protection",
    "haste",
    "forge",
    "alarm_trap",
    "speed",
];

/// Entities that are not on their way out.
fn entities(app: &mut App) -> usize {
    let world = app.world_mut();
    let mut all = world.query_filtered::<Entity, Without<Despawned>>();
    all.iter(world).count()
}

fn act(app: &mut App, rng: &mut StdRng, players: &mut [(Entity, MockClientHelper)], who: usize) {
    let (entity, _) = players[who];
    let other = players[rng.gen_range(0..players.len())].0;
    let near = |app: &App, entity| app.world().get::<Position>(entity).map(|p| p.0);
    let Some(here) = near(app, entity) else {
        return;
    };
    let block = physics::cell(
        here + DVec3::new(
            rng.gen_range(-3.0..3.0),
            rng.gen_range(-1.5..2.0),
            rng.gen_range(-3.0..3.0),
        ),
    );
    let face = [Direction::Up, Direction::North, Direction::East][rng.gen_range(0..3)];
    let hand = if rng.gen_bool(0.9) {
        Hand::Main
    } else {
        Hand::Off
    };
    let alive = player(app, entity).life == Life::Alive;
    match rng.gen_range(0..100) {
        // Walks, sometimes to someone else.
        0..=29 if alive => {
            let step = DVec3::new(rng.gen_range(-0.4..0.4), 0.0, rng.gen_range(-0.4..0.4));
            let to = match near(app, other) {
                Some(there) if rng.gen_bool(0.1) => there + step,
                _ => here + step,
            };
            move_player(app, entity, to);
            let mut look = app.world_mut().get_mut::<Look>(entity).unwrap();
            (look.yaw, look.pitch) = (rng.gen_range(-180.0..180.0), rng.gen_range(-60.0..60.0));
        }
        30..=44 => {
            if let Some(id) = app.world().get::<EntityId>(other) {
                attack(&mut players[who].1, id.get());
            }
        }
        45..=54 => place(&mut players[who].1, hand, block, face),
        55..=64 => players[who].1.send(&PlayerInteractItemC2s {
            hand,
            sequence: VarInt(1),
        }),
        65..=72 => {
            let action = [
                PlayerAction::StartDestroyBlock,
                PlayerAction::StopDestroyBlock,
                PlayerAction::ReleaseUseItem,
                PlayerAction::DropItem,
                PlayerAction::DropAllItems,
                PlayerAction::SwapItemWithOffhand,
            ][rng.gen_range(0..6)];
            players[who].1.send(&PlayerActionC2s {
                action,
                position: block,
                direction: face,
                sequence: VarInt(1),
            });
        }
        73..=80 => players[who].1.send(&UpdateSelectedSlotC2s {
            slot: rng.gen_range(0..9),
        }),
        81..=88 if alive => {
            let kind = GOODS[rng.gen_range(0..GOODS.len())];
            let slot = rng.gen_range(37..45);
            give(app, entity, slot, kind, rng.gen_range(1..=kind.max_stack()));
        }
        89..=92 => {
            let buy = format!("buy {}", BUYS[rng.gen_range(0..BUYS.len())]);
            give(app, entity, 9, ItemKind::Diamond, 32);
            give(app, entity, 10, ItemKind::GoldIngot, 32);
            command(&mut players[who].1, &buy);
        }
        93 => command(&mut players[who].1, "shop"),
        94 => players[who].1.send(&CloseHandledScreenC2s { window_id: 1 }),
        95 if rng.gen_bool(0.1) => command(&mut players[who].1, "lobby"),
        // Falls out of the world.
        96 if alive && rng.gen_bool(0.2) => {
            move_player(app, entity, here.with_y(-100.0));
        }
        // Disconnects, and is back a little later.
        97 if rng.gen_bool(0.2) => {
            app.world_mut().entity_mut(entity).insert(Despawned);
            tick(app, 2);
            players[who] = connect(app, &format!("Player{who}"));
        }
        98 => {
            let mode = [Mode::Solo, Mode::Doubles][rng.gen_range(0..2)];
            if player(app, entity).life == Life::Lobby {
                queue(&mut players[who].1, mode);
            }
        }
        _ => {}
    }
}

fn soak(seed: u64, ticks: usize) -> Vec<Duration> {
    let mut app = setup(true);
    let maps = crate::maps::included().into_iter().filter_map(|r| r.map);
    app.insert_resource(Maps(maps.collect()));
    record::<signals::PlayerDied>(&mut app);
    record::<signals::ProjectileLanded>(&mut app);
    record::<signals::Exploded>(&mut app);
    record::<signals::BlockPlaced>(&mut app);
    record::<signals::PlayerRejoined>(&mut app);
    record::<signals::MatchEnded>(&mut app);
    tick(&mut app, 5);
    let empty = entities(&mut app);
    let mut rng = StdRng::seed_from_u64(seed);
    let mut players: Vec<_> = (0..PLAYERS)
        .map(|index| connect(&mut app, &format!("Player{index}")))
        .collect();
    for (_, client) in &mut players {
        queue(client, Mode::Solo);
    }
    tick(&mut app, START_DELAY + 5);
    let mut times = Vec::with_capacity(ticks);
    for step in 0..ticks {
        for who in 0..PLAYERS {
            if rng.gen_bool(0.5) {
                act(&mut app, &mut rng, &mut players, who);
            }
        }
        let start = Instant::now();
        app.update();
        times.push(start.elapsed());
        for (entity, client) in &mut players {
            client.collect_received();
            client.clear_received();
            let health = player(&app, *entity).health;
            assert!((0.0..=20.0).contains(&health), "step {step}: {health}");
            let inventory = app.world().get::<Inventory>(*entity).unwrap();
            for stack in inventory.slots().filter(|stack| !stack.is_empty()) {
                let most = stack.item.max_stack();
                assert!(stack.count <= most, "step {step}: {stack:?}");
            }
        }
    }
    // It is only worth something if it did something.
    let done = [
        recorded::<signals::PlayerDied>(&app).len(),
        recorded::<signals::ProjectileLanded>(&app).len(),
        recorded::<signals::Exploded>(&app).len(),
        recorded::<signals::BlockPlaced>(&app).len(),
        recorded::<signals::PlayerRejoined>(&app).len(),
    ];
    let ended = recorded::<signals::MatchEnded>(&app).len();
    println!("deaths, landed, blasts, placed, rejoined: {done:?}, matches ended: {ended}");
    assert!(done.iter().all(|&count| count > 0), "{done:?}");
    for (entity, _) in &players {
        app.world_mut().entity_mut(*entity).insert(Despawned);
    }
    // Seats are kept for a while, then the matches end and go.
    app.world_mut()
        .resource_mut::<Gameplay>()
        .rounds
        .rejoin_ticks = 1;
    tick(&mut app, 3600 + RESET_DELAY + 40);
    let mut matches = app.world_mut().query::<&Match>();
    assert_eq!(matches.iter(app.world()).count(), 0);
    assert_eq!(entities(&mut app), empty, "something stays behind");
    times
}

#[test]
fn eight_players_do_anything_and_leave_nothing_behind() {
    soak(1, 1500);
}

/// `cargo test --release --bin rustbed soak -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn soak_time_of_a_tick() {
    let mut times: Vec<_> = (2..6).flat_map(|seed| soak(seed, 6000)).collect();
    times.sort();
    let count = times.len();
    let mean = times.iter().sum::<Duration>() / count as u32;
    println!(
        "mean {mean:?}, p95 {:?}, p99 {:?}, worst {:?}",
        times[count * 95 / 100],
        times[count * 99 / 100],
        times[count - 1]
    );
}
