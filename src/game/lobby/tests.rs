use super::{NewLobby, LEAVING_TICKS};
use crate::game::support::*;
use crate::maps::Lobby;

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
    use rustgate_sdk::pace::Pace;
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

#[test]
fn a_gate_takes_players_of_the_lobby_to_where_it_leads() {
    let mut app = setup(true);
    let (walker, mut client) = connect(&mut app, "Walker");
    let (fighter, mut other) = connect(&mut app, "Fighter");
    tick(&mut app, 3);
    queue(&mut other, Mode::Solo);
    tick(&mut app, 4);
    let gate = "spawn = { at = [0.5, 65, 0.5] }\n[[gate]]\nid = \"a\"\nfrom = [5, 65, -300]\n\
                to = [5, 300, 300]\nleads = { at = [-3.5, 66, 2.5], yaw = 90 }";
    let places = crate::maps::places::parse(gate).unwrap();
    app.world_mut().resource_mut::<Lobby>().set_places(places);
    let place = |app: &mut App, entity, x| {
        let height = app.world().get::<Position>(entity).unwrap().0.y;
        let at = DVec3::new(x, height, 0.5);
        app.world_mut().get_mut::<Position>(entity).unwrap().0 = at;
        tick(app, 1);
        app.world().get::<Position>(entity).unwrap().0
    };
    assert_eq!(place(&mut app, walker, 4.0).x, 4.0);
    hush([&mut client]);
    let arrived = DVec3::new(-3.5, 66.0, 2.5);
    assert_eq!(place(&mut app, walker, 4.8), arrived);
    assert_eq!(app.world().get::<Look>(walker).unwrap().yaw, 90.0);
    let frames = client.collect_received().0;
    assert_placed(&frames, arrived);
    // It is in the lobby, not at the same place of a match.
    assert_eq!(place(&mut app, fighter, 5.5).x, 5.5);
}

fn assert_placed(frames: &[valence::protocol::decode::PacketFrame], position: DVec3) {
    use valence::protocol::packets::play::PlayerPositionLookS2c;
    use valence::protocol::Packet;
    let mut sent = frames.iter().rev();
    let teleport = sent.find(|frame| frame.id == PlayerPositionLookS2c::ID);
    let teleport = teleport.expect("the client is told");
    let teleport = teleport.decode::<PlayerPositionLookS2c>().unwrap();
    assert_eq!((teleport.position, teleport.yaw), (position, 90.0));
}
