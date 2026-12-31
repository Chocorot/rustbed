//! The commands of a host: who is here, who may come, starting matches,
//! reloading and stopping. They work in the console and for admins in chat.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use valence::client::DisconnectClient;
use valence::entity::attributes::{EntityAttribute, EntityAttributes};
use valence::prelude::*;

use super::config_file;
use super::console::{Console, Input};
use super::folder::DataDir;
use super::gate::{Ban, Closing, Gate};
use super::save::{self, Saver};
use super::stop::{self, Shutdown, StopRequest};
use crate::arena::Mode;
use crate::config::{Gameplay, Menus, Rewards, Say, Settings, Sounds, Store, Texts, Visuals};
use crate::game::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, ConsoleCommand, Permission, Reply, Sender,
};
use crate::game::matches::{Match, Phase};
use crate::game::player::Player;
use crate::game::signals::Reloaded;
use crate::game::GameSet;

/// What a running server keeps of how it was started.
#[derive(Resource)]
pub struct Host {
    /// The address it listens on, which only a restart changes.
    pub address: SocketAddr,
    /// `RUSTBED_ADDR`, which wins over the file.
    pub address_override: Option<String>,
    /// The admins of `config.toml`.
    file_admins: Vec<String>,
    /// The admins of `data/ops.json`, made with `op`.
    ops: Vec<String>,
}

impl Host {
    /// Reads the bans and ops, and makes the settings and the gate hold them.
    pub fn new(
        dir: &DataDir,
        address: SocketAddr,
        address_override: Option<String>,
        settings: &mut Settings,
        gate: &Gate,
    ) -> Result<Self, String> {
        let mut host = Self {
            address,
            address_override,
            file_admins: settings.admins.clone(),
            ops: Vec::new(),
        };
        host.read_lists(dir, gate)?;
        host.merge_admins(settings);
        Ok(host)
    }

    fn read_lists(&mut self, dir: &DataDir, gate: &Gate) -> Result<(), String> {
        let bans = read_list(bans_file(dir))?;
        let ops = read_list(ops_file(dir))?;
        gate.set_bans(bans);
        self.ops = ops;
        Ok(())
    }

    fn merge_admins(&self, settings: &mut Settings) {
        settings.admins = self.file_admins.clone();
        for op in &self.ops {
            if !listed(&settings.admins, op) {
                settings.admins.push(op.clone());
            }
        }
    }
}

fn bans_file(dir: &DataDir) -> PathBuf {
    dir.data().join("bans.json")
}

fn ops_file(dir: &DataDir) -> PathBuf {
    dir.data().join("ops.json")
}

fn read_list<T: serde::de::DeserializeOwned>(path: PathBuf) -> Result<Vec<T>, String> {
    save::load_json(&path)
        .map(Option::unwrap_or_default)
        .map_err(|error| format!("Cannot read {}: {error}.", path.display()))
}

fn listed(names: &[String], name: &str) -> bool {
    names.iter().any(|one| one.eq_ignore_ascii_case(name))
}

fn register(app: &mut App) {
    let admin = |name, args| CommandSpec::new(name, Permission::Admin, args);
    let modes = Mode::all().iter().map(|mode| mode.short().to_owned());
    let start = admin("start", Args::Maybe("mode or match", modes.collect()));
    for spec in [
        admin("list", Args::Nothing),
        admin("say", Args::Text("message")),
        admin("kick", Args::PlayerText("reason", false)),
        admin("ban", Args::PlayerText("reason", false)),
        admin("unban", Args::Word("player")),
        admin("banlist", Args::Nothing),
        start.aliases(&[("forcestart", "")]),
        admin("reload", Args::Nothing),
        admin("stop", Args::Nothing),
        admin("restart", Args::Nothing),
        admin("op", Args::Player),
        admin("deop", Args::Player),
    ] {
        app.add_command(spec);
    }
}

/// Turns what the host typed into commands.
fn read_console(
    console: Res<Console>,
    mut commands: EventWriter<ConsoleCommand>,
    mut stops: EventWriter<StopRequest>,
) {
    for input in console.take() {
        match input {
            Input::Line(line) => {
                commands.send(ConsoleCommand {
                    sender: Sender::Console,
                    text: line.strip_prefix('/').unwrap_or(&line).to_owned(),
                });
            }
            Input::Stop => {
                stops.send(StopRequest(Closing::Stop));
            }
        }
    }
}

#[derive(bevy_ecs::system::SystemParam)]
#[allow(clippy::type_complexity)] // One query of what the commands need.
struct Online<'w, 's> {
    clients: Query<
        'w,
        's,
        (
            Entity,
            &'static Username,
            &'static UniqueId,
            &'static mut Client,
            Option<&'static Player>,
        ),
        Without<Despawned>,
    >,
}

impl Online<'_, '_> {
    fn find(&self, name: &str) -> Option<(Entity, String, Uuid)> {
        self.clients
            .iter()
            .find(|(_, username, ..)| username.0.eq_ignore_ascii_case(name))
            .map(|(entity, username, id, ..)| (entity, username.0.clone(), id.0))
    }

    fn name(&self, sender: Sender) -> String {
        let player = sender.player().and_then(|p| self.clients.get(p).ok());
        player.map_or_else(|| "Server".to_owned(), |(_, name, ..)| name.0.clone())
    }
}

/// Who is here, and who may be.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn people(
    mut commands: Commands,
    mut invoked: EventReader<CommandInvoked>,
    mut online: Online,
    matches: Query<(Entity, &Match), Without<Despawned>>,
    gate: Res<Gate>,
    saver: Res<Saver>,
    dir: Res<DataDir>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read() {
        let mut reply = |text: String| {
            replies.send(Reply::new(command.sender, text));
        };
        let target = command.args.first().map_or("", String::as_str);
        let reason = command.args.get(1..).unwrap_or_default().join(" ");
        match command.name {
            "list" => list(&online, &matches, gate.max_players())
                .into_iter()
                .for_each(reply),
            "say" => {
                let by = online.name(command.sender);
                let text = format!("[{by}] {}", command.args.join(" "));
                tracing::info!("{text}");
                for (.., mut client, _) in &mut online.clients {
                    client.send_chat_message(text.clone());
                }
            }
            "kick" => match online.find(target) {
                Some((client, name, _)) => {
                    let message = if reason.is_empty() {
                        "You were kicked from the server.".to_owned()
                    } else {
                        format!("You were kicked: {reason}")
                    };
                    commands.add(DisconnectClient {
                        client,
                        reason: message.into_text(),
                    });
                    reply(format!("Kicked {name}."));
                }
                None => reply(format!("§c{target} is not online.")),
            },
            "ban" => {
                let found = online.find(target);
                let ban = Ban {
                    uuid: found.as_ref().map(|found| found.2),
                    name: found
                        .as_ref()
                        .map_or_else(|| target.to_owned(), |found| found.1.clone()),
                    reason,
                };
                if let Some((client, ..)) = found {
                    commands.add(DisconnectClient {
                        client,
                        reason: ban.message().into_text(),
                    });
                }
                reply(format!("Banned {}.", ban.name));
                gate.ban(ban);
                saver.save_json(bans_file(&dir), &gate.bans());
            }
            "unban" => {
                if gate.unban(target) {
                    saver.save_json(bans_file(&dir), &gate.bans());
                    reply(format!("Unbanned {target}."));
                } else {
                    reply(format!("§c{target} is not banned."));
                }
            }
            "banlist" => {
                let bans = gate.bans();
                if bans.is_empty() {
                    reply("Nobody is banned.".to_owned());
                }
                for ban in bans {
                    let reason = if ban.reason.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", ban.reason)
                    };
                    reply(format!("{}{reason}", ban.name));
                }
            }
            _ => {}
        }
    }
}

/// The players, and the matches with their numbers for `start`.
fn list(
    online: &Online,
    matches: &Query<(Entity, &Match), Without<Despawned>>,
    max: usize,
) -> Vec<String> {
    let players: Vec<_> = online
        .clients
        .iter()
        .map(
            |(_, name, .., player)| match player.and_then(|player| player.match_id) {
                Some(id) => format!("{} (#{})", name.0, id.index()),
                None => name.0.clone(),
            },
        )
        .collect();
    let mut lines = vec![format!("{} of {max} players online.", players.len())];
    if !players.is_empty() {
        lines.push(players.join(", "));
    }
    for (id, game) in matches {
        let phase = match game.phase {
            Phase::Waiting => "waiting",
            Phase::Countdown(_) => "starting",
            Phase::Playing { .. } => "playing",
            Phase::Results(_) | Phase::Closing(_) => "ending",
        };
        lines.push(format!(
            "#{} {} on {}: {phase}, {} players.",
            id.index(),
            game.mode.name(),
            game.map.name,
            game.roster.len()
        ));
    }
    lines
}

/// `start` skips the waiting of the matches it names. Without a name it means
/// the sender's match, or else every waiting one.
fn start(
    server: Res<Server>,
    mut invoked: EventReader<CommandInvoked>,
    mut matches: Query<(Entity, &mut Match), Without<Despawned>>,
    players: Query<&Player>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|c| c.name == "start") {
        let wanted = command
            .args
            .first()
            .map(|word| word.trim_start_matches('#'));
        let player = command.sender.player().and_then(|p| players.get(p).ok());
        let own = player.and_then(|player| player.match_id);
        let mut named = 0;
        for (id, mut game) in &mut matches {
            let meant = match wanted {
                Some(word) => Mode::find(word) == Some(game.mode) || word.parse() == Ok(id.index()),
                None => own.is_none_or(|own| own == id),
            };
            if !meant || !matches!(game.phase, Phase::Waiting | Phase::Countdown(_)) {
                continue;
            }
            named += 1;
            let label = format!("{} #{}", game.mode.name(), id.index());
            let text = if game.force_start(server.current_tick()) {
                format!("Starting {label}.")
            } else {
                format!("{label} has no players.")
            };
            replies.send(Reply::new(command.sender, text));
        }
        if named == 0 {
            let text = "No such match is waiting. See /list.";
            replies.send(Reply::error(command.sender, text));
        }
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Configuration<'w> {
    host: ResMut<'w, Host>,
    dir: Res<'w, DataDir>,
    gate: Res<'w, Gate>,
    saver: Res<'w, Saver>,
    settings: ResMut<'w, Settings>,
    gameplay: ResMut<'w, Gameplay>,
    store: ResMut<'w, Store>,
    menus: ResMut<'w, Menus>,
    texts: ResMut<'w, Texts>,
    sounds: ResMut<'w, Sounds>,
    visuals: ResMut<'w, Visuals>,
    rewards: ResMut<'w, Rewards>,
}

impl Configuration<'_> {
    /// Reads the files again. A file with a mistake changes nothing.
    fn reload(&mut self) -> Result<Vec<String>, Vec<String>> {
        let config = config_file::read(&self.dir)?;
        self.saver.flush();
        self.host
            .read_lists(&self.dir, &self.gate)
            .map_err(|error| vec![error])?;
        let mut settings = config.settings;
        self.host.file_admins = settings.admins.clone();
        self.host.merge_admins(&mut settings);
        if let Some(address) = &self.host.address_override {
            settings.address = address.clone();
        }
        let mut notes = config.warnings;
        let now = Mode::all();
        let same = now
            .iter()
            .zip(&config.modes)
            .all(|(mode, spec)| mode.is(spec));
        if !same || now.len() != config.modes.len() {
            notes.push("The changed modes.toml needs a restart.".to_owned());
        }
        if settings.address.parse() != Ok(self.host.address) {
            notes.push(format!(
                "The new address {} needs a restart. Still listening on {}.",
                settings.address, self.host.address
            ));
        }
        self.gate.apply(&settings);
        *self.settings = settings;
        *self.gameplay = config.gameplay;
        self.store.0 = Arc::new(config.shop);
        self.gate.rename(config.texts.say(Say::Name, &[]));
        *self.menus = config.menus;
        *self.texts = config.texts;
        *self.sounds = config.sounds;
        *self.visuals = config.visuals;
        *self.rewards = config.rewards;
        Ok(notes)
    }

    /// Makes a player an admin, or no longer one. A name that is no longer
    /// valid can still be removed.
    fn op(&mut self, name: &str, add: bool) -> String {
        let valid = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if add && (name.len() > 16 || !name.chars().all(valid)) {
            return format!("§c{name} is not a player name.");
        }
        self.host.ops.retain(|op| !op.eq_ignore_ascii_case(name));
        if add {
            self.host.ops.push(name.to_owned());
        }
        self.saver.save_json(ops_file(&self.dir), &self.host.ops);
        self.host.merge_admins(&mut self.settings);
        match (add, listed(&self.host.file_admins, name)) {
            (true, _) => format!("{name} is now an admin."),
            (false, false) => format!("{name} is no longer an admin."),
            (false, true) => {
                format!("{name} is listed in config.toml. Remove the name there, then use reload.")
            }
        }
    }
}

fn configure(
    mut invoked: EventReader<CommandInvoked>,
    names: Query<(Entity, &Username), Without<Despawned>>,
    mut configuration: Configuration,
    mut attributes: Query<&mut EntityAttributes, With<Client>>,
    mut reloaded: EventWriter<Reloaded>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read() {
        let mut reply = |text: String| {
            replies.send(Reply::new(command.sender, text));
        };
        let target = command.args.first().map_or("", String::as_str);
        match command.name {
            "op" | "deop" => {
                let found = names
                    .iter()
                    .find(|(_, name)| name.0.eq_ignore_ascii_case(target));
                let name = found.map_or(target, |(_, name)| name.0.as_str());
                let before = listed(&configuration.settings.admins, name);
                reply(configuration.op(name, command.name == "op"));
                let now = listed(&configuration.settings.admins, name);
                let player = found.map(|(player, _)| player);
                // Whoever did it to themselves has just been told.
                if let Some(player) =
                    player.filter(|p| now != before && command.sender.player() != Some(*p))
                {
                    let text = if now {
                        "You are now an admin. See /help."
                    } else {
                        "You are no longer an admin."
                    };
                    replies.send(Reply::to_player(player, text));
                }
            }
            "reload" => match configuration.reload() {
                Ok(notes) => {
                    // Set when a player joins, so set it again for those here.
                    let speed = configuration.gameplay.speeds.attack_speed;
                    for mut attributes in &mut attributes {
                        attributes.set_base_value(EntityAttribute::GenericAttackSpeed, speed);
                    }
                    reloaded.send(Reloaded);
                    notes.into_iter().for_each(&mut reply);
                    reply("Reloaded config.toml and the other files.".to_owned());
                }
                Err(errors) => {
                    errors
                        .into_iter()
                        .for_each(|error| reply(format!("§c{error}")));
                    reply("§cNothing was changed. Correct this and reload again.".to_owned());
                }
            },
            _ => {}
        }
    }
}

fn general(
    online: Query<&Username>,
    mut invoked: EventReader<CommandInvoked>,
    mut replies: EventWriter<Reply>,
    mut stops: EventWriter<StopRequest>,
) {
    for command in invoked.read() {
        if matches!(
            command.name,
            "kick"
                | "ban"
                | "unban"
                | "op"
                | "deop"
                | "reload"
                | "stop"
                | "restart"
                | "start"
                | "smite"
                | "kill"
                | "items"
                | "npc"
                | "text"
                | "board"
                | "setspawn"
                | "setlobby"
                | "spectate"
                | "watchbots"
        ) {
            let name = command.sender.player().and_then(|p| online.get(p).ok());
            let by = name.map_or("Console", |name| &name.0);
            let words = [command.name.to_owned()]
                .into_iter()
                .chain(command.args.clone());
            tracing::info!("{by} ran: {}", words.collect::<Vec<_>>().join(" "));
        }
        match command.name {
            "stop" => {
                replies.send(Reply::new(command.sender, "Stopping the server."));
                stops.send(StopRequest(Closing::Stop));
            }
            "restart" => {
                replies.send(Reply::new(command.sender, "Restarting the server."));
                stops.send(StopRequest(Closing::Restart));
            }
            _ => {}
        }
    }
}

/// The admin commands and the clean stop. Add it after `GamePlugin`, with the
/// `DataDir`, `Gate`, `Saver`, `Console` and `Host` resources in place.
pub struct HostPlugin;

impl Plugin for HostPlugin {
    fn build(&self, app: &mut App) {
        register(app);
        super::editor::plugin(app);
        app.init_resource::<Shutdown>()
            .add_event::<StopRequest>()
            .add_systems(
                Update,
                (read_console, stop::advance).chain().in_set(GameSet::Input),
            )
            .add_systems(
                Update,
                (general, people, configure, start)
                    .chain()
                    .in_set(GameSet::Act),
            );
    }
}
