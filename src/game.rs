//! The game. Each feature is a plugin in its own module; they meet through the
//! `Match` and `Player` components and the events in `signals`. See
//! `docs/architecture.md`.

use valence::prelude::*;

pub mod blocks;
pub mod chat;
pub mod chests;
pub mod combat;
pub mod commands;
pub mod dragons;
pub mod drops;
pub mod effects;
pub mod equipment;
pub mod events;
pub mod explosions;
pub mod format;
pub mod friends;
pub mod generators;
pub mod hologram;
pub mod items;
pub mod leaderboard;
pub mod lobby;
pub mod map_menu;
pub mod matches;
pub mod menu;
pub mod mining;
pub mod mobs;
pub mod motion;
pub mod npc;
pub mod operator;
pub mod party;
pub mod physics;
pub mod player;
pub mod projectiles;
pub mod queue;
pub mod reconnect;
pub mod records;
pub mod scenery;
pub mod shop;
pub mod signals;
pub mod sky;
pub mod sounds;
pub mod spectate;
pub mod stats;
pub mod tab;
pub mod teams;
pub mod timer;
pub mod titles;
pub mod tower;
pub mod traps;
pub mod ui;
pub mod upgrades;
pub mod utility;
pub mod water;

#[cfg(test)]
mod soak;
#[cfg(test)]
pub mod support;

/// The default of `Settings::max_players`, which is the limit. Old clients are
/// also told this number to size their tab list.
pub const MAX_PLAYERS: usize = 128;

/// The order of a tick. A system goes into a set; systems of one set that
/// depend on each other say so themselves.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameSet {
    /// Turns packets into requests and notes what players do.
    Input,
    /// Carries the requests out: commands, shops, queues, attacks.
    Act,
    /// Moves the world on: generators, items, falls, the timeline.
    Simulate,
    /// Applies every `combat::Hurt` of the tick.
    Damage,
    /// Arrivals, respawns, and the phases of matches.
    Lifecycle,
    /// Shows and sounds what happened.
    Present,
}

/// The parts of `GameSet::Present`, in order.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LookSet {
    /// Counts what happened and puts it into profiles.
    Count,
    /// Spawns characters and floating text, and decides what to show.
    Build,
    /// Sends each client what it sees and hears.
    Show,
}

/// Whether two players are enough for a match.
#[derive(Resource, Clone, Copy)]
pub struct Development(pub bool);

/// The world that players return to.
#[derive(Resource, Clone, Copy)]
pub struct Layers {
    pub lobby: Entity,
}

pub struct GamePlugin {
    pub development: bool,
}

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::config::Settings>()
            .init_resource::<crate::config::Gameplay>()
            .init_resource::<crate::config::Store>()
            .init_resource::<crate::config::Menus>()
            .init_resource::<crate::config::Texts>()
            .init_resource::<crate::config::Sounds>()
            .init_resource::<crate::config::Visuals>()
            .init_resource::<crate::config::Rewards>()
            .insert_resource(Development(self.development))
            // The plain one, until `maps::HostedMaps` brings the real one.
            .insert_resource(crate::arena::lobby())
            .configure_sets(
                Update,
                (
                    GameSet::Input,
                    GameSet::Act,
                    GameSet::Simulate,
                    GameSet::Damage,
                    GameSet::Lifecycle,
                    GameSet::Present,
                )
                    .chain(),
            )
            .configure_sets(
                Update,
                (LookSet::Count, LookSet::Build, LookSet::Show)
                    .chain()
                    .in_set(GameSet::Present),
            )
            // The one list of features. `/help` lists the commands in the order
            // in which their plugins are added.
            .add_plugins((
                signals::plugin,
                commands::plugin,
                matches::plugin,
                shop::plugin,
                queue::plugin,
                player::plugin,
                combat::plugin,
                blocks::plugin,
                generators::plugin,
                drops::plugin,
                projectiles::plugin,
                upgrades::plugin,
                items::plugin,
                chests::plugin,
                events::plugin,
            ))
            .add_plugins((
                party::plugin,
                friends::plugin,
                traps::plugin,
                (utility::plugin, water::plugin),
                tower::plugin,
                mobs::plugin,
                operator::plugin,
                sky::plugin,
            ))
            .add_plugins((
                motion::plugin,
                equipment::plugin,
                explosions::plugin,
                spectate::plugin,
                reconnect::plugin,
                scenery::plugin,
                lobby::plugin,
                crate::bot::plugin,
            ))
            .add_plugins((
                effects::plugin,
                ui::plugin,
                npc::plugin,
                hologram::plugin,
                stats::plugin,
                chat::plugin,
                sounds::plugin,
                map_menu::plugin,
                crate::maps::plugin,
                records::plugin,
                titles::plugin,
                tab::plugin,
                teams::plugin,
                leaderboard::plugin,
                dragons::plugin,
            ));
    }
}
