//! A program behind the service, as Rustbed sees it.

use std::time::Duration;

use rustgate_sdk::service::{Heard, Visit};
use rustgate_sdk::testing::Workshop;
use valence::protocol::packets::play::PositionAndOnGroundC2s;

use super::*;
use crate::game::support::*;

type Guest = Visit<ToBots, FromBots>;

const LONG: Duration = Duration::from_secs(10);

/// The game with the service. The bots need nobody who stands in.
fn server() -> (App, Workshop) {
    let mut workshop = Workshop::new(std::env::temp_dir());
    let mut app = setup(false);
    offer(&mut app, &mut workshop.start).unwrap();
    (app, workshop)
}

fn until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    for _ in 0..5_000 {
        if done(app) {
            return;
        }
        app.update();
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("never: {what}");
}

fn come(app: &mut App, workshop: &Workshop) -> Guest {
    let guest = workshop.visit(SERVICE, "robots");
    until(app, "the program is let in", |app| {
        app.world().resource::<Crew>().is_here()
    });
    guest
}

/// All that a program hears up to the next frame, and that.
fn next(guest: &Guest) -> (Vec<ToBots>, feed::Frame) {
    let mut before = Vec::new();
    loop {
        match guest.wait(LONG) {
            Heard::Said(ToBots::Frame(frame)) => return (before, frame),
            Heard::Said(other) => before.push(other),
            silence => panic!("{silence:?}"),
        }
    }
}

fn answer(guest: &Guest, answer: feed::Answer) {
    guest.tell(&FromBots::Answer(answer));
}

/// Plays on for a while with bots that stand still. Returns the last frame.
fn stand_by(app: &mut App, guest: &Guest, ticks: i64) -> feed::Frame {
    let mut last = feed::Frame::default();
    for _ in 0..ticks {
        app.update();
        last = next(guest).1;
        answer(guest, stay_put(&last));
    }
    last
}

#[test]
fn a_program_is_told_what_it_needs_and_moves_its_bots() {
    let (mut app, workshop) = server();
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    said(&mut client);
    command(&mut client, "playbots pro 1");
    tick(&mut app, 3);
    assert_eq!(player(&app, first).match_id, None, "nobody plays them");
    let lines = said(&mut client);
    assert!(lines.iter().any(|l| l.contains("no bots")), "{lines:?}");

    let guest = come(&mut app, &workshop);
    command(&mut client, "playbots pro 1");
    let (mut rules, mut maps, mut shops) = (0, Vec::new(), Vec::new());
    let (mut joins, mut rounds) = (Vec::new(), Vec::new());
    let mut last = feed::Frame::default();
    for _ in 0..5 * 20 + 60 {
        app.update();
        let (before, frame) = next(&guest);
        for message in before {
            match message {
                ToBots::Rules(_) => rules += 1,
                ToBots::Map(map) => maps.push(map.id),
                ToBots::Shop(shop) => shops.push(shop.id),
                ToBots::Frame(_) => unreachable!(),
            }
        }
        joins.extend(frame.bots.iter().filter_map(|bot| bot.joins.clone()));
        for begins in frame.rounds.iter().filter_map(|one| one.begins) {
            // They come before whoever needs them.
            assert!(maps.contains(&begins.map) && shops.contains(&begins.shop));
            rounds.push(begins);
        }
        answer(&guest, stay_put(&frame));
        last = frame;
    }
    assert!(rules >= 1);
    assert_eq!((maps.len(), shops.len(), rounds.len()), (1, 1, 1));
    assert_eq!(joins.len(), 1, "{joins:?}");
    assert_eq!(joins[0].level, "pro");
    let id = player(&app, first).match_id.unwrap();
    assert!(app.world().get::<Match>(id).unwrap().playing());

    // It walks, as far as the game can tell.
    let (own, place) = (&last.bots[0], &last.rounds[0]);
    assert_eq!(own.life, feed::Life::Alive);
    assert_eq!(place.figures.len(), 2);
    let figure = place.figures.iter().find(|figure| figure.id == own.id);
    let feet = DVec3::from(figure.unwrap().feet);
    for step in 1..=5 {
        app.update();
        let frame = next(&guest).1;
        let position = feet + DVec3::X * 0.2 * f64::from(step);
        let walk = PositionAndOnGroundC2s {
            position,
            on_ground: true,
        };
        let acts = feed::Acts {
            id: own.id,
            ping: 100,
            packets: bots::packet(&walk).into_iter().collect(),
        };
        let bots = vec![acts];
        let tick = frame.tick;
        answer(&guest, feed::Answer { tick, bots });
    }
    let bot = Entity::try_from_bits(own.id).unwrap();
    until(&mut app, "the last step counts", |app| {
        let way = app.world().get::<Position>(bot).unwrap().0 - feet;
        (way - DVec3::X).length() < 0.01
    });
    assert_eq!(app.world().get::<Ping>(bot).unwrap().0, 100);
}

#[test]
fn a_program_that_goes_ends_the_matches_of_its_bots_and_another_can_come() {
    let (mut app, workshop) = server();
    let (first, mut client) = connect(&mut app, "First");
    let guest = come(&mut app, &workshop);
    // One at a time.
    let second: Guest = workshop.visit(SERVICE, "others");
    until(&mut app, "the second one has to go", |_| {
        second.wait(Duration::ZERO) == Heard::Over
    });
    for guest in [Some(guest), None] {
        let guest = guest.unwrap_or_else(|| come(&mut app, &workshop));
        said(&mut client);
        command(&mut client, "playbots noob 2");
        let frame = stand_by(&mut app, &guest, 30);
        assert_eq!(frame.bots.len(), 2);
        assert!(player(&app, first).match_id.is_some());
        drop(guest);
        until(&mut app, "everyone is back in the lobby", |app| {
            player(app, first).life == Life::Lobby
        });
        assert!(!app.world().resource::<Crew>().is_here());
        let lines = said(&mut client);
        let told = lines.iter().any(|l| l.contains("bots had to leave"));
        assert!(told, "{lines:?}");
        until(&mut app, "the bots are gone", |app| {
            let world = app.world_mut();
            world.query::<&Bot>().iter(world).next().is_none()
        });
    }
}

#[test]
fn a_program_that_says_nothing_has_to_go_but_only_while_there_are_bots() {
    let (mut app, workshop) = server();
    let (_, mut client) = connect(&mut app, "First");
    let guest = come(&mut app, &workshop);
    tick(&mut app, SILENCE + 50);
    assert!(app.world().resource::<Crew>().is_here());
    command(&mut client, "playbots noob 1");
    tick(&mut app, SILENCE - 20);
    assert!(app.world().resource::<Crew>().is_here());
    tick(&mut app, 50);
    assert!(!app.world().resource::<Crew>().is_here());
    while guest.wait(LONG) != Heard::Over {}
}
