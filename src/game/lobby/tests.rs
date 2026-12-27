use super::{NewLobby, LEAVING_TICKS};
use crate::game::support::*;

#[test]
fn everyone_in_the_lobby_goes_along_and_can_queue_there() {
    let mut app = setup(true);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    let old = app.world().resource::<Layers>().lobby;
    let count = app.world().entities().len();
    hush([&mut client]);
    let mut lobby = crate::arena::lobby();
    let mut places = lobby.places.clone();
    if let Some(spawn) = &mut places.spawn {
        spawn.at = DVec3::new(4.5, 65.0, 4.5);
    }
    lobby.set_places(places);
    app.world_mut().send_event(NewLobby(lobby));
    tick(&mut app, 4);
    assert_ne!(app.world().resource::<Layers>().lobby, old);
    assert_eq!(player(&app, first).life, Life::Lobby);
    assert_placed_after_respawn(&mut client, DVec3::new(4.5, 65.0, 4.5), 0);
    tick(&mut app, LEAVING_TICKS + 3);
    assert!(app.world().get_entity(old).is_none());
    assert_eq!(app.world().entities().len(), count);
    queue(&mut client, Mode::Solo);
    tick(&mut app, 4);
    assert_eq!(player(&app, first).life, Life::Waiting);
}

#[test]
fn moves_are_heard_less_often_in_a_crowded_lobby_but_not_in_a_match() {
    use crate::net::Pace;
    let mut app = setup(true);
    let mut clients: Vec<_> = (0..32)
        .map(|n| {
            let (entity, client) = connect(&mut app, &format!("P{n}"));
            app.world_mut().entity_mut(entity).insert(Pace::default());
            (entity, client)
        })
        .collect();
    tick(&mut app, 3);
    let pace = |app: &App, entity| app.world().get::<Pace>(entity).unwrap().get();
    assert!(clients.iter().all(|(entity, _)| pace(&app, *entity) == 3));

    queue(&mut clients[0].1, Mode::Solo);
    tick(&mut app, 4);
    assert_eq!(pace(&app, clients[0].0), 1);
    assert_eq!(pace(&app, clients[1].0), 3);
    // Thirty are no crowd.
    queue(&mut clients[1].1, Mode::Solo);
    tick(&mut app, 4);
    assert_eq!(pace(&app, clients[2].0), 1);
}
