use rustgate_sdk::link::message::CALLED;
use rustgate_sdk::players::Arrival;

use crate::config::TO_HUB;
use crate::game::support::*;

/// A player who comes from the main lobby, with something for Rustbed.
fn arrive(app: &mut App, name: &str, data: &str) -> (Entity, MockClientHelper) {
    let (client, helper) = testing::create_mock_client(name);
    let arrival = Arrival {
        from: Some("lobby".into()),
        data: data.into(),
        ..Arrival::default()
    };
    (app.world_mut().spawn((client, arrival)).id(), helper)
}

#[test]
fn a_guide_elsewhere_can_lead_right_into_a_match() {
    let mut app = setup(true);
    let (first, _a) = arrive(&mut app, "First", "");
    let (second, _b) = arrive(&mut app, "Second", "solo");
    let (third, mut c) = arrive(&mut app, "Third", "chess");
    tick(&mut app, 4);
    assert_eq!(player(&app, first).life, Life::Lobby);
    assert_eq!(player(&app, second).life, Life::Waiting);
    assert_eq!(round(&app, Mode::Solo).roster, [second]);
    assert_eq!(player(&app, third).life, Life::Lobby);
    let lines = said(&mut c);
    let told = |line: &String| line.contains("There is no mode chess.");
    assert!(lines.iter().any(told), "{lines:?}");
}

#[test]
fn a_member_who_follows_joins_the_match_of_the_leader() {
    let mut app = setup(true);
    let (leader, mut a) = arrive(&mut app, "Leader", "solo");
    tick(&mut app, 4);
    let (member, _b) = arrive(&mut app, "Member", CALLED);
    make_party(&mut app, &[leader, member]);
    tick(&mut app, 4);
    let id = player(&app, leader).match_id;
    assert!(id.is_some());
    assert_eq!(player(&app, member).match_id, id);
    // Here before the leader has chosen: the queue takes them along later.
    command(&mut a, "lobby");
    tick(&mut app, 4);
    let (late, _c) = arrive(&mut app, "Late", CALLED);
    let mut parties = app.world_mut().resource_mut::<gate::Parties>();
    parties.0.clear();
    make_party(&mut app, &[leader, late]);
    tick(&mut app, 4);
    assert_eq!(player(&app, late).life, Life::Lobby);
    queue(&mut a, Mode::Doubles);
    tick(&mut app, 4);
    assert_eq!(player(&app, late).life, Life::Waiting);
}

/// Who is sent to the hub.
fn sent(loader: &mut Overheard) -> Vec<Uuid> {
    let sent = loader.take().into_iter().filter_map(|message| {
        let ToLoader::Send { player, to, .. } = message else {
            return None;
        };
        assert_eq!(to, None, "the loader knows where the hub is");
        Some(player)
    });
    sent.collect()
}

#[test]
fn a_host_can_send_everyone_back_to_the_hub_after_a_match() {
    let mut app = setup(true);
    let mut loader = overhear(&mut app);
    let (first, mut a) = arrive(&mut app, "First", "solo");
    let (_, _b) = arrive(&mut app, "Second", "");
    tick(&mut app, 4);
    command(&mut a, "lobby");
    tick(&mut app, 4);
    assert!(sent(&mut loader).is_empty(), "the lobby is here");

    app.world_mut().resource_mut::<Settings>().return_to = TO_HUB.into();
    tick(&mut app, 4);
    assert!(sent(&mut loader).is_empty(), "nobody left a match");
    queue(&mut a, Mode::Solo);
    tick(&mut app, 4);
    command(&mut a, "lobby");
    tick(&mut app, 4);
    assert_eq!(sent(&mut loader), [uuid(&app, first)]);
    tick(&mut app, 4);
    assert!(sent(&mut loader).is_empty(), "once is enough");
}

#[test]
fn the_loader_hears_where_everyone_is() {
    let mut app = setup(true);
    let mut loader = overhear(&mut app);
    let mut places = |app: &App, who: Entity| -> Vec<(String, String)> {
        let own = uuid(app, who);
        let all = loader.take().into_iter();
        let places = all.filter_map(|message| match message {
            ToLoader::Place { player, text, room } if player == own => Some((text, room)),
            _ => None,
        });
        places.collect()
    };
    let (first, mut a) = arrive(&mut app, "First", "");
    let (_, mut b) = arrive(&mut app, "Second", "");
    tick(&mut app, 3);
    let lobby = ("in the lobby".to_owned(), "rustbed".to_owned());
    assert_eq!(places(&app, first), [lobby]);
    queue(&mut a, Mode::Solo);
    tick(&mut app, 3);
    let waiting = places(&app, first);
    assert_eq!(waiting.len(), 1, "only what is new is told");
    assert_eq!(waiting[0].0, "waiting for Solo");
    queue(&mut b, Mode::Solo);
    tick(&mut app, START_DELAY + 42);
    let playing = places(&app, first);
    assert_eq!(playing[0].0, "playing Solo");
    assert_eq!(playing[0].1, waiting[0].1, "both are in one room");
    command(&mut a, "lobby");
    tick(&mut app, 4);
    assert_eq!(places(&app, first).last().unwrap().0, "in the lobby");
}
