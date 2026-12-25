//! The one list of commands. A module registers a command with `add_command`
//! and reads the `CommandInvoked` events that carry its name. Players and the
//! console come in through `ConsoleCommand`.

use valence::event_loop::PacketEvent;
use valence::prelude::*;
use valence::protocol::packets::play::command_tree_s2c::{Node, NodeData, Parser, StringArg};
use valence::protocol::packets::play::{CommandExecutionC2s, CommandTreeS2c};
use valence::protocol::{VarInt, WritePacket};

use super::GameSet;
use crate::config::Settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sender {
    Console,
    Player(Entity),
}

impl Sender {
    pub fn player(self) -> Option<Entity> {
        match self {
            Self::Player(player) => Some(player),
            Self::Console => None,
        }
    }
}

/// A command line to run, without the slash.
#[derive(Event, Clone, Debug)]
pub struct ConsoleCommand {
    pub sender: Sender,
    pub text: String,
}

/// A registered command that the sender may run.
#[derive(Event, Clone, Debug)]
pub struct CommandInvoked {
    pub sender: Sender,
    pub name: &'static str,
    pub args: Vec<String>,
}

/// A line for the sender of a command.
#[derive(Event, Clone, Debug)]
pub struct Reply {
    pub to: Sender,
    pub text: String,
}

impl Reply {
    pub fn new(to: Sender, text: impl Into<String>) -> Self {
        Self {
            to,
            text: text.into(),
        }
    }

    pub fn to_player(player: Entity, text: impl Into<String>) -> Self {
        Self::new(Sender::Player(player), text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Everyone,
    /// The console, and the players in `Settings::admins`.
    Admin,
    Console,
}

/// What may follow the name of a command, which is also what clients complete.
#[derive(Clone, Debug)]
pub enum Args {
    Nothing,
    /// One word of the client's choosing.
    Word(&'static str),
    /// One word or more, such as a message. The handler gets the words.
    Text(&'static str),
    /// One of these words. The handler gets whatever was typed.
    Choices(Vec<&'static str>),
}

#[derive(Clone, Debug)]
pub struct CommandSpec {
    pub name: &'static str,
    /// How to type it, such as "/buy <item>".
    pub usage: &'static str,
    pub permission: Permission,
    pub args: Args,
}

impl CommandSpec {
    pub fn simple(name: &'static str, usage: &'static str, permission: Permission) -> Self {
        Self {
            name,
            usage,
            permission,
            args: Args::Nothing,
        }
    }
}

#[derive(Resource, Default)]
pub struct CommandRegistry(Vec<CommandSpec>);

pub trait CommandAppExt {
    fn add_command(&mut self, spec: CommandSpec) -> &mut Self;
}

impl CommandAppExt for App {
    fn add_command(&mut self, spec: CommandSpec) -> &mut Self {
        self.init_resource::<CommandRegistry>();
        let mut registry = self.world_mut().resource_mut::<CommandRegistry>();
        assert!(
            registry.0.iter().all(|other| other.name != spec.name),
            "/{} is registered twice",
            spec.name
        );
        registry.0.push(spec);
        self
    }
}

impl CommandRegistry {
    fn allowed(permission: Permission, sender: Sender, admin: bool) -> bool {
        match permission {
            Permission::Everyone => true,
            Permission::Admin => admin || sender == Sender::Console,
            Permission::Console => sender == Sender::Console,
        }
    }

    /// How to type each command that helps the sender, given that a player who
    /// asks is an admin. A console cannot play, so it is not told of those.
    pub fn usages(&self, sender: Sender) -> impl Iterator<Item = &'static str> + '_ {
        self.0
            .iter()
            .filter(move |spec| Self::allowed(spec.permission, sender, true))
            .filter(move |spec| {
                sender != Sender::Console || spec.permission != Permission::Everyone
            })
            .map(|spec| spec.usage)
    }

    /// The command tree for a client, with the commands that it may run.
    fn tree(&self, player: Sender, admin: bool) -> CommandTreeS2c {
        let commands: Vec<_> = self
            .0
            .iter()
            .filter(|spec| Self::allowed(spec.permission, player, admin))
            .collect();
        let literal = |name: &str, executable| Node {
            data: NodeData::Literal { name: name.into() },
            executable,
            children: Vec::new(),
            redirect_node: None,
        };
        let mut nodes = vec![Node {
            data: NodeData::Root,
            executable: false,
            children: (1..=commands.len() as i32).map(VarInt).collect(),
            redirect_node: None,
        }];
        nodes.extend(commands.iter().map(|spec| {
            literal(
                spec.name,
                !matches!(spec.args, Args::Word(_) | Args::Text(_)),
            )
        }));
        for (index, spec) in commands.iter().enumerate() {
            let first = nodes.len() as i32;
            let argument = |name: &str, kind| Node {
                data: NodeData::Argument {
                    name: name.into(),
                    parser: Parser::String(kind),
                    suggestion: None,
                },
                executable: true,
                children: Vec::new(),
                redirect_node: None,
            };
            match &spec.args {
                Args::Nothing => {}
                Args::Word(name) => nodes.push(argument(name, StringArg::SingleWord)),
                Args::Text(name) => nodes.push(argument(name, StringArg::GreedyPhrase)),
                Args::Choices(words) => {
                    nodes.extend(words.iter().map(|word| literal(word, true)));
                }
            }
            nodes[index + 1].children = (first..nodes.len() as i32).map(VarInt).collect();
        }
        CommandTreeS2c {
            commands: nodes,
            root_index: VarInt(0),
        }
    }
}

/// Minecraft names differ by more than their case.
fn is_admin(settings: &Settings, name: Option<&Username>) -> bool {
    name.is_some_and(|name| {
        let mut admins = settings.admins.iter();
        admins.any(|admin| admin.eq_ignore_ascii_case(&name.0))
    })
}

fn advertise(
    registry: Res<CommandRegistry>,
    settings: Res<Settings>,
    mut clients: Query<(Entity, &mut Client, Option<&Username>)>,
) {
    for (player, mut client, name) in &mut clients {
        // Who is an admin can change while players are here.
        if !settings.is_changed() && !client.is_added() {
            continue;
        }
        let tree = registry.tree(Sender::Player(player), is_admin(&settings, name));
        client.write_packet(&tree);
    }
}

fn packets(mut packets: EventReader<PacketEvent>, mut commands: EventWriter<ConsoleCommand>) {
    for event in packets.read() {
        if let Some(packet) = event.decode::<CommandExecutionC2s>() {
            commands.send(ConsoleCommand {
                sender: Sender::Player(event.client),
                text: packet.command.0.to_owned(),
            });
        }
    }
}

/// Matches each line with a command, or says what there is.
fn dispatch(
    registry: Res<CommandRegistry>,
    settings: Res<Settings>,
    names: Query<&Username>,
    mut lines: EventReader<ConsoleCommand>,
    mut invoked: EventWriter<CommandInvoked>,
    mut replies: EventWriter<Reply>,
) {
    for line in lines.read() {
        let sender = line.sender;
        let name = sender.player().and_then(|player| names.get(player).ok());
        let admin = is_admin(&settings, name);
        let allowed = || {
            registry
                .0
                .iter()
                .filter(|spec| CommandRegistry::allowed(spec.permission, sender, admin))
        };
        let mut words = line.text.split_whitespace();
        let command = words.next();
        let args: Vec<_> = words.map(str::to_owned).collect();
        let spec = allowed()
            .find(|spec| Some(spec.name) == command)
            .filter(|spec| match spec.args {
                Args::Nothing => args.is_empty(),
                Args::Word(_) => args.len() == 1,
                Args::Text(_) => !args.is_empty(),
                Args::Choices(_) => true,
            });
        match spec {
            Some(spec) => {
                invoked.send(CommandInvoked {
                    sender,
                    name: spec.name,
                    args,
                });
            }
            None => {
                let usages: Vec<_> = allowed().map(|spec| spec.usage).collect();
                let text = format!("Commands: {}.", usages.join(", "));
                replies.send(Reply::new(sender, text));
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<CommandRegistry>()
        .add_event::<ConsoleCommand>()
        .add_event::<CommandInvoked>()
        .add_event::<Reply>()
        .add_systems(
            Update,
            (advertise, packets, dispatch)
                .chain()
                .in_set(GameSet::Input),
        );
}

#[cfg(test)]
mod tests;
