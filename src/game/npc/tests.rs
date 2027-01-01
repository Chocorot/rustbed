use super::{skin_uuid, Npc, OnClick};
use crate::game::hologram::Hologram;
use crate::game::support::*;
use crate::maps::places::Click;

/// What Java makes of an ID, which is what picks a default skin.
fn java_hash(id: Uuid) -> i32 {
    let bits = id.as_u128();
    (0..4).fold(0, |hash, word| hash ^ (bits >> (word * 32)) as i32)
}

#[test]
fn the_id_picks_the_skin() {
    for (number, skin) in [(1, 0), (2, 5), (77, 16), (1000, 17)] {
        let hash = java_hash(skin_uuid(number, skin));
        assert_eq!(hash.rem_euclid(18), skin as i32);
    }
    assert_ne!(skin_uuid(1, 5), skin_uuid(2, 5));
}

fn find(app: &mut App, wanted: impl Fn(&Click) -> bool) -> (Entity, i32, DVec3, Entity) {
    let mut npcs = app
        .world_mut()
        .query::<(Entity, &OnClick, &EntityId, &Position, &EntityLayerId)>();
    let (entity, _, id, position, layer) = npcs
        .iter(app.world())
        .find(|(_, click, ..)| wanted(&click.0))
        .expect("such a character");
    (entity, id.get(), position.0, layer.0)
}

fn click_on(client: &mut MockClientHelper, id: i32) {
    client.send(&PlayerInteractEntityC2s {
        entity_id: VarInt(id),
        interact: EntityInteraction::Interact(Hand::Main),
        sneaking: false,
    });
}

#[test]
fn a_guide_queues_and_counts_its_players() {
    let mut app = setup(true);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    let (_, id, position, _) = find(&mut app, |click| *click == Click::Play(Mode::Solo));
    move_player(&mut app, first, position + DVec3::Z * 2.0);
    click_on(&mut client, id);
    tick(&mut app, 3);
    // "Play" in its menu.
    client.send(&click(&app, first, 11, 0, ClickMode::Click));
    tick(&mut app, 22);
    assert_eq!(player(&app, first).life, Life::Waiting);
    let mut signs = app.world_mut().query::<&Hologram>();
    let found = signs
        .iter(app.world())
        .any(|sign| sign.lines.iter().any(|line| line == "§e1 Players"));
    assert!(found);
}

#[test]
fn a_keeper_serves_every_team() {
    let mut app = setup(true);
    let [(first, mut client, _), (_, _, enemy)] = solo(&mut app);
    let team = player(&app, first).team.unwrap();
    for own in [false, true] {
        let base = if own { team } else { enemy.index };
        let position = arena::feet(round(&app, Mode::Solo).base(base).keeper(false));
        let mut npcs = app.world_mut().query::<(&OnClick, &EntityId, &Position)>();
        let (_, id, _) = npcs
            .iter(app.world())
            .find(|(click, _, at)| click.0 == Click::Shop && at.0.distance_squared(position) < 1.0)
            .expect("a keeper at the base");
        let id = id.get();
        move_player(&mut app, first, position);
        click_on(&mut client, id);
        tick(&mut app, 3);
        assert!(app.world().get::<OpenInventory>(first).is_some());
        give(&mut app, first, 9, ItemKind::IronIngot, 4);
        buy(&mut app, first, "wool");
        tick(&mut app, 2);
        let wool = round(&app, Mode::Solo).base(team).wool().0;
        let inventory = app.world().get::<Inventory>(first).unwrap();
        let bought = crate::game::items::balance(inventory, wool);
        assert_eq!(bought, if own { 32 } else { 16 }, "of the own color");
        app.world_mut().entity_mut(first).remove::<OpenInventory>();
        tick(&mut app, 2);
    }
}

#[test]
fn upgrades_bought_at_an_enemy_base_are_for_the_own_team() {
    let mut app = setup(true);
    let [(first, _client, _), (_, _, enemy)] = solo(&mut app);
    let team = player(&app, first).team.unwrap();
    move_player(&mut app, first, arena::feet(enemy.keeper(true)));
    give(&mut app, first, 9, ItemKind::Diamond, 8);
    buy(&mut app, first, "sharpness");
    tick(&mut app, 2);
    let game = round(&app, Mode::Solo);
    assert!(game.teams[team].upgrades.sharpness);
    assert!(!game.teams[enemy.index].upgrades.sharpness);
}

#[test]
fn characters_and_their_text_leave_with_their_match() {
    let mut app = setup(true);
    stand_in(&mut app);
    leaving_is_final(&mut app);
    let (_, mut first) = connect(&mut app, "First");
    let (_, mut second) = connect(&mut app, "Second");
    tick(&mut app, 3);
    let count = |app: &mut App| {
        let npcs = app.world_mut().query::<&Npc>().iter(app.world()).count();
        let signs = app
            .world_mut()
            .query::<&Hologram>()
            .iter(app.world())
            .count();
        (npcs, signs)
    };
    let before = count(&mut app);
    assert_eq!(before.0, 6);
    for _ in 0..3 {
        queue(&mut first, Mode::Solo);
        queue(&mut second, Mode::Solo);
        tick(&mut app, START_DELAY + 5);
        assert_eq!(count(&mut app).0, 6 + 16);
        command(&mut first, "lobby");
        tick(&mut app, RESET_DELAY + 8);
        command(&mut second, "lobby");
        tick(&mut app, 3);
        assert_eq!(count(&mut app), before);
    }
}
