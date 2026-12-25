//! Potion effects: who has which, how strong, and for how long.

use valence::prelude::*;
use valence::protocol::status_effects::StatusEffect;

use super::player::Player;
use super::GameSet;

/// Gives a player an effect. Everything that does so sends this.
#[derive(Event, Clone, Copy, Debug)]
#[allow(dead_code)] // For potions, golden apples, traps and team upgrades.
pub struct ApplyEffect {
    pub player: Entity,
    pub effect: StatusEffect,
    /// 1 for the first level, as players count them.
    pub level: u8,
    pub ticks: i64,
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // Nothing applies effects yet.
pub struct Active {
    pub effect: StatusEffect,
    pub level: u8,
    pub until: i64,
}

/// The effects a player has now.
#[derive(Component, Default)]
#[allow(dead_code)] // Nothing applies effects yet.
pub struct Effects(pub Vec<Active>);

#[allow(dead_code)] // For damage, mining and invisibility.
impl Effects {
    /// 0 without the effect.
    pub fn level(&self, effect: StatusEffect) -> u8 {
        let active = self.0.iter().filter(|active| active.effect == effect);
        active.map(|active| active.level).max().unwrap_or(0)
    }
}

fn add(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for entity in &players {
        commands.entity(entity).insert(Effects::default());
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<ApplyEffect>()
        .add_systems(Update, add.in_set(GameSet::Input));
}
