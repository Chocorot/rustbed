use std::collections::BTreeMap;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use super::{Chest, Owner};
use crate::game::combat::{Cause, Hurt};
use crate::game::items;
use crate::game::signals::TrapTriggered;
use crate::game::support::*;

/// What a punch stores, unless the host says something else.
const STORED: [ItemKind; 4] = [
    ItemKind::IronIngot,
    ItemKind::GoldIngot,
    ItemKind::Diamond,
    ItemKind::Emerald,
];

/// Three players in a running Solo match, the second moved into the team of the
/// first, so that two can share a team chest.
fn team_of_two(app: &mut App) -> [(Entity, MockClientHelper, Base); 3] {
    let mut players = ["First", "Second", "Third"].map(|name| {
        let (entity, mut client) = connect(app, name);
        queue(&mut client, Mode::Solo);
        (entity, client)
    });
    tick(app, START_DELAY + 42);
    let team = player(app, players[0].0).seat().unwrap().team;
    app.world_mut()
        .get_mut::<Player>(players[1].0)
        .unwrap()
        .team = Some(team);
    tick(app, 2);
    for (_, client) in &mut players {
        client.clear_received();
    }
    players.map(|(entity, client)| {
        let base = base_of(Mode::Solo, player(app, entity).seat().unwrap().team);
        (entity, client, base)
    })
}

/// Right-clicks or punches a chest from beside it.
fn reach_for(
    app: &mut App,
    entity: Entity,
    client: &mut MockClientHelper,
    pos: BlockPos,
    punch: bool,
) {
    move_player(app, entity, arena::feet(pos) + DVec3::new(1.0, 0.0, 0.0));
    if punch {
        client.send(&PlayerActionC2s {
            action: PlayerAction::StartDestroyBlock,
            position: pos,
            direction: Direction::Up,
            sequence: VarInt(1),
        });
    } else {
        client.send(&PlayerInteractBlockC2s {
            hand: Hand::Main,
            position: pos,
            face: Direction::Up,
            cursor_pos: Vec3::splat(0.5),
            head_inside_block: false,
            sequence: VarInt(1),
        });
    }
    tick(app, 3);
}

fn window(app: &App, entity: Entity) -> Option<Inventory> {
    let open = app.world().get::<OpenInventory>(entity)?;
    app.world().get::<Inventory>(open.entity).cloned()
}

fn contents(app: &mut App, owner: Owner) -> Vec<ItemStack> {
    let mut chests = app.world_mut().query::<&Chest>();
    let found = chests.iter(app.world()).find(|chest| chest.owner == owner);
    found.map_or_else(Vec::new, |chest| chest.slots.clone())
}

fn team_contents(app: &mut App, entity: Entity) -> Vec<ItemStack> {
    let team = player(app, entity).team.unwrap();
    contents(app, Owner::Team(team))
}

fn cursor(app: &App, entity: Entity) -> ItemStack {
    app.world().get::<CursorItem>(entity).unwrap().0.clone()
}

fn packet(
    app: &App,
    entity: Entity,
    slot: i16,
    mode: ClickMode,
    changes: &[(i16, ItemStack)],
    carried: ItemStack,
) -> ClickSlotC2s<'static> {
    let mut packet = click(app, entity, slot, 0, mode);
    let changes = changes.iter().map(|(idx, stack)| SlotChange {
        idx: *idx,
        stack: stack.clone(),
    });
    packet.slot_changes = Cow::Owned(changes.collect());
    packet.carried_item = carried;
    packet
}

#[test]
fn a_team_shares_its_chest_and_punching_deposits() {
    let mut app = setup(true);
    let [(first, mut one, base), (second, mut two, _), _] = team_of_two(&mut app);
    give(&mut app, first, 36, ItemKind::IronIngot, 30);
    one.send(&UpdateSelectedSlotC2s { slot: 0 });
    reach_for(&mut app, first, &mut one, base.team_chest, true);
    assert!(window(&app, first).is_none());
    let inventory = app.world().get::<Inventory>(first).unwrap();
    assert_eq!(items::balance(inventory, ItemKind::IronIngot), 0);
    assert_eq!(team_contents(&mut app, first)[0].count, 30);

    reach_for(&mut app, second, &mut two, base.team_chest, false);
    assert_eq!(window(&app, second).unwrap().slot(0).count, 30);
    // A deposit by one shows up in the other's open window.
    give(&mut app, first, 36, ItemKind::IronIngot, 5);
    reach_for(&mut app, first, &mut one, base.team_chest, true);
    assert_eq!(window(&app, second).unwrap().slot(0).count, 35);
}

#[test]
fn a_living_enemy_team_keeps_its_chest_shut() {
    let mut app = setup(true);
    let [(first, mut one, _), _, (third, _, enemy)] = team_of_two(&mut app);
    hush([&mut one]);
    reach_for(&mut app, first, &mut one, enemy.team_chest, false);
    let team = crate::game::format::team(enemy.color);
    let frames = one.collect_received();
    let mut told = Vec::new();
    let mut sounds = Vec::new();
    for frame in frames.0.iter() {
        use valence::protocol::packets::play::{GameMessageS2c, PlaySoundS2c};
        if frame.id == GameMessageS2c::ID {
            told.push(
                frame
                    .decode::<GameMessageS2c>()
                    .unwrap()
                    .chat
                    .to_legacy_lossy(),
            );
        } else if frame.id == PlaySoundS2c::ID {
            sounds.push(());
        }
    }
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].starts_with("§cYou cannot open this Chest as the ") && told[0].contains(&team[..5]),
        "{told:?}"
    );
    assert_eq!(sounds.len(), 1);
    assert!(window(&app, first).is_none());
    // Once nobody of the team is left, it opens.
    let team = player(&app, third).team.unwrap();
    let id = match_of(&app, Mode::Solo);
    app.world_mut().get_mut::<Match>(id).unwrap().teams[team].eliminated = true;
    reach_for(&mut app, first, &mut one, enemy.team_chest, false);
    assert!(window(&app, first).is_some());
}

#[test]
fn two_players_taking_one_stack_in_a_tick_get_it_once() {
    let mut app = setup(true);
    let [(first, mut one, base), (second, mut two, _), _] = team_of_two(&mut app);
    give(&mut app, first, 36, ItemKind::Diamond, 20);
    one.send(&UpdateSelectedSlotC2s { slot: 0 });
    reach_for(&mut app, first, &mut one, base.team_chest, true);
    reach_for(&mut app, first, &mut one, base.team_chest, false);
    reach_for(&mut app, second, &mut two, base.team_chest, false);
    let diamonds = window(&app, first).unwrap().slot(0).clone();
    assert_eq!(diamonds.count, 20);
    for (entity, client) in [(first, &mut one), (second, &mut two)] {
        let changes = [(0, ItemStack::EMPTY)];
        client.send(&packet(
            &app,
            entity,
            0,
            ClickMode::Click,
            &changes,
            diamonds.clone(),
        ));
    }
    tick(&mut app, 3);
    let held = [first, second].map(|entity| cursor(&app, entity).count.max(0));
    assert_eq!(
        held.iter().map(|&n| i32::from(n)).sum::<i32>(),
        20,
        "{held:?}"
    );
    assert!(team_contents(&mut app, first)[0].is_empty());
    for entity in [first, second] {
        assert!(window(&app, entity).unwrap().slot(0).is_empty());
    }
}

#[test]
fn a_click_worked_out_from_an_old_window_turns_nothing_into_anything() {
    let mut app = setup(true);
    let [(first, mut one, base), _, _] = team_of_two(&mut app);
    give(&mut app, first, 36, ItemKind::Emerald, 10);
    one.send(&UpdateSelectedSlotC2s { slot: 0 });
    reach_for(&mut app, first, &mut one, base.team_chest, true);
    reach_for(&mut app, first, &mut one, base.team_chest, false);
    // It claims that the chest held iron, and takes that.
    let iron = ItemStack::new(ItemKind::IronIngot, 10, None);
    let changes = [(0, ItemStack::EMPTY), (54, iron)];
    one.send(&packet(
        &app,
        first,
        0,
        ClickMode::DoubleClick,
        &changes,
        ItemStack::EMPTY,
    ));
    tick(&mut app, 3);
    assert_eq!(team_contents(&mut app, first)[0].item, ItemKind::Emerald);
    let inventory = app.world().get::<Inventory>(first).unwrap();
    assert_eq!(items::balance(inventory, ItemKind::IronIngot), 0);
    assert_eq!(window(&app, first).unwrap().slot(0).count, 10);
}

#[test]
fn gear_does_not_stay_in_a_chest() {
    let mut app = setup(true);
    let [(first, mut one, base), _, _] = team_of_two(&mut app);
    reach_for(&mut app, first, &mut one, base.ender_chest, false);
    let sword = stack(&app, first, 36);
    let changes = [(0, sword.clone()), (54, ItemStack::EMPTY)];
    one.send(&packet(
        &app,
        first,
        54,
        ClickMode::ShiftClick,
        &changes,
        ItemStack::EMPTY,
    ));
    tick(&mut app, 3);
    assert!(contents(&mut app, Owner::Player(first))
        .iter()
        .all(ItemStack::is_empty));
    let inventory = app.world().get::<Inventory>(first).unwrap();
    assert_eq!(items::balance(inventory, ItemKind::WoodenSword), 1);
}

#[test]
fn an_eliminated_player_loses_the_ender_chest() {
    let mut app = setup(true);
    let [(first, mut one, base), _, _] = team_of_two(&mut app);
    give(&mut app, first, 36, ItemKind::GoldIngot, 3);
    one.send(&UpdateSelectedSlotC2s { slot: 0 });
    reach_for(&mut app, first, &mut one, base.ender_chest, true);
    assert_eq!(contents(&mut app, Owner::Player(first))[0].count, 3);
    let id = match_of(&app, Mode::Solo);
    let team = player(&app, first).team.unwrap();
    app.world_mut().get_mut::<Match>(id).unwrap().teams[team].bed = false;
    app.world_mut().send_event(Hurt::lethal(first, Cause::Void));
    tick(&mut app, 3);
    assert!(contents(&mut app, Owner::Player(first)).is_empty());
}

/// Every item that is somewhere: held, carried, in a chest or thrown.
fn totals(app: &mut App, players: &[Entity]) -> BTreeMap<String, i32> {
    let mut totals = BTreeMap::new();
    let mut add = |stack: &ItemStack| {
        let gear = items::bound(stack) || stack.item == ItemKind::Shield;
        if !stack.is_empty() && !gear {
            *totals.entry(format!("{:?}", stack.item)).or_insert(0) += i32::from(stack.count);
        }
    };
    for &entity in players {
        let inventory = app.world().get::<Inventory>(entity).unwrap();
        inventory.slots().for_each(&mut add);
        add(&app.world().get::<CursorItem>(entity).unwrap().0);
    }
    let mut chests = app.world_mut().query::<&Chest>();
    for chest in chests.iter(app.world()) {
        chest.slots.iter().for_each(&mut add);
    }
    for (_, kind, count) in thrown(app) {
        add(&ItemStack::new(kind, count, None));
    }
    let world = app.world_mut();
    let mut drops = world.query::<(&drops::Drop, &valence::entity::item::Stack)>();
    for (drop, stack) in drops.iter(world) {
        // `thrown` leaves out resources.
        if drop.site.is_none() && STORED.contains(&stack.0.item) {
            add(&stack.0);
        }
    }
    totals
}

/// A click that a client might send: mostly a sensible move worked out from
/// what is there, sometimes from what was there a little while ago.
fn random_click(
    rng: &mut StdRng,
    app: &App,
    entity: Entity,
    seen: &[ItemStack],
) -> ClickSlotC2s<'static> {
    let own = app.world().get::<Inventory>(entity).unwrap();
    let open = window(app, entity);
    let now: Vec<ItemStack> = match &open {
        Some(open) => open
            .slots()
            .chain(own.slots().skip(9).take(36))
            .cloned()
            .collect(),
        None => own.slots().cloned().collect(),
    };
    let stale = seen.len() == now.len() && rng.gen_bool(0.15);
    let slots = if stale { seen } else { &now };
    let held = cursor(app, entity);
    let used: Vec<usize> = (0..slots.len()).filter(|&i| !slots[i].is_empty()).collect();
    let any = rng.gen_range(0..slots.len());
    let from = if used.is_empty() || rng.gen_bool(0.25) {
        any
    } else {
        used[rng.gen_range(0..used.len())]
    };
    let to = if rng.gen_bool(0.5) {
        rng.gen_range(0..open.as_ref().map_or(slots.len(), |_| 27.min(slots.len())))
    } else {
        rng.gen_range(0..slots.len())
    };
    let empty = ItemStack::EMPTY;
    let (a, b) = (slots[from].clone(), slots[to].clone());
    let (mode, changes, carried) = match rng.gen_range(0..6) {
        // Pick up, put down or swap with the cursor.
        0 => (ClickMode::Click, vec![(from, held.clone())], a),
        // Move or swap two slots, as shift-clicks and number keys do.
        1 => (ClickMode::DoubleClick, vec![(from, b), (to, a)], held),
        // Halve a stack onto the cursor.
        2 if held.is_empty() && a.count > 1 => {
            let half = a.count / 2;
            let left = a.clone().with_count(a.count - half);
            (ClickMode::Click, vec![(from, left)], a.with_count(half))
        }
        // Drop what is carried.
        3 => {
            let mut packet = click(app, entity, -999, 0, ClickMode::Click);
            packet.carried_item = empty;
            return packet;
        }
        // Drop from a slot.
        4 if held.is_empty() && !a.is_empty() => {
            (ClickMode::DropKey, vec![(from, empty.clone())], empty)
        }
        // A claim out of nowhere.
        _ => (
            ClickMode::DoubleClick,
            vec![(to, a.clone()), (from, a)],
            held,
        ),
    };
    let mut packet = click(app, entity, from as i16, 0, mode);
    if mode == ClickMode::DropKey {
        packet.button = 1;
    }
    let changes = changes.into_iter().map(|(idx, stack)| SlotChange {
        idx: idx as i16,
        stack,
    });
    packet.slot_changes = Cow::Owned(changes.collect());
    packet.carried_item = carried;
    packet
}

#[test]
fn random_clicks_purchases_drops_and_deaths_keep_every_total() {
    let mut app = setup(true);
    // Nothing thrown goes away, and nothing comes from generators.
    app.world_mut()
        .resource_mut::<Gameplay>()
        .rounds
        .item_lifetime_ticks = 1 << 30;
    // Thrown items fall where the player stands, not over the edge.
    let throws = &mut app.world_mut().resource_mut::<Gameplay>().projectiles;
    (throws.item_speed, throws.item_up) = (0.0, 0.0);
    let rates = &mut app.world_mut().resource_mut::<Gameplay>().generators;
    for ticks in [
        &mut rates.iron_ticks,
        &mut rates.gold_ticks,
        &mut rates.diamond_ticks,
        &mut rates.emerald_ticks,
    ] {
        *ticks = 1 << 30;
    }
    let mut players = team_of_two(&mut app);
    let entities = players.each_ref().map(|(entity, ..)| *entity);
    let id = match_of(&app, Mode::Solo);
    for &entity in &entities {
        for (slot, kind) in [
            (9, ItemKind::IronIngot),
            (10, ItemKind::GoldIngot),
            (11, ItemKind::Emerald),
            (12, ItemKind::OakPlanks),
        ] {
            give(&mut app, entity, slot, kind, 40);
        }
    }
    let mut rng = StdRng::seed_from_u64(7);
    let mut seen: [Vec<ItemStack>; 3] = Default::default();
    let mut accepted = 0;
    for step in 0..1200 {
        let before = totals(&mut app, &entities);
        let who = rng.gen_range(0..3);
        let action = rng.gen_range(0..100);
        let (entity, client, base) = &mut players[who];
        let entity = *entity;
        if player(&app, entity).life != Life::Alive {
            tick(&mut app, 25);
            assert_eq!(totals(&mut app, &entities), before, "step {step}");
            continue;
        }
        let team_base = base.clone();
        let mut bought = false;
        let mut lost = BTreeMap::new();
        match action {
            0..=5 => {
                let chest = if rng.gen_bool(0.7) {
                    team_base.team_chest
                } else {
                    team_base.ender_chest
                };
                let punch = rng.gen_bool(0.3);
                client.send(&UpdateSelectedSlotC2s {
                    slot: rng.gen_range(0..9),
                });
                reach_for(&mut app, entity, client, chest, punch);
            }
            6..=9 => {
                client.send(&CloseHandledScreenC2s { window_id: 1 });
                tick(&mut app, 2);
            }
            10..=17 => {
                let lines = [
                    "wool",
                    "stone_sword",
                    "iron_sword",
                    "arrows",
                    "pickaxe",
                    "axe",
                    "shears",
                    "tnt",
                    "chain_armor",
                    "speed",
                    "stick",
                    "golden_apple",
                ];
                let line = lines[rng.gen_range(0..lines.len())];
                move_player(&mut app, entity, arena::feet(team_base.shop));
                app.world_mut().send_event(crate::game::shop::BuyRequest {
                    player: entity,
                    product: line.to_owned(),
                    slot: rng.gen_bool(0.5).then(|| 36 + rng.gen_range(0..9)),
                });
                bought = true;
                tick(&mut app, 2);
            }
            18 => {
                client.send(&PlayerActionC2s {
                    action: PlayerAction::DropItem,
                    position: BlockPos::new(0, 0, 0),
                    direction: Direction::Down,
                    sequence: VarInt(0),
                });
                tick(&mut app, 2);
            }
            19..=22 => {
                // Walk over what was thrown.
                if let Some(&(position, ..)) = thrown(&mut app).first() {
                    move_player(&mut app, entity, position);
                    tick(&mut app, 41);
                }
            }
            23 if rng.gen_bool(0.2) => {
                // Everything a player holds is lost with the life.
                let mut add = |stack: &ItemStack| {
                    if !stack.is_empty() && !items::bound(stack) && stack.item != ItemKind::Shield {
                        *lost.entry(format!("{:?}", stack.item)).or_insert(0) +=
                            i32::from(stack.count);
                    }
                };
                let inventory = app.world().get::<Inventory>(entity).unwrap();
                inventory.slots().for_each(&mut add);
                add(&cursor(&app, entity));
                app.world_mut()
                    .send_event(Hurt::lethal(entity, Cause::Void));
                tick(&mut app, 2);
            }
            _ => {
                // Sometimes two click in the same tick.
                let first = random_click(&mut rng, &app, entity, &seen[who]);
                let other = (who + 1) % 3;
                let pair = rng.gen_bool(0.4) && player(&app, entities[other]).life == Life::Alive;
                let second =
                    pair.then(|| random_click(&mut rng, &app, entities[other], &seen[other]));
                if let Some(open) = window(&app, entity) {
                    let own = app.world().get::<Inventory>(entity).unwrap();
                    let slots = open.slots().chain(own.slots().skip(9).take(36));
                    seen[who] = slots.cloned().collect();
                }
                let state = |app: &App| {
                    let inventory = app.world().get::<Inventory>(entity).unwrap();
                    let slots: Vec<_> = inventory.slots().cloned().collect();
                    (slots, cursor(app, entity))
                };
                let was = state(&app);
                players[who].1.send(&first);
                if let Some(second) = second {
                    players[other].1.send(&second);
                }
                tick(&mut app, 2);
                accepted += usize::from(state(&app) != was);
            }
        }
        let after = totals(&mut app, &entities);
        if bought {
            // A purchase takes one currency and gives its goods, or neither.
            let kinds: std::collections::BTreeSet<_> = before.keys().chain(after.keys()).collect();
            let change =
                |kind: &String| after.get(kind).unwrap_or(&0) - before.get(kind).unwrap_or(&0);
            let paid = kinds
                .iter()
                .filter(|kind| {
                    ["IronIngot", "GoldIngot", "Emerald", "Diamond"].contains(&kind.as_str())
                })
                .filter(|kind| change(kind) != 0)
                .count();
            assert!(paid <= 1, "step {step}: {before:?} {after:?}");
            for kind in &kinds {
                let changed = change(kind);
                let currency = kind.ends_with("Ingot") || *kind == "Emerald" || *kind == "Diamond";
                assert!(
                    currency && changed <= 0
                        || !currency && (changed >= 0 && paid <= 1 || kind.ends_with("Sword")),
                    "step {step}: {kind} changed by {changed}"
                );
            }
        } else {
            let mut expected = before.clone();
            for (kind, count) in lost {
                *expected.get_mut(&kind).unwrap() -= count;
            }
            expected.retain(|_, count| *count != 0);
            assert_eq!(after, expected, "step {step}, action {action}");
        }
        let game = app.world().get::<Match>(id).unwrap();
        assert!(game.playing(), "step {step}");
    }
    assert!(accepted > 50, "only {accepted} clicks moved anything");
}

#[test]
fn two_first_deposits_in_one_tick_go_into_one_chest() {
    let mut app = setup(true);
    let [(first, mut one, base), (second, mut two, _), _] = team_of_two(&mut app);
    let beside = arena::feet(base.team_chest) + DVec3::new(1.0, 0.0, 0.0);
    for (entity, client) in [(first, &mut one), (second, &mut two)] {
        move_player(&mut app, entity, beside);
        give(&mut app, entity, 36, ItemKind::Diamond, 10);
        client.send(&UpdateSelectedSlotC2s { slot: 0 });
    }
    tick(&mut app, 2);
    for client in [&mut one, &mut two] {
        client.send(&PlayerActionC2s {
            action: PlayerAction::StartDestroyBlock,
            position: base.team_chest,
            direction: Direction::Up,
            sequence: VarInt(1),
        });
    }
    tick(&mut app, 3);
    let inside: i8 = team_contents(&mut app, first).iter().map(|s| s.count).sum();
    assert_eq!(inside, 20);
}

#[test]
fn one_punch_stores_every_resource_whatever_is_in_the_hand() {
    let mut app = setup(true);
    let [(first, mut one, base), _, _] = team_of_two(&mut app);
    // The sword stays in the hand.
    one.send(&UpdateSelectedSlotC2s { slot: 0 });
    for (slot, kind, count) in [
        (9, ItemKind::IronIngot, 64),
        (20, ItemKind::IronIngot, 10),
        (38, ItemKind::GoldIngot, 7),
        (39, ItemKind::Diamond, 2),
        (40, ItemKind::Emerald, 1),
        (41, base.wool().0, 16),
    ] {
        give(&mut app, first, slot, kind, count);
    }
    reach_for(&mut app, first, &mut one, base.team_chest, true);
    let inventory = app.world().get::<Inventory>(first).unwrap();
    for kind in STORED {
        assert_eq!(items::balance(inventory, kind), 0, "{kind:?}");
    }
    assert_eq!(items::balance(inventory, base.wool().0), 16);
    let stored: Vec<_> = team_contents(&mut app, first)
        .iter()
        .filter(|stack| !stack.is_empty())
        .map(|stack| (stack.item, stack.count))
        .collect();
    let wanted = [
        (ItemKind::GoldIngot, 7),
        (ItemKind::Diamond, 2),
        (ItemKind::Emerald, 1),
        (ItemKind::IronIngot, 64),
        (ItemKind::IronIngot, 10),
    ];
    assert_eq!(stored, wanted);
}

#[test]
fn a_punch_that_stores_sounds_like_the_chest_closing() {
    let mut app = setup(true);
    let [(first, mut one, base), _, _] = team_of_two(&mut app);
    for (chest, sound) in [
        (base.team_chest, "block.chest.close"),
        (base.ender_chest, "block.ender_chest.close"),
    ] {
        give(&mut app, first, 9, ItemKind::IronIngot, 5);
        for wanted in [vec![sound], vec![]] {
            tick(&mut app, 5);
            one.clear_received();
            reach_for(&mut app, first, &mut one, chest, true);
            let mut sounds = heard(&mut one);
            sounds.retain(|name| name.contains("chest"));
            assert_eq!(sounds, wanted);
        }
    }
}

#[test]
fn a_host_says_what_a_punch_stores_and_how_near_a_trap_is() {
    let mut app = setup(true);
    let mut rules = Gameplay::default();
    rules.items.stored_by_punch = vec!["obsidian".to_owned(), "wooden_sword".to_owned()];
    rules.bases.trap_range = 2.0;
    app.insert_resource(rules);
    let [(first, mut one, base), _, (enemy, ..)] = team_of_two(&mut app);
    one.send(&UpdateSelectedSlotC2s { slot: 0 });
    give(&mut app, first, 9, ItemKind::IronIngot, 5);
    give(&mut app, first, 10, ItemKind::Obsidian, 3);
    reach_for(&mut app, first, &mut one, base.team_chest, true);
    let inventory = app.world().get::<Inventory>(first).unwrap();
    assert_eq!(items::balance(inventory, ItemKind::IronIngot), 5);
    assert_eq!(items::balance(inventory, ItemKind::Obsidian), 0);
    // Their own sword stays with them even so.
    assert_eq!(items::balance(inventory, ItemKind::WoodenSword), 1);

    record::<TrapTriggered>(&mut app);
    let id = player(&app, first).match_id.unwrap();
    let team = player(&app, first).team.unwrap();
    let mut game = app.world_mut().get_mut::<Match>(id).unwrap();
    game.teams[team].upgrades.traps[0] = Some(0);
    let bed = arena::center(base.bed.foot);
    move_player(&mut app, enemy, bed + DVec3::new(3.0, 0.5, 0.0));
    tick(&mut app, 3);
    assert!(
        recorded::<TrapTriggered>(&app).is_empty(),
        "three blocks away"
    );
    move_player(&mut app, enemy, bed + DVec3::new(1.0, 0.5, 0.0));
    tick(&mut app, 3);
    assert_eq!(recorded::<TrapTriggered>(&app).len(), 1);
}
