use valence::abilities::FlyingSpeed;
use valence::inventory::OpenInventory;
use valence::protocol::packets::play::HandSwingC2s;

use super::{beside, Ghosts, Spectator};
use crate::config::Spectating;
use crate::game::combat::{Cause, Hurt};
use crate::game::support::*;
use crate::game::ui::ShowActionBar;

/// Three in a solo match, of which the first is out for good.
fn one_out(app: &mut App) -> [(Entity, MockClientHelper); 3] {
    let players = ["First", "Second", "Third"].map(|name| connect(app, name));
    let players = players.map(|(entity, mut client)| {
        queue(&mut client, Mode::Solo);
        (entity, client)
    });
    tick(app, START_DELAY + 62);
    let out = players[0].0;
    let team = player(app, out).team.unwrap();
    let id = match_of(app, Mode::Solo);
    app.world_mut().get_mut::<Match>(id).unwrap().teams[team].bed = false;
    app.world_mut().send_event(Hurt::lethal(out, Cause::Void));
    tick(app, 3);
    assert_eq!(player(app, out).life, Life::Eliminated);
    players
}

fn use_slot(app: &mut App, client: &mut MockClientHelper, slot: u16) {
    client.send(&UpdateSelectedSlotC2s { slot });
    client.send(&PlayerInteractItemC2s {
        hand: Hand::Main,
        sequence: VarInt(1),
    });
    tick(app, 2);
}

/// The living of the match, team by team.
fn living(app: &App) -> Vec<Entity> {
    let mut all = round(app, Mode::Solo).roster.clone();
    all.retain(|&entity| player(app, entity).life != Life::Eliminated);
    all.sort_by_key(|&entity| player(app, entity).team);
    all
}

/// The spectator is close to the target and looks at them.
fn assert_watches(app: &App, spectator: Entity, target: Entity) {
    let world = app.world();
    let from = world.get::<Position>(spectator).unwrap().0;
    let to = world.get::<Position>(target).unwrap().0;
    let distance = from.distance(to);
    assert!((1.0..4.0).contains(&distance), "{distance} from {to}");
    let look = world.get::<Look>(spectator).unwrap();
    let way = (to + DVec3::Y * 1.2 - from - DVec3::Y * 1.62).normalize();
    assert!(look.vec().as_dvec3().dot(way) > 0.99, "{look:?} {way}");
}

fn swing(app: &mut App, client: &mut MockClientHelper) {
    client.send(&HandSwingC2s { hand: Hand::Main });
    tick(app, 1);
}

fn last_visited(app: &App, spectator: Entity) -> Option<Entity> {
    let spectator = app.world().get::<Spectator>(spectator).unwrap();
    spectator.last.map(|(_, entity)| entity)
}

#[test]
fn a_left_click_with_the_compass_goes_from_player_to_player() {
    let mut app = setup(true);
    record::<ShowActionBar>(&mut app);
    let [(out, mut client), _, _] = one_out(&mut app);
    let living = living(&app);
    assert_eq!(living.len(), 2);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    for target in [living[0], living[1], living[0]] {
        swing(&mut app, &mut client);
        assert_eq!(last_visited(&app, out), Some(target));
        assert_watches(&app, out, target);
        // Clients go on swinging while the button is down.
        for _ in 0..6 {
            swing(&mut app, &mut client);
        }
        assert_eq!(last_visited(&app, out), Some(target));
        tick(&mut app, 6);
    }
    let name = app.world().get::<Username>(living[0]).unwrap().0.clone();
    let line = &recorded::<ShowActionBar>(&app).last().unwrap().text;
    assert!(line.contains(&name) && line.contains("20"), "{line}");

    // The arm also swings for a drop and for a right click.
    client.send(&PlayerActionC2s {
        action: PlayerAction::DropItem,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(0),
    });
    swing(&mut app, &mut client);
    tick(&mut app, 6);
    use_slot(&mut app, &mut client, 0);
    swing(&mut app, &mut client);
    assert!(app.world().get::<OpenInventory>(out).is_some());
    tick(&mut app, 6);
    // Another item does nothing.
    client.send(&UpdateSelectedSlotC2s { slot: 8 });
    swing(&mut app, &mut client);
    assert_eq!(player(&app, out).life, Life::Eliminated);
    assert_eq!(last_visited(&app, out), Some(living[0]));
}

#[test]
fn a_right_click_opens_the_menu_also_with_a_player_in_front() {
    let mut app = setup(true);
    let [(out, mut client), (second, _), _] = one_out(&mut app);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    swing(&mut app, &mut client);
    let went = last_visited(&app, out);
    tick(&mut app, 6);
    // As clients do it: the player, then the item, then the arm.
    client.send(&PlayerInteractEntityC2s {
        entity_id: VarInt(app.world().get::<EntityId>(second).unwrap().get()),
        interact: EntityInteraction::Interact(Hand::Main),
        sneaking: false,
    });
    client.send(&PlayerInteractItemC2s {
        hand: Hand::Main,
        sequence: VarInt(1),
    });
    swing(&mut app, &mut client);
    assert!(app.world().get::<OpenInventory>(out).is_some());
    assert_eq!(last_visited(&app, out), went);
}

#[test]
fn a_left_click_passes_over_who_is_dead() {
    let mut app = setup(true);
    let [(out, mut client), _, _] = one_out(&mut app);
    let living = living(&app);
    let mut gone = app.world_mut().get_mut::<Player>(living[0]).unwrap();
    gone.life = Life::Respawning(crate::game::timer::Timer::after(0, 100_000));
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    for _ in 0..2 {
        swing(&mut app, &mut client);
        assert_eq!(last_visited(&app, out), Some(living[1]));
        tick(&mut app, 6);
    }
}

#[test]
fn the_menu_of_the_living_tells_team_health_and_bed() {
    let mut app = setup(true);
    let [(out, mut client), _, _] = one_out(&mut app);
    let living = living(&app);
    use_slot(&mut app, &mut client, 0);
    let window = app.world().get::<OpenInventory>(out).unwrap().entity;
    let head = |app: &App, slot| {
        let stack = app.world().get::<Inventory>(window).unwrap().slot(slot);
        format!("{:?} {:?}", stack.item, stack.nbt)
    };
    for (slot, &entity) in living.iter().enumerate() {
        let shown = head(&app, slot as u16);
        let team = player(&app, entity).team.unwrap();
        let team = round(&app, Mode::Solo).base(team).color.name();
        let name = &app.world().get::<Username>(entity).unwrap().0;
        for part in ["PlayerHead", "SkullOwner", name, team, "20/20", "✔"] {
            assert!(shown.contains(part), "{part}: {shown}");
        }
    }

    let id = match_of(&app, Mode::Solo);
    let team = player(&app, living[0]).team.unwrap();
    app.world_mut().get_mut::<Match>(id).unwrap().teams[team].bed = false;
    let mut hurt = app.world_mut().get_mut::<Player>(living[0]).unwrap();
    hurt.health = 6.5;
    tick(&mut app, 11);
    let shown = head(&app, 0);
    assert!(shown.contains("7/20") && !shown.contains('✔'), "{shown}");

    // Who dies leaves a gap, and the others keep their places.
    let mut gone = app.world_mut().get_mut::<Player>(living[0]).unwrap();
    gone.life = Life::Respawning(crate::game::timer::Timer::after(0, 100_000));
    tick(&mut app, 11);
    assert!(!head(&app, 0).contains("PlayerHead"));
    assert!(head(&app, 1).contains("PlayerHead"));
    client.send(&click(&app, out, 1, 0, ClickMode::Click));
    tick(&mut app, 2);
    assert_watches(&app, out, living[1]);
}

#[test]
fn a_spectator_arrives_where_there_is_room() {
    use crate::game::physics::{self, Solids};
    let mut app = setup(true);
    let [_first, _second] = solo(&mut app);
    let feet = DVec3::new(0.5, 65.0, 9.5);
    let wanted = Spectating::default();
    let place = |app: &App| beside(arena_layer(app, Mode::Solo), feet, 0.0, &wanted);
    // The player looks south, so behind is north.
    let behind = feet + DVec3::new(0.0, 1.0, -3.0);
    assert!(place(&app).distance(behind) < 1e-9);
    for x in -4..=4 {
        for y in 65..70 {
            let wall = BlockPos::new(x, y, 8);
            set_block(&mut app, Mode::Solo, wall, BlockState::STONE);
        }
    }
    let side = place(&app);
    assert!(side.z > 9.0 && side.distance(feet) > 2.0, "{side}");
    fn free(world: &impl Solids, at: DVec3) -> bool {
        let still = physics::collide(world, physics::body(at, false), DVec3::Y * -0.01);
        still.offset.y < 0.0
    }
    assert!(free(arena_layer(&app, Mode::Solo), side));
}

#[test]
fn a_spectator_is_hidden_and_touches_nothing() {
    let mut app = setup(true);
    let [(out, mut client), (second, _), _] = one_out(&mut app);
    let id = match_of(&app, Mode::Solo);
    let ghosts = app.world().get::<Ghosts>(id).unwrap().0;
    assert_eq!(app.world().get::<EntityLayerId>(out).unwrap().0, ghosts);
    let seen = &app.world().get::<VisibleEntityLayers>(second).unwrap().0;
    assert!(!seen.contains(&ghosts));

    let at = DVec3::new(0.5, 65.0, 9.5);
    move_player(&mut app, out, at);
    move_player(&mut app, second, at + DVec3::Z * 2.5);
    let world = app.world_mut();
    let stack = ItemStack::new(ItemKind::Obsidian, 1, None);
    drops::spawn(&mut world.commands(), id, at, stack, 0);
    world.flush();
    let target = app.world().get::<EntityId>(second).unwrap().get();
    attack(&mut client, target);
    tick(&mut app, 2);
    assert_eq!(player(&app, second).health, STARTING_HEALTH);
    assert_eq!(thrown(&mut app).len(), 1);
}

#[test]
fn spectator_items_fly_faster_travel_and_leave() {
    let mut app = setup(true);
    let [(out, mut client), (second, _), _] = one_out(&mut app);
    let before = app.world().get::<FlyingSpeed>(out).unwrap().0;
    use_slot(&mut app, &mut client, 4);
    assert!(app.world().get::<FlyingSpeed>(out).unwrap().0 > before);

    move_player(&mut app, second, DVec3::new(0.5, 65.0, 9.5));
    use_slot(&mut app, &mut client, 0);
    assert!(app.world().get::<OpenInventory>(out).is_some());
    // The first head is the living player of the first team.
    let chosen = living(&app)[0];
    client.send(&click(&app, out, 0, 0, ClickMode::Click));
    tick(&mut app, 2);
    assert!(app.world().get::<OpenInventory>(out).is_none());
    assert_watches(&app, out, chosen);

    use_slot(&mut app, &mut client, 8);
    tick(&mut app, 2);
    assert_eq!(player(&app, out).life, Life::Lobby);
    assert_eq!(app.world().get::<FlyingSpeed>(out).unwrap().0, before);
}

#[test]
fn a_spectator_cannot_throw_the_way_out_away() {
    let mut app = setup(true);
    let [(out, mut client), _, _] = one_out(&mut app);
    client.send(&UpdateSelectedSlotC2s { slot: 8 });
    client.send(&PlayerActionC2s {
        action: PlayerAction::DropItem,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(0),
    });
    tick(&mut app, 3);
    assert_eq!(item(&app, out, 44), (ItemKind::RedBed, 1));
    use_slot(&mut app, &mut client, 8);
    tick(&mut app, 2);
    assert_eq!(player(&app, out).life, Life::Lobby);
}

fn make_op(app: &mut App, name: &str) {
    let mut settings = app.world_mut().resource_mut::<Settings>();
    settings.admins.push(name.to_owned());
}

#[test]
fn an_op_watches_a_match_unseen_and_takes_no_place_in_it() {
    let mut app = setup(true);
    let (boss, mut client) = connect(&mut app, "Boss");
    tick(&mut app, 3);
    // Not for everyone.
    command(&mut client, "spectate");
    tick(&mut app, 2);
    assert_eq!(player(&app, boss).life, Life::Lobby);
    make_op(&mut app, "Boss");
    said(&mut client);
    command(&mut client, "spectate");
    tick(&mut app, 2);
    let lines = said(&mut client);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("No match is running")),
        "{lines:?}"
    );

    let [(first, _, _), (second, _, _)] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    let at = DVec3::new(0.5, 65.0, 9.5);
    move_player(&mut app, second, at);
    command(&mut client, "spectate second");
    tick(&mut app, 4);
    let game = app.world().get::<Match>(id).unwrap();
    assert_eq!(game.watchers, [boss]);
    assert_eq!(game.roster, [first, second]);
    assert!(player(&app, boss).watching());
    assert_watches(&app, boss, second);
    let ghosts = app.world().get::<Ghosts>(id).unwrap().0;
    assert_eq!(app.world().get::<EntityLayerId>(boss).unwrap().0, ghosts);
    assert_eq!(item(&app, boss, 36).0, ItemKind::Compass);
    assert_eq!(item(&app, boss, 43).0, ItemKind::Air);
    assert_eq!(item(&app, boss, 44).0, ItemKind::RedBed);

    // The way out, and nobody else notices.
    command(&mut client, "lobby");
    tick(&mut app, 4);
    assert_eq!(player(&app, boss).life, Life::Lobby);
    let game = app.world().get::<Match>(id).unwrap();
    assert!(game.playing() && game.watchers.is_empty());
    assert_eq!(game.roster.len(), 2);
}

#[test]
fn an_op_who_watches_the_own_match_gives_the_place_up() {
    let mut app = setup(true);
    let players = ["First", "Second", "Third"].map(|name| connect(&mut app, name));
    let [(first, mut client), _, _] = players.map(|(entity, mut client)| {
        queue(&mut client, Mode::Solo);
        (entity, client)
    });
    make_op(&mut app, "First");
    tick(&mut app, START_DELAY + 62);
    let id = match_of(&app, Mode::Solo);
    command(&mut client, "spectate");
    tick(&mut app, 4);
    let game = app.world().get::<Match>(id).unwrap();
    assert!(game.playing() && game.away.is_empty());
    assert_eq!((game.roster.len(), &game.watchers[..]), (2, &[first][..]));

    // The end of the match sends them home with the others.
    app.world_mut().get_mut::<Match>(id).unwrap().phase =
        Phase::Results(crate::game::timer::Timer::after(0, 0));
    tick(&mut app, 5);
    assert_eq!(player(&app, first).life, Life::Lobby);
    assert_eq!(player(&app, first).match_id, None);
}
