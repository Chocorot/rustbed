use valence::abilities::FlyingSpeed;
use valence::inventory::OpenInventory;

use super::Ghosts;
use crate::game::combat::{Cause, Hurt};
use crate::game::support::*;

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
    // The first head is the first of the living in the match.
    let roster = round(&app, Mode::Solo).roster.clone();
    let chosen = roster.into_iter().find(|&p| p != out).unwrap();
    let chosen = app.world().get::<Position>(chosen).unwrap().0;
    client.send(&click(&app, out, 0, 0, ClickMode::Click));
    tick(&mut app, 2);
    let feet = app.world().get::<Position>(out).unwrap().0;
    assert_eq!(feet, chosen + DVec3::Y);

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
    assert_eq!(app.world().get::<Position>(boss).unwrap().0, at + DVec3::Y);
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
