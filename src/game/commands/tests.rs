use crate::game::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, ConsoleCommand, Permission, Sender,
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
    app.add_command(CommandSpec {
        name: "kick",
        usage: "/kick <player>",
        permission: Permission::Admin,
        args: Args::Word("player"),
    });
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
        "shop", "buy", "play", "lobby", "leave", "rejoin", "stats", "title", "shout",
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
    app.add_command(CommandSpec {
        name: "say",
        usage: "/say <message>",
        permission: Permission::Everyone,
        args: Args::Text("message"),
    });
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
