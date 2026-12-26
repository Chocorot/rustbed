use super::{skin_uuid, Kind, Npc};
use crate::game::hologram::Hologram;
use crate::game::support::*;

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

fn find(app: &mut App, wanted: impl Fn(Kind) -> bool) -> (Entity, i32, DVec3, Entity) {
    let mut npcs = app
        .world_mut()
        .query::<(Entity, &Npc, &EntityId, &Position, &EntityLayerId)>();
    let (entity, _, id, position, layer) = npcs
        .iter(app.world())
        .find(|(_, npc, ..)| wanted(npc.kind))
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
    let (_, id, position, _) = find(&mut app, |kind| matches!(kind, Kind::Queue(Mode::Solo)));
    move_player(&mut app, first, position + DVec3::Z * 2.0);
    click_on(&mut client, id);
    tick(&mut app, 22);
    assert_eq!(player(&app, first).life, Life::Waiting);
    let mut signs = app.world_mut().query::<&Hologram>();
    let found = signs
        .iter(app.world())
        .any(|sign| sign.lines.iter().any(|line| line == "§e1 Players"));
    assert!(found);
}

#[test]
fn a_keeper_serves_their_own_team() {
    let mut app = setup(true);
    let [(first, mut client, _), _other] = solo(&mut app);
    let team = player(&app, first).team.unwrap();
    let keeper = |app: &mut App, own: bool| {
        find(
            app,
            |kind| matches!(kind, Kind::Shop { team: t, upgrades: false } if (t == team) == own),
        )
    };
    for (own, opens) in [(false, false), (true, true)] {
        let (_, id, position, _) = keeper(&mut app, own);
        move_player(&mut app, first, position);
        click_on(&mut client, id);
        tick(&mut app, 3);
        assert_eq!(app.world().get::<OpenInventory>(first).is_some(), opens);
    }
}

#[test]
fn characters_and_their_text_leave_with_their_match() {
    let mut app = setup(true);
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
    assert_eq!(before.0, 5);
    for _ in 0..3 {
        queue(&mut first, Mode::Solo);
        queue(&mut second, Mode::Solo);
        tick(&mut app, START_DELAY + 5);
        assert_eq!(count(&mut app).0, 5 + 16);
        command(&mut first, "lobby");
        tick(&mut app, RESET_DELAY + 8);
        command(&mut second, "lobby");
        tick(&mut app, 3);
        assert_eq!(count(&mut app), before);
    }
}
