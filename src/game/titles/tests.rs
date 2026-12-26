use crate::game::support::*;
use valence::protocol::packets::play::{SubtitleS2c, TitleS2c};

/// The titles and subtitles a client got, as "title|subtitle".
fn titles(client: &mut MockClientHelper) -> Vec<String> {
    let frames = client.collect_received().0;
    client.clear_received();
    let mut under = String::new();
    let mut found = Vec::new();
    for frame in frames.iter() {
        if frame.id == SubtitleS2c::ID {
            let packet = frame.decode::<SubtitleS2c>().unwrap();
            under = packet.subtitle_text.to_legacy_lossy();
        } else if frame.id == TitleS2c::ID {
            let packet = frame.decode::<TitleS2c>().unwrap();
            found.push(format!("{}|{under}", packet.title_text.to_legacy_lossy()));
        }
    }
    found
}

#[track_caller]
fn assert_has(found: &[String], part: &str) {
    assert!(found.iter().any(|t| t.contains(part)), "{part}: {found:#?}");
}

#[test]
fn a_match_is_told_in_titles() {
    let mut app = setup(true);
    let players = ["First", "Second", "Third"].map(|name| connect(&mut app, name));
    let [(first, mut a), (_, mut b), (_, mut c)] = players;
    for client in [&mut a, &mut b, &mut c] {
        queue(client, Mode::Solo);
    }
    tick(&mut app, START_DELAY + 42);
    let found = titles(&mut a);
    assert_has(&found, "BED WARS");
    assert_has(&found, "§l5");
    hush([&mut b, &mut c]);

    // The bed goes: only its team is shouted at.
    let team = player(&app, first).team.unwrap();
    let id = match_of(&app, Mode::Solo);
    app.world_mut().get_mut::<Match>(id).unwrap().teams[team].bed = false;
    app.world_mut().send_event(signals::BedBroken {
        id,
        team,
        breaker: first,
    });
    tick(&mut app, 2);
    assert_has(&titles(&mut a), "BED DESTROYED!");
    assert_eq!(titles(&mut b), [""; 0]);

    drop_into_void(&mut app, first);
    tick(&mut app, 3);
    assert_has(&titles(&mut a), "YOU DIED!");
}

#[test]
fn a_respawn_is_counted_down() {
    let mut app = setup(true);
    let [(first, mut client, _), _other] = solo(&mut app);
    hush([&mut client]);
    drop_into_void(&mut app, first);
    tick(&mut app, RESPAWN_DELAY + 5);
    let found = titles(&mut client);
    for left in (1..=5).rev() {
        assert_has(&found, &format!("respawn in §c{left} "));
    }
    assert_has(&found, "RESPAWNED!");
    assert_eq!(found.len(), 6, "once each: {found:#?}");
}

#[test]
fn what_is_picked_up_together_is_counted_together() {
    let mut app = setup(true);
    let [(first, _client, _), _] = solo(&mut app);
    record::<crate::game::ui::ShowActionBar>(&mut app);
    let id = match_of(&app, Mode::Solo);
    let pick = |app: &mut App, kinds: &[(ItemKind, i8)]| {
        for &(item, count) in kinds {
            app.world_mut().send_event(signals::ItemPickedUp {
                id,
                player: first,
                dropped: Default::default(),
                item,
                count,
                partial: false,
            });
        }
        app.update();
        let said = recorded::<crate::game::ui::ShowActionBar>(app);
        said.last().unwrap().text.clone()
    };
    let (iron, gold) = (ItemKind::IronIngot, ItemKind::GoldIngot);
    assert_eq!(
        pick(&mut app, &[(iron, 3), (gold, 1), (iron, 2)]),
        "§f+5 Iron  §6+1 Gold"
    );
    tick(&mut app, 10);
    assert_eq!(pick(&mut app, &[(gold, 2)]), "§f+5 Iron  §6+3 Gold");
    tick(&mut app, 40);
    assert_eq!(pick(&mut app, &[(iron, 1)]), "§f+1 Iron");
}
