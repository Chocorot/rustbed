use crate::game::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, ConsoleCommand, Permission, Reply, Sender,
};
use crate::game::support::*;

/// The names of the commands that a client was offered.
fn offered(client: &mut MockClientHelper) -> Vec<String> {
    use valence::protocol::packets::play::command_tree_s2c::NodeData;
    let frames = client.collect_received();
    let tree = frames.first::<CommandTreeS2c>();
    let root = &tree.commands[tree.root_index.0 as usize];
    root.children
        .iter()
        .filter_map(|child| match &tree.commands[child.0 as usize].data {
            NodeData::Literal { name } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn admin_commands_are_for_admins_and_the_console() {
    let mut app = setup(true);
    app.add_command(CommandSpec::new(
        "kick",
        Permission::Admin,
        Args::PlayerText("reason", false),
    ));
    app.world_mut()
        .resource_mut::<Settings>()
        .admins
        .push("Boss".into());
    record::<CommandInvoked>(&mut app);
    let (boss, mut boss_client) = connect(&mut app, "Boss");
    let (_, mut other) = connect(&mut app, "Other");
    app.update();
    assert!(offered(&mut boss_client).contains(&"kick".to_owned()));
    let everyone = [
        "help", "play", "lobby", "l", "hub", "leave", "party", "p", "pl", "pc", "friend", "f",
        "fl", "rejoin", "rj", "playbots", "stats", "title", "shout", "ac", "msg", "w", "tell",
        "reply", "r",
    ];
    assert_eq!(offered(&mut other), everyone);

    command(&mut boss_client, "kick Other");
    command(&mut other, "kick Boss");
    app.world_mut().send_event(ConsoleCommand {
        sender: Sender::Console,
        text: "kick Other".into(),
    });
    app.update();
    let ran: Vec<_> = recorded::<CommandInvoked>(&app)
        .iter()
        .map(|command| (command.sender, command.name, command.args.join(" ")))
        .collect();
    assert_eq!(ran.len(), 2, "{ran:?}");
    for sender in [Sender::Player(boss), Sender::Console] {
        assert!(ran.contains(&(sender, "kick", "Other".into())), "{ran:?}");
    }
}

#[test]
fn a_text_command_takes_a_whole_message() {
    let mut app = setup(true);
    app.add_command(CommandSpec::new(
        "say",
        Permission::Everyone,
        Args::Text("message"),
    ));
    record::<CommandInvoked>(&mut app);
    let (_, mut client) = connect(&mut app, "Speaker");
    app.update();
    command(&mut client, "say hello to all");
    command(&mut client, "say");
    app.update();
    let ran = recorded::<CommandInvoked>(&app);
    let said: Vec<_> = ran.iter().map(|command| command.args.join(" ")).collect();
    assert_eq!(said, ["hello to all"]);
}

/// What a client is told in chat after typing a line.
fn answer(app: &mut App, client: &mut MockClientHelper, line: &str) -> Vec<String> {
    command(client, line);
    tick(app, 2);
    said(client)
}

#[test]
fn unknown_forbidden_and_wrong_commands_each_say_so_in_red() {
    let mut app = setup(true);
    app.add_command(CommandSpec::new(
        "kick",
        Permission::Admin,
        Args::PlayerText("reason", false),
    ));
    let settings = app.world_mut().resource_mut::<Settings>();
    settings.into_inner().admins.push("Boss".into());
    record::<CommandInvoked>(&mut app);
    record::<Reply>(&mut app);
    let (_, mut boss) = connect(&mut app, "Boss");
    let (_, mut other) = connect(&mut app, "Other");
    tick(&mut app, 2);
    let ask = |app: &mut App, client: &mut MockClientHelper, line: &str| {
        let before = recorded::<Reply>(app).len();
        command(client, line);
        app.update();
        recorded::<Reply>(app)[before..]
            .iter()
            .map(|reply| reply.text.clone())
            .collect::<Vec<_>>()
    };
    for (line, says) in [
        ("shop", "§cUnknown command: /shop."),
        ("buy wool", "§cUnknown command: /buy."),
        ("plya solo", "§cUnknown command: /plya. Did you mean /play?"),
        ("rejo", "§cUnknown command: /rejo. Did you mean /rejoin?"),
        ("§kx", "§cUnknown command: /x."),
        ("play", "§cUsage: /play <solo|doubles|3s|4s|4v4>"),
        ("play chess", "§cUsage: /play <solo|doubles|3s|4s|4v4>"),
        ("shout", "§cUsage: /shout <message>"),
        ("ac", "§cUsage: /ac <message>"),
        ("kick Boss", "§cYou cannot use this command."),
        // Nothing that is for ops is suggested to others.
        ("kic Boss", "§cUnknown command: /kic."),
    ] {
        assert_eq!(ask(&mut app, &mut other, line), [says], "{line}");
    }
    assert_eq!(
        ask(&mut app, &mut boss, "kick"),
        ["§cUsage: /kick <player> [reason]"]
    );
    let help = |lines: Vec<String>| lines.join("\n");
    let own = help(ask(&mut app, &mut other, "help"));
    assert!(own.contains("/lobby §7or /l, /hub, /leave") && !own.contains("/kick"));
    assert!(help(ask(&mut app, &mut boss, "HELP")).contains("/kick <player> [reason]"));

    app.world_mut().send_event(ConsoleCommand {
        sender: Sender::Console,
        text: "play solo".into(),
    });
    app.update();
    assert_eq!(
        recorded::<Reply>(&app).last().unwrap().text,
        "§cOnly players can use this command."
    );
    let ran = recorded::<CommandInvoked>(&app).iter();
    assert!(ran.into_iter().all(|command| command.name == "help"));
    let lines = answer(&mut app, &mut other, "nothing");
    let told = lines
        .iter()
        .any(|line| line.contains("Unknown command: /nothing."));
    assert!(told, "{lines:?}");
}

#[test]
fn every_alias_and_every_word_for_a_mode_works() {
    for &mode in Mode::all() {
        for word in mode.words() {
            let mut app = setup(true);
            let (entity, mut client) = connect(&mut app, "Player");
            command(&mut client, &format!("Play {}", word.to_uppercase()));
            app.update();
            let id = player(&app, entity).match_id.expect(word);
            let game = app.world().get::<Match>(id);
            assert!(game.is_some_and(|game| game.mode == mode), "{word}");
        }
    }
    for alias in ["lobby", "l", "hub", "leave"] {
        let mut app = setup(true);
        let (entity, mut client) = connect(&mut app, "Player");
        queue(&mut client, Mode::Solo);
        app.update();
        assert!(player(&app, entity).match_id.is_some());
        command(&mut client, alias);
        app.update();
        assert!(player(&app, entity).match_id.is_none(), "{alias}");
    }
}

/// What Tab offers for a line, and where its word starts.
fn tab(app: &mut App, client: &mut MockClientHelper, text: &str) -> (i32, Vec<String>) {
    use valence::protocol::packets::play::{CommandSuggestionsS2c, RequestCommandCompletionsC2s};
    client.clear_received();
    client.send(&RequestCommandCompletionsC2s {
        transaction_id: VarInt(7),
        text: Bounded(text),
    });
    app.update();
    let frames = client.collect_received();
    let packet = frames.first::<CommandSuggestionsS2c>();
    assert_eq!(packet.id.0, 7);
    let words = packet.matches.iter().map(|one| one.suggested_match);
    (packet.start.0, words.map(str::to_owned).collect())
}

#[test]
fn tab_completes_commands_words_and_players() {
    let mut app = setup(true);
    app.add_command(CommandSpec::new(
        "kick",
        Permission::Admin,
        Args::PlayerText("reason", false),
    ));
    let settings = app.world_mut().resource_mut::<Settings>();
    settings.into_inner().admins.push("Boss".into());
    let (_, mut boss) = connect(&mut app, "Boss");
    let (_, mut other) = connect(&mut app, "Bob");
    tick(&mut app, 2);
    let mut ask = |client: &mut MockClientHelper, text: &str| tab(&mut app, client, text);
    assert_eq!(
        ask(&mut other, "/pl"),
        (1, vec!["pl".into(), "play".into(), "playbots".into()])
    );
    assert_eq!(ask(&mut other, "/play d"), (6, vec!["doubles".into()]));
    assert_eq!(ask(&mut other, "/stats bO"), (7, vec!["Boss".into()]));
    assert_eq!(ask(&mut other, "/kick B"), (6, vec![]));
    assert_eq!(ask(&mut boss, "/kick B"), (6, vec!["Bob".into()]));
    assert_eq!(ask(&mut boss, "/kick Bob b"), (10, vec![]));
    assert_eq!(ask(&mut boss, "hello b"), (6, vec!["Bob".into()]));
    assert_eq!(ask(&mut boss, ""), (0, vec!["Bob".into()]));
}
