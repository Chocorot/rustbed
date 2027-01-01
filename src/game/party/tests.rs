use valence::prelude::bevy_ecs::system::RunSystemOnce;

use super::Parties;
use crate::game::support::*;

type Someone = (Entity, MockClientHelper);

/// Connects players and puts them in one party, led by the first.
fn party<const N: usize>(app: &mut App, names: [&str; N]) -> [Someone; N] {
    let mut all = names.map(|name| connect(app, name));
    tick(app, 2);
    let members: Vec<_> = all.iter().map(|(member, _)| *member).collect();
    make_party(app, &members);
    hush(all.iter_mut().map(|(_, client)| client));
    all
}

/// Who of the party of a player is here, and who of them leads it.
fn here(app: &mut App, player: Entity) -> (Vec<Entity>, Option<Entity>) {
    let look = move |parties: Parties| {
        let Some(party) = parties.of(player) else {
            return (Vec::new(), None);
        };
        let online = party.online();
        let leader = online.iter().copied().find(|one| party.leads(*one));
        (online, leader)
    };
    app.world_mut().run_system_once(look)
}

/// `/p warp` of a leader, as it comes from the loader.
fn warp(app: &mut App, leader: Entity, players: &[Entity]) {
    let called = ToExtension::Called {
        leader: uuid(app, leader),
        players: players.iter().map(|player| uuid(app, *player)).collect(),
    };
    hear(app, called);
    tick(app, 5);
}

fn told(client: &mut MockClientHelper, text: &str) -> bool {
    let lines = said(client);
    lines.iter().any(|line| line.contains(text))
}

#[test]
fn a_party_queues_as_one_and_shares_a_team() {
    let mut app = setup(true);
    // Two who came first, so that taking turns would split the party.
    let (_, mut x) = connect(&mut app, "Other");
    queue(&mut x, Mode::Doubles);
    tick(&mut app, 2);
    let [(first, mut a), (second, mut b)] = party(&mut app, ["First", "Second"]);
    queue(&mut b, Mode::Doubles);
    tick(&mut app, 1);
    assert!(told(&mut b, "§cOnly the party leader can start a game."));
    queue(&mut a, Mode::Doubles);
    tick(&mut app, START_DELAY + 10);
    let team = |entity| player(&app, entity).team;
    assert_eq!(player(&app, first).life, Life::Alive);
    assert!(team(first).is_some());
    assert_eq!(team(first), team(second));
    assert_eq!(round(&app, Mode::Doubles).roster.len(), 3);
}

#[test]
fn one_team_alone_waits_for_others() {
    let mut app = setup(true);
    let [(_, mut a), _b] = party(&mut app, ["First", "Second"]);
    queue(&mut a, Mode::Doubles);
    tick(&mut app, 20);
    assert_eq!(round(&app, Mode::Doubles).phase, Phase::Waiting);
    // In Solo they play against each other.
    queue(&mut a, Mode::Solo);
    tick(&mut app, 5);
    assert!(matches!(round(&app, Mode::Solo).phase, Phase::Countdown(_)));
    assert_eq!(round(&app, Mode::Solo).roster.len(), 2);
}

#[test]
fn a_party_too_big_for_a_mode_is_told_so() {
    let mut app = setup(true);
    let names = ["P0", "P1", "P2", "P3", "P4", "P5", "P6", "P7", "P8"];
    let mut all = party(&mut app, names);
    queue(&mut all[0].1, Mode::Solo);
    tick(&mut app, 2);
    let text = "Your party has 9 players, but Solo is for 8 at most.";
    assert!(told(&mut all[0].1, text));
    assert!(all
        .iter()
        .all(|(e, _)| player(&app, *e).life == Life::Lobby));
    // A match without room for all of them is left alone.
    let (_, mut x) = connect(&mut app, "Other");
    queue(&mut x, Mode::Doubles);
    for name in ["O1", "O2", "O3", "O4", "O5", "O6", "O7"] {
        let (_, mut more) = connect(&mut app, name);
        queue(&mut more, Mode::Doubles);
    }
    tick(&mut app, 2);
    queue(&mut all[0].1, Mode::Doubles);
    tick(&mut app, 2);
    let id = player(&app, all[0].0).match_id.unwrap();
    assert!(all
        .iter()
        .all(|(e, _)| player(&app, *e).match_id == Some(id)));
    assert_eq!(app.world().get::<Match>(id).unwrap().roster.len(), 9);
}

#[test]
fn teams_hold_parties_together_as_far_as_they_fit() {
    let mut app = setup(true);
    let red = party(&mut app, ["A1", "A2", "A3"]);
    let blue = party(&mut app, ["B1", "B2", "B3"]);
    let green = party(&mut app, ["C1", "C2"]);
    let all = [&green[..], &red[..], &blue[..]].concat_entities();
    let mut teams = |roster: &[Entity], count, size| {
        let roster = roster.to_vec();
        let share = move |parties: Parties| parties.teams(&roster, count, size);
        app.world_mut().run_system_once(share)
    };
    // 4v4: threes are whole, and the pair fills the gaps.
    assert_eq!(teams(&all, 2, 4), [0, 1, 0, 0, 0, 1, 1, 1]);
    // 3s: everyone has a team of their own.
    assert_eq!(teams(&all, 4, 3), [2, 2, 0, 0, 0, 1, 1, 1]);
    // A party of three in Doubles: two and one.
    assert_eq!(teams(&all[2..5], 8, 2), [0, 0, 1]);
}

trait Entities {
    fn concat_entities(&self) -> Vec<Entity>;
}

impl Entities for [&[Someone]; 3] {
    fn concat_entities(&self) -> Vec<Entity> {
        self.iter()
            .flat_map(|group| group.iter().map(|(entity, _)| *entity))
            .collect()
    }
}

#[test]
fn only_members_who_are_in_this_mode_count() {
    let mut app = setup(true);
    let [(first, _a), (second, _b), (third, _c)] = party(&mut app, ["First", "Second", "Third"]);
    let all = vec![first, second, third];
    assert_eq!(here(&mut app, second), (all, Some(first)));
    // The leader is in another mode, or nobody leads for now.
    app.world_mut().entity_mut(first).insert(Despawned);
    tick(&mut app, 3);
    assert_eq!(here(&mut app, second), (vec![second, third], None));
    let mut parties = app.world_mut().resource_mut::<gate::Parties>();
    parties.0[0].members.remove(0);
    parties.0[0].led = false;
    assert_eq!(here(&mut app, second), (vec![second, third], None));
    app.world_mut().resource_mut::<gate::Parties>().0.clear();
    assert_eq!(here(&mut app, second), (Vec::new(), None));
}

#[test]
fn warp_calls_the_party_to_the_leader() {
    let mut app = setup(true);
    let [(first, mut a), (second, mut b)] = party(&mut app, ["First", "Second"]);
    queue(&mut a, Mode::Solo);
    tick(&mut app, 3);
    let id = player(&app, first).match_id;
    command(&mut b, "l");
    tick(&mut app, 5);
    assert_eq!(player(&app, second).life, Life::Lobby);
    hush([&mut a]);
    warp(&mut app, first, &[second]);
    assert_eq!(player(&app, second).match_id, id);
    assert_eq!(player(&app, second).life, Life::Waiting);
    assert!(told(&mut a, "Called §b1 §eof your party here."));
    // Who is there already is not called again.
    warp(&mut app, first, &[second]);
    assert!(told(&mut a, "§cNobody of your party can be called here."));
    // To the lobby as well.
    command(&mut a, "l");
    tick(&mut app, 5);
    warp(&mut app, first, &[second]);
    assert_eq!(player(&app, second).life, Life::Lobby);
}
