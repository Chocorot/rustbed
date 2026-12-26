use super::{MapMenu, Purpose};
use crate::game::matches::Maps;
use crate::game::npc::{Kind, Npc};
use crate::game::support::*;

/// A game with a second Solo map, called "other".
fn two_maps() -> App {
    let mut app = setup(true);
    let mut copy = arena::maps().swap_remove(0);
    copy.name = "other".into();
    copy.title = "A \"quoted\" name".into();
    let mut maps = app.world_mut().resource_mut::<Maps>();
    maps.0.push(std::sync::Arc::new(copy));
    app
}

fn use_slot(app: &mut App, client: &mut MockClientHelper, hotbar: u16) {
    client.send(&UpdateSelectedSlotC2s { slot: hotbar });
    client.send(&PlayerInteractItemC2s {
        hand: Hand::Main,
        sequence: VarInt(1),
    });
    tick(app, 2);
}

fn choose(app: &mut App, entity: Entity, client: &mut MockClientHelper, slot: i16) {
    client.send(&click(app, entity, slot, 0, ClickMode::Click));
    tick(app, 3);
}

fn menu(app: &App, entity: Entity) -> Option<&MapMenu> {
    let open = app.world().get::<OpenInventory>(entity)?;
    app.world().get::<MapMenu>(open.entity)
}

fn menus(app: &mut App) -> usize {
    app.world_mut()
        .query::<&MapMenu>()
        .iter(app.world())
        .count()
}

fn map_of(app: &App, entity: Entity) -> (MatchId, String, bool) {
    let id = player(app, entity).match_id.expect("in a match");
    let game = app.world().get::<Match>(id).unwrap();
    (id, game.map.name.clone(), game.locked)
}

fn keepers(app: &App, id: MatchId) -> usize {
    let inside = app.world().iter_entities().filter(|entity| {
        entity.contains::<Npc>() && entity.get::<EntityLayerId>().is_some_and(|at| at.0 == id)
    });
    inside.count()
}

#[test]
fn the_vote_moves_the_match_to_the_winning_map_before_the_start() {
    let mut app = two_maps();
    let [(first, mut client), (second, mut other)] =
        ["First", "Second"].map(|name| connect(&mut app, name));
    queue(&mut client, Mode::Solo);
    queue(&mut other, Mode::Solo);
    tick(&mut app, 3);
    let (old, name, _) = map_of(&app, first);
    assert_eq!(name, "eight");
    assert_eq!(item(&app, first, 40), (ItemKind::Paper, 1));

    use_slot(&mut app, &mut client, 4);
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Vote));
    choose(&mut app, first, &mut client, 1);
    assert!(app.world().get::<OpenInventory>(first).is_none());
    assert_eq!(menus(&mut app), 0);
    assert_eq!(
        app.world().get::<Match>(old).unwrap().votes[&first],
        "other"
    );
    // One vote each would be a tie, which keeps the map. Here there is one.
    tick(&mut app, START_DELAY - 80);
    let (new, name, _) = map_of(&app, first);
    assert_ne!(new, old);
    assert_eq!((name.as_str(), map_of(&app, second).0), ("other", new));
    assert_eq!(player(&app, second).life, Life::Waiting);
    assert_eq!(keepers(&app, new), 16);
    assert!(app.world().get_entity(old).is_none());

    tick(&mut app, 100);
    for entity in [first, second] {
        assert_eq!(player(&app, entity).life, Life::Alive);
        assert_eq!(app.world().get::<EntityLayerId>(entity).unwrap().0, new);
        assert!(item(&app, entity, 44).0 == ItemKind::Air);
    }
}

#[test]
fn a_tied_vote_keeps_the_map() {
    let mut app = two_maps();
    let [(first, mut client), (second, mut other)] =
        ["First", "Second"].map(|name| connect(&mut app, name));
    queue(&mut client, Mode::Solo);
    queue(&mut other, Mode::Solo);
    tick(&mut app, 3);
    let id = map_of(&app, first).0;
    for (entity, client, slot) in [(first, &mut client, 0), (second, &mut other, 1)] {
        use_slot(&mut app, client, 4);
        choose(&mut app, entity, client, slot);
    }
    tick(&mut app, START_DELAY + 10);
    assert_eq!(map_of(&app, first), (id, "eight".into(), false));
}

#[test]
fn the_leave_item_returns_to_the_lobby_and_waiting_items_stay_put() {
    let mut app = setup(true);
    let (first, mut client) = connect(&mut app, "First");
    queue(&mut client, Mode::Solo);
    tick(&mut app, 3);
    let id = match_of(&app, Mode::Solo);
    assert_eq!(item(&app, first, 44), (ItemKind::RedBed, 1));
    // With one map there is nothing to vote on.
    assert_eq!(item(&app, first, 40).0, ItemKind::Air);
    client.send(&click(&app, first, 44, 0, ClickMode::Click));
    tick(&mut app, 2);
    assert_eq!(item(&app, first, 44), (ItemKind::RedBed, 1));
    assert!(app.world().get::<CursorItem>(first).unwrap().0.is_empty());

    use_slot(&mut app, &mut client, 8);
    tick(&mut app, 5);
    assert_eq!(player(&app, first).life, Life::Lobby);
    assert_eq!(item(&app, first, 44).0, ItemKind::Air);
    assert!(app.world().get_entity(id).is_none());
}

/// Right-clicks the lobby guide of a mode.
fn ask_guide(app: &mut App, player: Entity, client: &mut MockClientHelper, mode: Mode) {
    let world = app.world_mut();
    let mut guides = world.query::<(&Npc, &EntityId, &Position)>();
    let (id, position) = guides
        .iter(world)
        .find_map(|(npc, id, position)| match npc.kind {
            Kind::Queue(found) if found == mode => Some((id.get(), position.0)),
            _ => None,
        })
        .expect("a guide for the mode");
    move_player(app, player, position + DVec3::Z);
    client.send(&PlayerInteractEntityC2s {
        entity_id: VarInt(id),
        interact: EntityInteraction::Interact(Hand::Main),
        sneaking: false,
    });
    tick(app, 3);
}

#[test]
fn a_guide_offers_the_maps_and_a_chosen_one_is_kept() {
    let mut app = two_maps();
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    let (second, mut other) = connect(&mut app, "Second");
    tick(&mut app, 2);
    ask_guide(&mut app, first, &mut client, Mode::Solo);
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Join));
    choose(&mut app, first, &mut client, 2);
    assert_eq!(map_of(&app, first).1, "other");
    assert!(map_of(&app, first).2);
    // A chosen map is not voted away.
    assert_eq!(item(&app, first, 40).0, ItemKind::Air);
    assert_eq!(menus(&mut app), 0);

    // "Random map" joins the match that waits.
    ask_guide(&mut app, second, &mut other, Mode::Solo);
    choose(&mut app, second, &mut other, 0);
    assert_eq!(map_of(&app, second), map_of(&app, first));
}

#[test]
fn a_guide_joins_at_once_when_there_is_one_map() {
    let mut app = setup(true);
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 2);
    ask_guide(&mut app, first, &mut client, Mode::Doubles);
    assert!(app.world().get::<OpenInventory>(first).is_none());
    assert_eq!(map_of(&app, first).1, "eight");
}

#[test]
fn matches_that_move_leave_nothing_behind() {
    let mut app = two_maps();
    leaving_is_final(&mut app);
    let [(first, mut client), (_, mut other)] =
        ["First", "Second"].map(|name| connect(&mut app, name));
    tick(&mut app, 3);
    let mut counts = Vec::new();
    for _ in 0..5 {
        queue(&mut client, Mode::Solo);
        queue(&mut other, Mode::Solo);
        tick(&mut app, 3);
        let (_, name, _) = map_of(&app, first);
        use_slot(&mut app, &mut client, 4);
        // Votes for the map that is not this one.
        choose(&mut app, first, &mut client, i16::from(name == "eight"));
        tick(&mut app, START_DELAY + 40);
        assert_ne!(map_of(&app, first).1, name);
        command(&mut client, "lobby");
        tick(&mut app, RESET_DELAY + 8);
        assert_eq!(player(&app, first).life, Life::Lobby);
        client.clear_received();
        other.clear_received();
        counts.push(app.world().entities().len());
    }
    assert!(counts.iter().all(|count| *count == counts[0]), "{counts:?}");
}

#[test]
fn a_forced_start_survives_the_vote() {
    let mut app = two_maps();
    app.insert_resource(crate::game::Development(false));
    let [(first, mut client), (_, mut other)] =
        ["First", "Second"].map(|name| connect(&mut app, name));
    queue(&mut client, Mode::Solo);
    queue(&mut other, Mode::Solo);
    tick(&mut app, 3);
    let old = map_of(&app, first).0;
    use_slot(&mut app, &mut client, 4);
    choose(&mut app, first, &mut client, 1);
    // An admin's `/start`.
    let now = app.world().resource::<Server>().current_tick();
    let mut game = app.world_mut().get_mut::<Match>(old).unwrap();
    assert!(game.force_start(now));
    tick(&mut app, 10);
    assert_eq!(map_of(&app, first).1, "other");
    assert_eq!(player(&app, first).life, Life::Alive);
}
