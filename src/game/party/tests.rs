use super::Parties;
use crate::game::support::*;

type Someone = (Entity, MockClientHelper);

/// Connects players and puts them in one party, led by the first.
fn party<const N: usize>(app: &mut App, names: [&str; N]) -> [Someone; N] {
    let mut all = names.map(|name| connect(app, name));
    tick(app, 2);
    for (index, name) in names.iter().enumerate().skip(1) {
        command(&mut all[0].1, &format!("p {name}"));
        tick(app, 1);
        command(&mut all[index].1, "p accept");
        tick(app, 1);
    }
    hush(all.iter_mut().map(|(_, client)| client));
    all
}

fn size(app: &App, player: Entity) -> usize {
    let parties = app.world().resource::<Parties>();
    parties.of(player).map_or(0, |party| party.online().len())
}

fn leads(app: &App, player: Entity) -> bool {
    let parties = app.world().resource::<Parties>();
    parties.of(player).is_some_and(|party| party.leads(player))
}

fn told(client: &mut MockClientHelper, text: &str) -> bool {
    let lines = said(client);
    lines.iter().any(|line| line.contains(text))
}

#[test]
fn an_invite_has_buttons_and_is_accepted_or_denied() {
    use valence::protocol::packets::play::GameMessageS2c;
    let mut app = setup(true);
    let [(first, mut a), (second, mut b), (third, mut c)] =
        ["First", "Second", "Third"].map(|name| connect(&mut app, name));
    tick(&mut app, 2);
    hush([&mut a, &mut b, &mut c]);
    command(&mut a, "party second");
    command(&mut a, "p Third");
    tick(&mut app, 2);
    let frames = b.collect_received().0;
    let json: String = frames
        .iter()
        .filter(|frame| frame.id == GameMessageS2c::ID)
        .map(|frame| frame.decode::<GameMessageS2c>().unwrap())
        .map(|packet| serde_json::to_string(&packet.chat).unwrap())
        .collect();
    for word in ["accept", "deny"] {
        let click = format!(r#""action":"run_command","value":"/party {word} First""#);
        assert!(json.contains(&click), "{json}");
    }
    hush([&mut a, &mut b]);
    command(&mut b, "party accept First");
    command(&mut c, "party deny First");
    tick(&mut app, 2);
    assert!(told(&mut a, "Second §ejoined the party"));
    assert_eq!((size(&app, first), size(&app, second)), (2, 2));
    assert_eq!(size(&app, third), 0);
    // Who said no is not asked again at once.
    command(&mut a, "p Third");
    tick(&mut app, 2);
    assert!(told(&mut a, "§cThird was invited a moment ago."));
    // An invite cannot be accepted twice, and nobody joins without one.
    command(&mut c, "p accept First");
    tick(&mut app, 2);
    assert!(told(&mut c, "§cThere is no such party invite."));
}

#[test]
fn an_invite_runs_out_and_the_party_with_it() {
    let mut app = setup(true);
    let [(first, mut a), (_, mut b)] = ["First", "Second"].map(|name| connect(&mut app, name));
    tick(&mut app, 2);
    command(&mut a, "p Second");
    tick(&mut app, 1190);
    assert_eq!(size(&app, first), 1);
    hush([&mut a, &mut b]);
    tick(&mut app, 20);
    assert!(told(&mut a, "has run out"));
    assert_eq!(size(&app, first), 0);
    command(&mut b, "p accept First");
    tick(&mut app, 2);
    assert_eq!(size(&app, first), 0);
}

#[test]
fn ranks_decide_who_may_do_what() {
    let mut app = setup(true);
    let [(first, mut a), (second, mut b), (third, mut c)] =
        party(&mut app, ["First", "Second", "Third"]);
    for line in [
        "p kick Third",
        "p promote Third",
        "p disband",
        "p warp",
        "p Fourth",
    ] {
        command(&mut b, line);
        tick(&mut app, 1);
        assert!(
            said(&mut b).iter().any(|text| text.starts_with("§c")),
            "{line}"
        );
    }
    assert_eq!(size(&app, first), 3);
    command(&mut a, "p promote Second");
    tick(&mut app, 1);
    // A moderator kicks members, and not the leader.
    command(&mut b, "p kick First");
    command(&mut b, "p kick third");
    tick(&mut app, 2);
    assert_eq!((size(&app, first), size(&app, third)), (2, 0));
    command(&mut a, "p transfer Second");
    tick(&mut app, 1);
    assert!(leads(&app, second) && !leads(&app, first));
    hush([&mut a]);
    command(&mut a, "pl");
    tick(&mut app, 1);
    let lines = said(&mut a);
    assert!(
        lines.iter().any(|l| l.starts_with("§eLeader: §7Second")),
        "{lines:?}"
    );
    // The last one is not left in a party of one.
    command(&mut b, "p leave");
    tick(&mut app, 1);
    assert_eq!((size(&app, first), size(&app, second)), (0, 0));
    command(&mut c, "p list");
    tick(&mut app, 1);
    assert!(told(&mut c, "§cYou are not in a party."));
}

#[test]
fn party_chat_reaches_only_the_party() {
    let mut app = setup(true);
    let [(_, mut a), (_, mut b)] = party(&mut app, ["First", "Second"]);
    let (_, mut c) = connect(&mut app, "Third");
    tick(&mut app, 2);
    hush([&mut a, &mut b, &mut c]);
    command(&mut a, "pc hello there");
    command(&mut c, "pc nobody");
    tick(&mut app, 1);
    assert!(told(&mut a, "hello there"));
    assert!(told(&mut b, "§9Party §8> "));
    let lines = said(&mut c);
    assert_eq!(lines, ["§cYou are not in a party."]);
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
    let parties = app.world().resource::<Parties>();
    // 4v4: threes are whole, and the pair fills the gaps.
    let teams = parties.teams(&all, 2, 4);
    assert_eq!(teams, [0, 1, 0, 0, 0, 1, 1, 1]);
    // 3s: everyone has a team of their own.
    assert_eq!(parties.teams(&all, 4, 3), [2, 2, 0, 0, 0, 1, 1, 1]);
    // A party of three in Doubles: two and one.
    let teams = parties.teams(&all[2..5], 8, 2);
    assert_eq!(teams, [0, 0, 1]);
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
fn a_place_is_kept_for_who_disconnects() {
    let mut app = setup(true);
    let [(first, _a), (second, mut b), (third, _c)] = party(&mut app, ["First", "Second", "Third"]);
    let uuid = app.world().get::<UniqueId>(first).unwrap().0;
    app.world_mut().entity_mut(first).insert(Despawned);
    tick(&mut app, 3);
    assert_eq!(size(&app, second), 2);
    assert!(!leads(&app, second));
    // Back in time, still the leader.
    let (mock, _client) = testing::create_mock_client("First");
    let again = app.world_mut().spawn(mock).id();
    app.world_mut().entity_mut(again).insert(UniqueId(uuid));
    tick(&mut app, 3);
    assert!(leads(&app, again));
    assert_eq!(size(&app, second), 3);
    // Not back in time: another one leads.
    app.world_mut().entity_mut(again).insert(Despawned);
    hush([&mut b]);
    tick(&mut app, 6010);
    assert!(leads(&app, second));
    assert_eq!(size(&app, third), 2);
    assert!(told(&mut b, "was away too long"));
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
    command(&mut a, "p warp");
    tick(&mut app, 5);
    assert_eq!(player(&app, second).match_id, id);
    assert_eq!(player(&app, second).life, Life::Waiting);
    // To the lobby as well.
    command(&mut a, "l");
    tick(&mut app, 5);
    command(&mut a, "p warp");
    tick(&mut app, 5);
    assert_eq!(player(&app, second).life, Life::Lobby);
}
