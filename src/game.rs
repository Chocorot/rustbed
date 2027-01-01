//! The game. Each feature is a plugin in its own module; they meet through the
//! `Match` and `Player` components and the events in `signals`. See
//! `docs/architecture.md`.

use valence::prelude::*;

pub mod blocks;
pub mod bots;
pub mod chat;
pub mod chests;
pub mod combat;
pub mod commands;
pub mod dragons;
pub mod drops;
pub mod effects;
#[cfg(test)]
mod equipment;
pub mod events;
pub mod explosions;
pub mod format;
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
pub mod titles;
pub mod tower;
pub mod traps;
pub mod travel;
pub mod ui;
pub mod upgrades;
pub mod utility;
pub mod water;

#[cfg(test)]
mod soak;
#[cfg(any(test, feature = "testing"))]
pub mod support;

/// The default of `Settings::max_players`, which is the limit. Old clients are
/// also told this number to size their tab list.
pub const MAX_PLAYERS: usize = 128;

pub use rustgate_sdk::gate::Development;
pub use rustgate_sdk::sets::{GameSet, LookSet};
pub use rustgate_sdk::{physics, timer};

/// The world that players return to.
#[derive(Resource, Clone, Copy)]
pub struct Layers {
    pub lobby: Entity,
}

/// The game. It needs Valence's plugins and [`rustgate_sdk::SdkPlugin`] before it.
pub struct GamePlugin;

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
            // The plain one, until `maps::HostedMaps` brings the real one.
            .insert_resource(crate::arena::lobby())
            // The one list of features. `/help` lists the commands in the order
            // in which their plugins are added.
            .add_plugins((
                signals::plugin,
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
                travel::plugin,
                traps::plugin,
                (utility::plugin, water::plugin),
                tower::plugin,
                mobs::plugin,
                operator::plugin,
                sky::plugin,
            ))
            .add_plugins((
                motion::plugin,
                explosions::plugin,
                spectate::plugin,
                reconnect::plugin,
                scenery::plugin,
                lobby::plugin,
                bots::plugin,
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
