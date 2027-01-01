//! The commands of a host that belong to Bed Wars: the matches, starting one, and
//! reading the files again. They work in the console and for admins in chat. Who
//! may come, stopping and the rest are commands of the loader.

use std::sync::Arc;

use rustgate_sdk::gate::Reloading;
use valence::entity::attributes::{EntityAttribute, EntityAttributes};
use valence::prelude::*;

use super::config_file;
use super::folder::DataDir;
use super::Saver;
use crate::arena::Mode;
use crate::config::{Gameplay, Menus, Rewards, Settings, Sounds, Store, Texts, Visuals};
use crate::game::commands::{Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use crate::game::matches::{Match, Phase};
use crate::game::player::Player;
use crate::game::signals::Reloaded;
use crate::game::GameSet;

fn register(app: &mut App) {
    let admin = |name, args| CommandSpec::new(name, Permission::Admin, args);
    let modes = Mode::all().iter().map(|mode| mode.short().to_owned());
    let start = admin("start", Args::Maybe("mode or match", modes.collect()));
    app.add_command(admin("matches", Args::Nothing))
        .add_command(start.aliases(&[("forcestart", "")]));
}

/// The matches, with their numbers for `start` and who is in them.
fn list(
    mut invoked: EventReader<CommandInvoked>,
    matches: Query<(Entity, &Match), Without<Despawned>>,
    names: Query<&Username>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|c| c.name == "matches") {
        let mut reply = |text: String| {
            replies.send(Reply::new(command.sender, text));
        };
        if matches.is_empty() {
            reply("No match is open.".into());
        }
        for (id, game) in &matches {
            let phase = match game.phase {
                Phase::Waiting => "waiting",
                Phase::Countdown(_) => "starting",
                Phase::Playing { .. } => "playing",
                Phase::Results(_) | Phase::Closing(_) => "ending",
            };
            let players: Vec<_> = names
                .iter_many(&game.roster)
                .map(|name| name.0.as_str())
                .collect();
            let who = match players.is_empty() {
                true => String::new(),
                false => format!(" {}", players.join(", ")),
            };
            reply(format!(
                "#{} {} on {}: {phase}, {} players.{who}",
                id.index(),
                game.mode.name(),
                game.map.name,
                game.roster.len()
            ));
        }
    }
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
            let text = "No such match is waiting. See /matches.";
            replies.send(Reply::error(command.sender, text));
        }
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Configuration<'w> {
    dir: Res<'w, DataDir>,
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
        let mut notes = config.warnings;
        let now = Mode::all();
        let same = now
            .iter()
            .zip(&config.modes)
            .all(|(mode, spec)| mode.is(spec));
        if !same || now.len() != config.modes.len() {
            notes.push("The changed modes.toml needs a restart.".to_owned());
        }
        *self.settings = config.settings;
        *self.gameplay = config.gameplay;
        self.store.0 = Arc::new(config.shop);
        *self.menus = config.menus;
        *self.texts = config.texts;
        *self.sounds = config.sounds;
        *self.visuals = config.visuals;
        *self.rewards = config.rewards;
        Ok(notes)
    }
}

fn reload(
    mut asked: EventReader<Reloading>,
    mut configuration: Configuration,
    mut attributes: Query<&mut EntityAttributes, With<Client>>,
    mut reloaded: EventWriter<Reloaded>,
    mut replies: EventWriter<Reply>,
) {
    for &Reloading { by } in asked.read() {
        let mut reply = |text: String| {
            replies.send(Reply::new(by, text));
        };
        match configuration.reload() {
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
                for error in errors {
                    reply(format!("§c{error}"));
                }
                reply("§cNothing was changed. Correct this and reload again.".to_owned());
            }
        }
    }
}

/// What an admin did is in the log.
fn note(online: Query<&Username>, mut invoked: EventReader<CommandInvoked>) {
    for command in invoked.read() {
        if matches!(
            command.name,
            "start"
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
    }
}

/// The admin commands. Add it after `GamePlugin`, with the `DataDir` and the
/// `Saver` in place.
pub struct HostPlugin;

impl Plugin for HostPlugin {
    fn build(&self, app: &mut App) {
        register(app);
        super::editor::plugin(app);
        app.add_systems(
            Update,
            (note, list, reload, start).chain().in_set(GameSet::Act),
        );
    }
}
