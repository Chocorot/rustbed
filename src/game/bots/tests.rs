use super::*;
use crate::game::signals::CountdownTick;
use crate::game::support::*;

fn setup(development: bool) -> App {
    let mut app = crate::game::support::setup(development);
    stand_in(&mut app);
    app
}

/// Seconds until a match against bots starts, unless a host changes it.
const COUNTDOWN: i64 = 5;

fn bots(app: &mut App) -> Vec<Entity> {
    let mut bots = app.world_mut().query_filtered::<Entity, With<Bot>>();
    bots.iter(app.world()).collect()
}

fn game_of(app: &App, player: Entity) -> &Match {
    let id = crate::game::support::player(app, player).match_id;
    app.world().get::<Match>(id.expect("in a match")).unwrap()
}

#[test]
fn a_match_against_bots_starts_is_private_and_does_not_count() {
    let mut app = setup(false);
    let (first, mut client) = connect(&mut app, "First");
    let (second, mut other) = connect(&mut app, "Second");
    tick(&mut app, 3);
    command(&mut client, "playbots pro 3");
    tick(&mut app, 4);
    queue(&mut other, Mode::Solo);
    tick(&mut app, 10);
    assert_eq!(game_of(&app, first).roster.len(), 4);
    // People do not get into it.
    assert_eq!(game_of(&app, second).roster, [second]);
    for bot in bots(&mut app) {
        assert_eq!(app.world().get::<Bot>(bot).unwrap().level, Level::Pro);
        assert!(app.world().get::<Unsaved>(bot).is_some());
    }
    tick(&mut app, COUNTDOWN * 20 + 5);
    let game = game_of(&app, first);
    assert!(game.playing() && game.unranked);
    assert_eq!(player(&app, first).life, Life::Alive);
}

#[test]
fn the_bots_leave_with_the_last_person() {
    let mut app = setup(false);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    command(&mut client, "playbots mixed 3");
    tick(&mut app, COUNTDOWN * 20 + 20);
    let id = player(&app, first).match_id.unwrap();
    let levels: HashSet<_> = bots(&mut app)
        .into_iter()
        .map(|bot| app.world().get::<Bot>(bot).unwrap().level)
        .collect();
    assert_eq!(levels.len(), 3);
    command(&mut client, "lobby");
    // The seat is kept for a while, and then it is over.
    let kept = app
        .world()
        .resource::<crate::config::Gameplay>()
        .rounds
        .rejoin_ticks;
    tick(&mut app, kept + 20);
    assert!(app.world().get_entity(id).is_none());
    assert!(bots(&mut app).is_empty());
    assert_eq!(player(&app, first).life, Life::Lobby);
}

#[test]
fn a_bot_that_is_out_goes_at_once_and_none_says_goodbye() {
    use crate::game::combat::{Cause, Hurt};

    let mut app = setup(false);
    let (first, mut client) = connect(&mut app, "First");
    let (_, mut lobby) = connect(&mut app, "Second");
    tick(&mut app, 3);
    hush([&mut client, &mut lobby]);
    command(&mut client, "playbots noob 3");
    tick(&mut app, COUNTDOWN * 20 + 20);
    let id = player(&app, first).match_id.unwrap();
    let came: Vec<_> = said(&mut client)
        .into_iter()
        .filter(|line| line.contains("joined"))
        .collect();
    assert_eq!(came.len(), 4, "{came:?}");
    let out = |app: &mut App, bot: Entity| {
        let team = player(app, bot).team.unwrap();
        app.world_mut().get_mut::<Match>(id).unwrap().teams[team].bed = false;
        app.world_mut().send_event(Hurt::lethal(bot, Cause::Void));
        tick(app, 3);
    };
    let all = bots(&mut app);
    out(&mut app, all[0]);
    assert_eq!(bots(&mut app).len(), 3, "it falls before it goes");
    tick(&mut app, FAREWELL + 3);
    assert_eq!(bots(&mut app).len(), 2);
    assert!(app.world().get::<Match>(id).unwrap().playing());
    assert_eq!(app.world().get::<Match>(id).unwrap().roster.len(), 3);

    // The last ones go too, and the match ends for the person.
    for bot in bots(&mut app) {
        out(&mut app, bot);
    }
    assert!(matches!(
        app.world().get::<Match>(id).unwrap().phase,
        Phase::Results(_)
    ));
    let results = app
        .world()
        .resource::<crate::config::Gameplay>()
        .rounds
        .results_ticks;
    tick(&mut app, results + 10);
    assert!(bots(&mut app).is_empty());
    assert!(app.world().get_entity(id).is_none());
    assert_eq!(player(&app, first).life, Life::Lobby);
    let mut lines = said(&mut client);
    lines.extend(said(&mut lobby));
    let goodbye = |line: &&String| {
        ["left", "quit", "disconnected", "joined the lobby"]
            .iter()
            .any(|word| line.contains(word))
    };
    assert_eq!(lines.iter().find(goodbye), None);
}

#[test]
fn leaving_before_the_start_sends_the_bots_away_at_once() {
    let mut app = setup(false);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    command(&mut client, "playbots noob");
    tick(&mut app, 20);
    let id = player(&app, first).match_id.unwrap();
    command(&mut client, "lobby");
    tick(&mut app, 20);
    assert!(app.world().get_entity(id).is_none());
    assert!(bots(&mut app).is_empty());
}

#[test]
fn a_server_has_only_so_many_bots() {
    let mut app = setup(false);
    app.world_mut().resource_mut::<Settings>().bots.most = 4;
    let (first, mut client) = connect(&mut app, "First");
    let (second, mut other) = connect(&mut app, "Second");
    let (third, mut last) = connect(&mut app, "Third");
    tick(&mut app, 3);
    command(&mut client, "playbots noob 3");
    tick(&mut app, 10);
    command(&mut other, "playbots noob 7");
    tick(&mut app, 10);
    command(&mut last, "playbots noob");
    tick(&mut app, 10);
    assert_eq!(game_of(&app, first).roster.len(), 4);
    assert_eq!(game_of(&app, second).roster.len(), 2);
    assert_eq!(player(&app, third).match_id, None);
    assert!(said(&mut last)
        .iter()
        .any(|text| text.contains("Too many bots")));
    assert_eq!(bots(&mut app).len(), 4);
}

#[test]
fn a_party_that_fills_the_mode_is_told_that_no_bot_fits() {
    let mut app = setup(false);
    let names = ["Aaa", "Bbb", "Ccc", "Ddd", "Eee", "Fff", "Ggg", "Hhh"];
    let mut all = names.map(|name| connect(&mut app, name));
    tick(&mut app, 2);
    assert_eq!(all.len(), Mode::Solo.capacity());
    make_party(&mut app, &all.each_ref().map(|(player, _)| *player));
    said(&mut all[0].1);
    command(&mut all[0].1, "playbots noob 3");
    tick(&mut app, 4);
    let lines = said(&mut all[0].1);
    assert!(
        lines.iter().any(|line| line.contains("none for bots")),
        "{lines:?}"
    );
    assert!(player(&app, all[0].0).match_id.is_none());
}

#[test]
fn an_op_watches_a_match_of_bots_only() {
    let mut app = setup(false);
    make_admin(&mut app, "Boss");
    let (boss, mut client) = connect(&mut app, "Boss");
    let (other, mut guest) = connect(&mut app, "Guest");
    tick(&mut app, 3);
    command(&mut guest, "watchbots pro 4");
    command(&mut client, "watchbots pro 1");
    tick(&mut app, 5);
    assert_eq!(player(&app, other).match_id, None);
    assert_eq!(player(&app, boss).match_id, None);

    // At once, without a word: the bots need a moment to come.
    record::<CountdownStarted>(&mut app);
    record::<CountdownTick>(&mut app);
    command(&mut client, "watchbots pro 4");
    tick(&mut app, 12);
    assert!(recorded::<CountdownStarted>(&app).is_empty());
    assert!(recorded::<CountdownTick>(&app).is_empty());
    let id = player(&app, boss).match_id.unwrap();
    let game = game_of(&app, boss);
    assert!(game.playing() && game.unranked);
    assert_eq!(game.watchers, [boss]);
    assert_eq!(game.roster.len(), 4);
    assert!(!game.roster.contains(&boss));
    assert_eq!(player(&app, boss).life, Life::Eliminated);

    // Without anyone to watch it, it is over.
    command(&mut client, "lobby");
    tick(&mut app, 30);
    assert_eq!(player(&app, boss).life, Life::Lobby);
    assert!(app.world().get_entity(id).is_none());
    assert!(bots(&mut app).is_empty());
}

#[test]
fn bots_enough_for_a_match_do_not_start_the_usual_countdown() {
    // Two are enough in development, and eight always.
    for (development, count) in [(true, 4), (false, 8)] {
        let mut app = setup(development);
        make_admin(&mut app, "Boss");
        let (boss, mut client) = connect(&mut app, "Boss");
        tick(&mut app, 3);
        command(&mut client, &format!("watchbots pro {count}"));
        tick(&mut app, 12);
        assert!(game_of(&app, boss).playing());
        command(&mut client, "lobby");
        tick(&mut app, 30);
        command(&mut client, &format!("playbots pro {}", count - 1));
        tick(&mut app, COUNTDOWN * 20 + 12);
        assert!(game_of(&app, boss).playing());
    }
}

#[test]
fn a_host_sets_how_long_a_match_with_bots_waits() {
    let mut app = setup(false);
    app.world_mut()
        .resource_mut::<Settings>()
        .bots
        .countdown_seconds = 2;
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    command(&mut client, "playbots noob 1");
    tick(&mut app, 30);
    assert!(matches!(game_of(&app, first).phase, Phase::Countdown(_)));
    tick(&mut app, 25);
    assert!(game_of(&app, first).playing());
}

#[test]
fn an_op_can_leave_the_own_match_to_its_bots_and_watch() {
    let mut app = setup(false);
    make_admin(&mut app, "Boss");
    let (boss, mut client) = connect(&mut app, "Boss");
    tick(&mut app, 3);
    command(&mut client, "playbots pro 1");
    tick(&mut app, COUNTDOWN * 20 + 30);
    let id = player(&app, boss).match_id.unwrap();
    command(&mut client, "spectate");
    tick(&mut app, 100);
    let game = app.world().get::<Match>(id).unwrap();
    assert!(game.playing(), "the last bot plays on");
    assert_eq!((game.roster.len(), &game.watchers[..]), (1, &[boss][..]));
    assert!(player(&app, boss).watching());
}
