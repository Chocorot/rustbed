//! What is kept about each player from match to match.

use serde::{Deserialize, Serialize};
use valence::prelude::*;

use super::player::Player;
use super::GameSet;

/// A player's lasting record. Nothing counts or saves it yet.
#[derive(Component, Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub wins: u32,
    pub losses: u32,
    pub kills: u32,
    pub deaths: u32,
    pub final_kills: u32,
    pub beds: u32,
    /// The player's own page of the shop, by `/buy` names. Empty for the
    /// default page.
    pub quick_buy: Vec<Option<String>>,
}

fn add(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for entity in &players {
        commands.entity(entity).insert(Profile::default());
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, add.in_set(GameSet::Present));
}
