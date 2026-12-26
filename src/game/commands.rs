//! The one list of commands. A module registers a command with `add_command`
//! and reads the `CommandInvoked` events that carry its name. Players and the
//! console come in through `ConsoleCommand`.

use valence::event_loop::PacketEvent;
use valence::prelude::*;
use valence::protocol::packets::play::command_suggestions_s2c::CommandSuggestionsMatch;
use valence::protocol::packets::play::command_tree_s2c::{
    Node, NodeData, Parser, StringArg, Suggestion,
};
use valence::protocol::packets::play::{
    CommandExecutionC2s, CommandSuggestionsS2c, CommandTreeS2c, RequestCommandCompletionsC2s,
};
use valence::protocol::{VarInt, WritePacket};

use super::GameSet;
use crate::config::Settings;

/// The most words that Tab offers at once.
const MOST_SUGGESTED: usize = 100;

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
    /// Words after the text, each with the command that a click on it runs.
    pub buttons: Vec<(String, String)>,
}

impl Reply {
    pub fn new(to: Sender, text: impl Into<String>) -> Self {
        Self {
            to,
            text: text.into(),
            buttons: Vec::new(),
        }
    }

    /// Adds a word that runs a command, with its slash, when it is clicked.
    pub fn button(mut self, label: impl Into<String>, command: impl Into<String>) -> Self {
        self.buttons.push((label.into(), command.into()));
        self
    }

    /// A line in red: what was asked did not work.
    pub fn error(to: Sender, text: impl AsRef<str>) -> Self {
        Self::new(to, format!("§c{}", text.as_ref()))
    }

    pub fn to_player(player: Entity, text: impl Into<String>) -> Self {
        Self::new(Sender::Player(player), text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Everyone,
    /// Everyone but the console, which does not play.
    Player,
    /// The console, and the players in `Settings::admins`.
    Admin,
}

/// What may follow the name of a command. It decides what is refused with the
/// usage, and what Tab offers.
#[derive(Clone, Debug)]
pub enum Args {
    Nothing,
    /// One word.
    Word(&'static str),
    /// One word or more, such as a message. The handler gets the words.
    Text(&'static str),
    /// Nothing or one word. Tab offers these, the handler looks at others.
    Maybe(&'static str, Vec<String>),
    /// One of these words.
    OneOf(&'static str, Vec<&'static str>),
    /// A player's name, who need not be here.
    Player,
    MaybePlayer,
    /// A player's name and a text. Whether the text is needed.
    PlayerText(&'static str, bool),
    /// A word, and what follows it.
    Then(&'static str, Box<Args>),
    /// Words with something of their own after them, or else what the last says.
    Words(Vec<(&'static str, Args)>, Option<Box<Args>>),
}

impl Args {
    fn fit(&self, args: &[String]) -> bool {
        match self {
            Self::Nothing => args.is_empty(),
            Self::Word(_) | Self::Player => args.len() == 1,
            Self::Text(_) => !args.is_empty(),
            Self::Maybe(..) | Self::MaybePlayer => args.len() <= 1,
            Self::OneOf(_, words) => {
                args.len() == 1 && words.iter().any(|w| w.eq_ignore_ascii_case(&args[0]))
            }
            Self::PlayerText(_, needed) => args.len() > usize::from(*needed),
            Self::Then(_, rest) => !args.is_empty() && rest.fit(&args[1..]),
            Self::Words(words, other) => {
                let word = args.first().and_then(|first| after(words, first));
                match (word, other) {
                    (Some(rest), _) => rest.fit(&args[1..]),
                    (None, Some(other)) => other.fit(args),
                    (None, None) => false,
                }
            }
        }
    }

    /// How to type them.
    fn shape(&self) -> String {
        match self {
            Self::Nothing => String::new(),
            Self::Word(name) | Self::Text(name) | Self::OneOf(name, _) => format!("<{name}>"),
            Self::Maybe(name, _) => format!("[{name}]"),
            Self::Player => "<player>".into(),
            Self::MaybePlayer => "[player]".into(),
            Self::PlayerText(name, true) => format!("<player> <{name}>"),
            Self::PlayerText(name, false) => format!("<player> [{name}]"),
            Self::Then(name, rest) => format!("<{name}> {}", rest.shape()),
            Self::Words(words, other) => {
                let player = other.is_some().then_some("player");
                let words: Vec<_> = player
                    .into_iter()
                    .chain(words.iter().map(|word| word.0))
                    .collect();
                format!("<{}>", words.join("|"))
            }
        }
    }

    /// What Tab offers for the word after these.
    fn next(&self, typed: &[&str], names: &[String]) -> Vec<String> {
        let own = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        match self {
            Self::Words(words, other) => match typed {
                [] => {
                    let mut all: Vec<String> = words.iter().map(|w| w.0.to_owned()).collect();
                    all.extend(other.iter().flat_map(|other| other.next(typed, names)));
                    all
                }
                [first, rest @ ..] => match (after(words, first), other) {
                    (Some(args), _) => args.next(rest, names),
                    (None, Some(other)) => other.next(typed, names),
                    (None, None) => Vec::new(),
                },
            },
            Self::Then(_, rest) => match typed {
                [] => Vec::new(),
                [_, typed @ ..] => rest.next(typed, names),
            },
            _ if !typed.is_empty() => Vec::new(),
            Self::Nothing | Self::Word(_) | Self::Text(_) => Vec::new(),
            Self::Maybe(_, words) => words.clone(),
            Self::OneOf(_, words) => own(words),
            Self::Player | Self::MaybePlayer | Self::PlayerText(..) => names.to_vec(),
        }
    }

    /// Adds the nodes of these to a client's tree. Returns those that come
    /// first, and whether the command may also end here.
    fn grow(&self, nodes: &mut Vec<Node>) -> (Vec<VarInt>, bool) {
        let mut add = |data, executable, children| {
            nodes.push(Node {
                data,
                executable,
                children,
                redirect_node: None,
            });
            VarInt(nodes.len() as i32 - 1)
        };
        let argument = |name: &str, kind, ask: bool| NodeData::Argument {
            name: name.into(),
            parser: Parser::String(kind),
            suggestion: ask.then_some(Suggestion::AskServer),
        };
        let word = StringArg::SingleWord;
        let phrase = StringArg::GreedyPhrase;
        let player = || argument("player", word, true);
        match self {
            Self::Nothing => (Vec::new(), true),
            Self::Word(name) => (vec![add(argument(name, word, false), true, vec![])], false),
            Self::Text(name) => (
                vec![add(argument(name, phrase, false), true, vec![])],
                false,
            ),
            Self::Maybe(..) | Self::OneOf(..) => {
                let words = self.next(&[], &[]).into_iter();
                let literal = |name| add(NodeData::Literal { name }, true, vec![]);
                let children = words.map(literal).collect();
                (children, matches!(self, Self::Maybe(..)))
            }
            Self::Player => (vec![add(player(), true, vec![])], false),
            Self::MaybePlayer => (vec![add(player(), true, vec![])], true),
            Self::PlayerText(name, needed) => {
                let text = add(argument(name, phrase, false), true, vec![]);
                (vec![add(player(), !needed, vec![text])], false)
            }
            Self::Then(name, rest) => {
                let (children, ends) = rest.grow(nodes);
                nodes.push(Node {
                    data: argument(name, word, false),
                    executable: ends,
                    children,
                    redirect_node: None,
                });
                (vec![VarInt(nodes.len() as i32 - 1)], false)
            }
            Self::Words(words, other) => {
                let mut first = Vec::new();
                for (name, args) in words {
                    first.push(literal(nodes, name, args));
                }
                let other = other.as_ref().map(|other| other.grow(nodes));
                let (more, ends) = other.unwrap_or_default();
                first.extend(more);
                (first, ends)
            }
        }
    }
}

/// What follows one of these words.
fn after<'a>(words: &'a [(&'static str, Args)], typed: &str) -> Option<&'a Args> {
    let found = words.iter().find(|word| word.0.eq_ignore_ascii_case(typed));
    found.map(|word| &word.1)
}

fn literal(nodes: &mut Vec<Node>, name: &str, args: &Args) -> VarInt {
    let (children, executable) = args.grow(nodes);
    nodes.push(Node {
        data: NodeData::Literal { name: name.into() },
        executable,
        children,
        redirect_node: None,
    });
    VarInt(nodes.len() as i32 - 1)
}

#[derive(Clone, Debug)]
pub struct CommandSpec {
    pub name: &'static str,
    pub permission: Permission,
    pub args: Args,
    /// Other names, each with the word that it already stands for, or "".
    pub aliases: &'static [(&'static str, &'static str)],
}

impl CommandSpec {
    pub fn new(name: &'static str, permission: Permission, args: Args) -> Self {
        Self {
            name,
            permission,
            args,
            aliases: &[],
        }
    }

    pub fn aliases(mut self, aliases: &'static [(&'static str, &'static str)]) -> Self {
        self.aliases = aliases;
        self
    }

    /// Every name with the word it stands for.
    fn names(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        [(self.name, "")]
            .into_iter()
            .chain(self.aliases.iter().copied())
    }

    /// What follows one of the names.
    fn args_of(&self, word: &str) -> &Args {
        match &self.args {
            Args::Words(words, _) if !word.is_empty() => after(words, word).unwrap_or(&self.args),
            args => args,
        }
    }

    /// How to type the command, as far as the words already say which part.
    fn usage(&self, name: &str, word: &str, args: &[String]) -> String {
        let mut shape = self.args_of(word);
        let mut line = format!("/{name}");
        if let (Args::Words(words, _), Some(first)) = (shape, args.first()) {
            if let Some(rest) = after(words, first) {
                line = format!("{line} {}", first.to_ascii_lowercase());
                shape = rest;
            }
        }
        format!("{line} {}", shape.shape()).trim_end().to_owned()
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
        for (name, _) in spec.names() {
            assert!(registry.find(name).is_none(), "/{name} is registered twice");
        }
        registry.0.push(spec);
        self
    }
}

/// How many slips make one word the other: a wrong, missing or extra letter, or
/// two that changed places.
fn slips(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut table = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            table[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let wrong = table[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
                let swapped = i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1];
                let swap = if swapped {
                    table[i - 2][j - 2] + 1
                } else {
                    wrong
                };
                let other = table[i - 1][j].min(table[i][j - 1]) + 1;
                wrong.min(other).min(swap)
            };
        }
    }
    table[a.len()][b.len()]
}

impl CommandRegistry {
    /// Changes what Tab offers after a command that takes one of these or
    /// nothing.
    pub fn offer(&mut self, name: &str, offered: Vec<String>) {
        let mut specs = self.0.iter_mut();
        let args = specs.find(|spec| spec.name == name).map(|s| &mut s.args);
        if let Some(Args::Maybe(_, words)) = args {
            *words = offered;
        }
    }

    fn allowed(permission: Permission, sender: Sender, admin: bool) -> bool {
        match permission {
            Permission::Everyone => true,
            Permission::Player => sender != Sender::Console,
            Permission::Admin => admin || sender == Sender::Console,
        }
    }

    fn of(&self, sender: Sender, admin: bool) -> impl Iterator<Item = &CommandSpec> {
        let may = move |spec: &&CommandSpec| Self::allowed(spec.permission, sender, admin);
        self.0.iter().filter(may)
    }

    /// The command of a name or alias, with the word that the alias stands for.
    fn find(&self, typed: &str) -> Option<(&CommandSpec, &'static str)> {
        self.0.iter().find_map(|spec| {
            let mut names = spec.names();
            let found = names.find(|(name, _)| name.eq_ignore_ascii_case(typed));
            found.map(|(_, word)| (spec, word))
        })
    }

    /// The allowed command that someone probably meant.
    fn similar(&self, typed: &str, sender: Sender, admin: bool) -> Option<&'static str> {
        let typed = typed.to_ascii_lowercase();
        let far = match typed.chars().count() {
            0..=1 => return None,
            2..=4 => 1,
            5..=16 => 2,
            _ => return None,
        };
        let names = self.of(sender, admin).flat_map(CommandSpec::names);
        let near = names.map(|(name, _)| {
            let begun = name.starts_with(&typed);
            (if begun { 1 } else { slips(&typed, name) }, name)
        });
        near.filter(|(d, _)| *d <= far).min().map(|(_, name)| name)
    }

    /// How to type each command that the sender may run, with its other names.
    fn help(&self, sender: Sender, admin: bool) -> Vec<String> {
        let slash = if sender == Sender::Console { "" } else { "/" };
        let line = |spec: &CommandSpec| {
            let usage = spec.usage(spec.name, "", &[]);
            let mut line = format!("§e{slash}{}", &usage[1..]);
            let others: Vec<_> = spec
                .aliases
                .iter()
                .map(|(name, word)| match *word {
                    "" => format!("{slash}{name}"),
                    word => format!("{slash}{name} ({word})"),
                })
                .collect();
            if !others.is_empty() {
                line.push_str(&format!(" §7or {}", others.join(", ")));
            }
            line
        };
        self.of(sender, admin).map(line).collect()
    }

    /// The command tree for a client, with the commands that it may run.
    fn tree(&self, player: Sender, admin: bool) -> CommandTreeS2c {
        let mut nodes = vec![Node {
            data: NodeData::Root,
            executable: false,
            children: Vec::new(),
            redirect_node: None,
        }];
        for spec in self.of(player, admin) {
            for (name, word) in spec.names() {
                let node = literal(&mut nodes, name, spec.args_of(word));
                nodes[0].children.push(node);
            }
        }
        CommandTreeS2c {
            commands: nodes,
            root_index: VarInt(0),
        }
    }

    /// What fits the last word of a line, and where that word starts. Clients
    /// before 1.13 ask for every word, later ones only for players' names.
    fn complete(
        &self,
        sender: Sender,
        admin: bool,
        text: &str,
        names: &[String],
    ) -> (usize, Vec<String>) {
        let last = text.rfind(' ').map_or(0, |space| space + 1);
        let (start, mut words) = match text.strip_prefix('/') {
            None => (last, names.to_vec()),
            Some(_) if last == 0 => {
                let own = self.of(sender, admin).flat_map(CommandSpec::names);
                (1, own.map(|(name, _)| name.to_owned()).collect())
            }
            Some(line) => {
                let mut typed: Vec<_> = line[..last - 1].split_whitespace().collect();
                let command = (!typed.is_empty()).then(|| typed.remove(0));
                let found = command
                    .and_then(|command| self.find(command))
                    .filter(|(spec, _)| Self::allowed(spec.permission, sender, admin));
                let words = found.map(|(spec, word)| spec.args_of(word).next(&typed, names));
                (last, words.unwrap_or_default())
            }
        };
        let begun = text[start..].to_lowercase();
        words.retain(|word| word.to_lowercase().starts_with(&begun));
        words.sort_unstable_by_key(|word| word.to_lowercase());
        words.truncate(MOST_SUGGESTED);
        (start, words)
    }
}

/// Minecraft names differ by more than their case.
pub fn is_admin(settings: &Settings, name: Option<&Username>) -> bool {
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
        if !settings.is_changed() && !registry.is_changed() && !client.is_added() {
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

/// Answers Tab.
fn suggest(
    registry: Res<CommandRegistry>,
    settings: Res<Settings>,
    mut packets: EventReader<PacketEvent>,
    names: Query<(Entity, &Username), Without<Despawned>>,
    mut clients: Query<&mut Client, Without<Despawned>>,
) {
    // Only the last question of a client in a tick still matters to it.
    let mut asked: Vec<(Entity, i32, String)> = Vec::new();
    for event in packets.read() {
        if let Some(packet) = event.decode::<RequestCommandCompletionsC2s>() {
            asked.retain(|(client, ..)| *client != event.client);
            let text = packet.text.0.chars().take(256).collect();
            asked.push((event.client, packet.transaction_id.0, text));
        }
    }
    for (player, id, text) in asked {
        let own = names.get(player).ok().map(|(_, name)| name);
        let others = names.iter().filter(|(other, _)| *other != player);
        let others: Vec<_> = others.map(|(_, name)| name.0.clone()).collect();
        let sender = Sender::Player(player);
        let admin = is_admin(&settings, own);
        let (start, words) = registry.complete(sender, admin, &text, &others);
        let units = |text: &str| VarInt(text.encode_utf16().count() as i32);
        if let Ok(mut client) = clients.get_mut(player) {
            client.write_packet(&CommandSuggestionsS2c {
                id: VarInt(id),
                start: units(&text[..start]),
                length: units(&text[start..]),
                matches: words
                    .iter()
                    .map(|word| CommandSuggestionsMatch {
                        suggested_match: word,
                        tooltip: None,
                    })
                    .collect(),
            });
        }
    }
}

/// Matches each line with a command, or says what is wrong with it.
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
        let slash = if sender == Sender::Console { "" } else { "/" };
        let mut words = line.text.split_whitespace();
        let Some(typed) = words.next() else {
            continue;
        };
        let args: Vec<_> = words.map(str::to_owned).collect();
        let Some((spec, word)) = registry.find(typed) else {
            let shown = super::format::clean(typed, 32);
            let mut text = format!("Unknown command: {slash}{shown}.");
            if let Some(meant) = registry.similar(typed, sender, admin) {
                text.push_str(&format!(" Did you mean {slash}{meant}?"));
            }
            replies.send(Reply::error(sender, text));
            continue;
        };
        if !CommandRegistry::allowed(spec.permission, sender, admin) {
            let text = match spec.permission {
                Permission::Player => "Only players can use this command.",
                _ => "You cannot use this command.",
            };
            replies.send(Reply::error(sender, text));
            continue;
        }
        if !spec.args_of(word).fit(&args) {
            let usage = spec.usage(&typed.to_ascii_lowercase(), word, &args);
            let text = format!("Usage: {slash}{}", &usage[1..]);
            replies.send(Reply::error(sender, text));
            continue;
        }
        if spec.name == "help" {
            let lines = registry.help(sender, admin).into_iter();
            replies.send_batch(lines.map(|line| Reply::new(sender, line)));
        }
        let word = (!word.is_empty()).then(|| word.to_owned());
        let mut args: Vec<_> = word.into_iter().chain(args).collect();
        if let (Args::Words(words, _), Some(first)) = (&spec.args, args.first_mut()) {
            // Handlers compare these words, so they get them in small letters.
            if after(words, first).is_some() {
                first.make_ascii_lowercase();
            }
        }
        invoked.send(CommandInvoked {
            sender,
            name: spec.name,
            args,
        });
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<CommandRegistry>()
        .add_command(CommandSpec::new(
            "help",
            Permission::Everyone,
            Args::Nothing,
        ))
        .add_event::<ConsoleCommand>()
        .add_event::<CommandInvoked>()
        .add_event::<Reply>()
        .add_systems(
            Update,
            (advertise, packets, suggest, dispatch)
                .chain()
                .in_set(GameSet::Input),
        );
}

#[cfg(test)]
mod tests;
