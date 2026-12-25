//! Potion effects: who has which, how strong, and for how long. Send
//! `ApplyEffect` to give one; change `Effects` to take one away. The clients are
//! told of every change.

use std::borrow::Cow;

use valence::entity::living::{Absorption, PotionSwirlsColor};
use valence::entity::{entity, player::AbsorptionAmount};
use valence::equipment::{Equipment, EquipmentInventorySync};
use valence::prelude::*;
use valence::protocol::packets::play::entity_attributes_s2c::{
    AttributeModifier, AttributeProperty,
};
use valence::protocol::packets::play::entity_equipment_update_s2c::EquipmentEntry;
use valence::protocol::packets::play::{
    entity_status_effect_s2c, EntityAttributesS2c, EntityEquipmentUpdateS2c, EntityStatusEffectS2c,
    RemoveEntityStatusEffectS2c,
};
use valence::protocol::status_effects::StatusEffect;
use valence::protocol::{VarInt, WritePacket};

use super::combat::{self, Cause, Hurt};
use super::matches::Match;
use super::player::{self, Life, Player};
use super::signals::PlayerHurt;
use super::{physics, GameSet};
use crate::config::{Gameplay, Speeds};

/// Health that each level of Absorption adds in golden hearts.
const ABSORPTION: f32 = 4.0;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Active {
    pub effect: StatusEffect,
    pub level: u8,
    pub until: i64,
}

/// The effects a player has now.
#[derive(Component, Default)]
pub struct Effects {
    pub active: Vec<Active>,
    /// The health left in the golden hearts.
    pub absorption: f32,
    /// On fire until this tick, and who set it.
    pub burning: Option<(i64, Option<Entity>)>,
    /// What the clients were last told.
    sent: Vec<Active>,
    /// Armor points and sprinting that the client was last told.
    armor: u32,
    hidden: bool,
    /// Show the armor to the team in the next tick.
    tell_team: bool,
}

impl Effects {
    /// 0 without the effect.
    pub fn level(&self, effect: StatusEffect) -> u8 {
        let active = self.active.iter().filter(|active| active.effect == effect);
        active.map(|active| active.level).max().unwrap_or(0)
    }

    /// Takes an effect away.
    pub fn remove(&mut self, effect: StatusEffect) {
        self.active.retain(|active| active.effect != effect);
        if effect == StatusEffect::Absorption {
            self.absorption = 0.0;
        }
    }

    /// Takes all of them away, as death and milk do.
    pub fn clear(&mut self) {
        self.active.clear();
        self.absorption = 0.0;
        self.burning = None;
    }

    /// Adds an effect. The same one refreshes its time, a stronger one takes
    /// its place, and a weaker one does nothing.
    fn apply(&mut self, new: Active) {
        let old = self.active.iter_mut().find(|old| old.effect == new.effect);
        let taken = match old {
            Some(old) if new.level < old.level => return,
            Some(old) => {
                let until = if new.level == old.level {
                    old.until.max(new.until)
                } else {
                    new.until
                };
                *old = Active { until, ..new };
                old.level
            }
            None => {
                self.active.push(new);
                new.level
            }
        };
        if new.effect == StatusEffect::Absorption {
            self.absorption = ABSORPTION * f32::from(taken);
        }
    }
}

fn add(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for entity in &players {
        commands.entity(entity).insert(Effects::default());
    }
}

fn apply(
    server: Res<Server>,
    mut wanted: EventReader<ApplyEffect>,
    mut players: Query<(&Player, &mut Effects), Without<Despawned>>,
) {
    let tick = server.current_tick();
    for event in wanted.read() {
        let Ok((player, mut effects)) = players.get_mut(event.player) else {
            continue;
        };
        if player.alive().is_some() && event.level > 0 && event.ticks > 0 {
            effects.apply(Active {
                effect: event.effect,
                level: event.level,
                until: tick.saturating_add(event.ticks),
            });
        }
    }
}

type Burning<'a> = (
    Entity,
    &'a mut Client,
    &'a mut Player,
    &'a mut Effects,
    &'a Position,
    &'a EntityLayerId,
);

/// Ends what has run out, and everything of those no longer in the game, and
/// does what Regeneration and Poison do in time.
fn pass_time(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    chunks: Query<&ChunkLayer>,
    mut players: Query<Burning, Without<Despawned>>,
    mut hurts: EventWriter<Hurt>,
) {
    let tick = server.current_tick();
    for (entity, mut client, mut player, mut effects, position, layer) in &mut players {
        if effects.active.is_empty() && effects.burning.is_none() {
            continue;
        }
        let playing = player
            .alive()
            .is_some_and(|seat| matches.get(seat.id).is_ok_and(Match::playing));
        if !playing {
            effects.clear();
            continue;
        }
        let over: Vec<_> = effects
            .active
            .iter()
            .filter(|active| active.until <= tick)
            .map(|active| active.effect)
            .collect();
        for effect in over {
            effects.remove(effect);
        }
        let wet = chunks
            .get(layer.0)
            .is_ok_and(|chunk| physics::in_water(chunk, position.0));
        if let Some((until, attacker)) = effects.burning {
            if until <= tick || wet {
                effects.burning = None;
            } else if (until - tick) % 20 == 0 {
                hurts.send(Hurt {
                    victim: entity,
                    attacker,
                    cause: Cause::Fire,
                    amount: 1.0,
                    knockback: None,
                });
            }
        }
        // Vanilla counts these by the time that is left.
        let due = |effect, base: i64| {
            effects.active.iter().any(|active| {
                let every = (base >> (active.level - 1).min(16)).max(1);
                active.effect == effect && (active.until - tick) % every == 0
            })
        };
        let max = gameplay.combat.health;
        if due(StatusEffect::Regeneration, 50) && player.health < max {
            player.health = (player.health + 1.0).min(max);
            player::send_health(&mut client, player.health);
        }
        // Poison never kills.
        if due(StatusEffect::Poison, 25) && player.health > 1.0 {
            hurts.send(Hurt {
                victim: entity,
                attacker: None,
                cause: Cause::Fire,
                amount: 1.0,
                knockback: None,
            });
        }
    }
}

/// A hit shows where an invisible player is.
fn reveal(mut hurts: EventReader<PlayerHurt>, mut players: Query<&mut Effects>) {
    for hurt in hurts.read().filter(|hurt| hurt.attacker.is_some()) {
        if let Ok(mut effects) = players.get_mut(hurt.victim) {
            if effects.level(StatusEffect::Invisibility) > 0 {
                effects.remove(StatusEffect::Invisibility);
            }
        }
    }
}

fn effect_packet(entity_id: i32, active: Active, tick: i64) -> EntityStatusEffectS2c {
    EntityStatusEffectS2c {
        entity_id: VarInt(entity_id),
        effect_id: VarInt(active.effect.to_raw().into()),
        amplifier: active.level.saturating_sub(1),
        duration: VarInt((active.until - tick).clamp(0, i32::MAX.into()) as i32),
        flags: entity_status_effect_s2c::Flags::new()
            .with_show_particles(active.effect != StatusEffect::Invisibility)
            .with_show_icon(true),
        factor_codec: None,
    }
}

/// The walking speed and armor of a player. Unlike a potion itself, only these
/// change how fast a client walks and how full its armor bar is.
fn attributes(
    speeds: &Speeds,
    effects: &Effects,
    armor: u32,
    sprinting: bool,
) -> EntityAttributesS2c<'static> {
    let mut modifiers = Vec::new();
    for (effect, per_level, id) in [
        (StatusEffect::Speed, speeds.speed_per_level, 1),
        (StatusEffect::Slowness, -speeds.slowness_per_level, 2),
    ] {
        let level = effects.level(effect);
        if level > 0 {
            modifiers.push(AttributeModifier {
                uuid: Uuid::from_u128(id),
                amount: per_level * f64::from(level),
                operation: 2,
            });
        }
    }
    // The server's list replaces the client's, so sprinting must be in it.
    if sprinting {
        modifiers.push(AttributeModifier {
            uuid: Uuid::from_u128(0x662A6B8D_DA3E_4C1C_8813_96EA6097278D),
            amount: 0.3,
            operation: 2,
        });
    }
    let property = |key: &'static str, value, modifiers| AttributeProperty {
        key: Ident::new(Cow::Borrowed(key)).expect("an attribute name"),
        value,
        modifiers,
    };
    EntityAttributesS2c {
        entity_id: VarInt(0),
        properties: vec![
            property(
                "minecraft:generic.movement_speed",
                speeds.movement,
                modifiers,
            ),
            property("minecraft:generic.armor", armor.into(), Vec::new()),
        ],
    }
}

/// What a viewer sees an invisible teammate wear, or nothing.
fn worn(entity_id: i32, inventory: &Inventory) -> EntityEquipmentUpdateS2c {
    let slots = [(5, 5), (4, 6), (3, 7), (2, 8)];
    EntityEquipmentUpdateS2c {
        entity_id: VarInt(entity_id),
        equipment: slots
            .into_iter()
            .map(|(slot, from)| EquipmentEntry {
                slot,
                item: inventory.slot(from).clone(),
            })
            .collect(),
    }
}

#[derive(bevy_ecs::query::QueryData)]
#[query_data(mutable)]
struct Shown {
    entity: Entity,
    player: &'static Player,
    entity_id: &'static valence::entity::EntityId,
    client: &'static mut Client,
    effects: &'static mut Effects,
    inventory: &'static mut Inventory,
    flags: &'static mut entity::Flags,
    swirls: &'static mut PotionSwirlsColor,
    absorption: &'static mut Absorption,
    golden: Option<&'static mut AbsorptionAmount>,
    equipment: Option<&'static mut Equipment>,
}

/// Sends what changed to the player and to those who see them.
fn show(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut players: Query<Shown, Without<Despawned>>,
) {
    let tick = server.current_tick();
    // Packets for others, written once all players have been looked at.
    let mut seen: Vec<(Option<Entity>, Entity, Told)> = Vec::new();
    for mut shown in &mut players {
        // A tick later than the hiding, so that it arrives after it.
        if std::mem::take(&mut shown.effects.bypass_change_detection().tell_team) {
            let armor = worn(shown.entity_id.get(), &shown.inventory);
            seen.push((shown.player.match_id, shown.entity, Told::Armor(armor)));
        }
        let armor = combat::defence(&shown.inventory, 0).armor;
        let changed = shown.effects.sent != shown.effects.active;
        let speed_changed = changed || armor != shown.effects.armor;
        let id = shown.player.match_id;
        if changed {
            let old = std::mem::take(&mut shown.effects.sent);
            for gone in &old {
                if shown.effects.level(gone.effect) == 0 {
                    let effect_id = VarInt(gone.effect.to_raw().into());
                    shown.client.write_packet(&RemoveEntityStatusEffectS2c {
                        entity_id: VarInt(0),
                        effect_id,
                    });
                    let packet = RemoveEntityStatusEffectS2c {
                        entity_id: VarInt(shown.entity_id.get()),
                        effect_id,
                    };
                    seen.push((id, shown.entity, Told::Gone(packet)));
                }
            }
            for &active in shown.effects.active.iter().filter(|a| !old.contains(a)) {
                shown.client.write_packet(&effect_packet(0, active, tick));
                let packet = effect_packet(shown.entity_id.get(), active, tick);
                seen.push((id, shown.entity, Told::New(packet)));
            }
            shown.effects.sent = shown.effects.active.clone();
            let color = shown
                .effects
                .active
                .iter()
                .find(|active| active.effect != StatusEffect::Invisibility)
                .map_or(0, |active| active.effect.color() as i32);
            shown.swirls.0 = color;
        }
        if speed_changed {
            shown.effects.armor = armor;
            let packet = attributes(
                &gameplay.speeds,
                &shown.effects,
                armor,
                shown.player.sprinting,
            );
            shown.client.write_packet(&packet);
        }
        let golden = shown.effects.absorption;
        if shown.absorption.0 != golden {
            shown.absorption.0 = golden;
        }
        if let Some(mut amount) = shown.golden {
            if amount.0 != golden {
                amount.0 = golden;
            }
        }

        let invisible = shown.effects.level(StatusEffect::Invisibility) > 0;
        let spectating = matches!(shown.player.life, Life::Respawning(_) | Life::Eliminated);
        if shown.flags.on_fire() != shown.effects.burning.is_some() {
            let burning = shown.effects.burning.is_some();
            shown.flags.set_on_fire(burning);
        }
        if shown.flags.invisible() != (invisible || spectating) {
            shown.flags.set_invisible(invisible || spectating);
        }
        // Armor is not hidden by invisibility, so take it off the sight of all
        // and show it to the team only.
        if invisible != shown.effects.hidden {
            shown.effects.hidden = invisible;
            if invisible {
                commands
                    .entity(shown.entity)
                    .remove::<EquipmentInventorySync>();
                if let Some(mut equipment) = shown.equipment {
                    for slot in [2, 3, 4, 5] {
                        equipment.set_slot(slot, ItemStack::EMPTY);
                    }
                }
                shown.effects.tell_team = true;
            } else {
                commands.entity(shown.entity).insert(EquipmentInventorySync);
                // The sync looks only at inventories that changed.
                shown.inventory.set_changed();
            }
        }
    }
    for (id, subject, told) in seen {
        let team = players
            .get(subject)
            .ok()
            .and_then(|shown| shown.player.team);
        for mut viewer in &mut players {
            if viewer.entity == subject || viewer.player.match_id != id || id.is_none() {
                continue;
            }
            match &told {
                Told::New(packet) => viewer.client.write_packet(packet),
                Told::Gone(packet) => viewer.client.write_packet(packet),
                Told::Armor(packet) if viewer.player.team == team => {
                    viewer.client.write_packet(packet);
                }
                Told::Armor(_) => {}
            }
        }
    }
}

enum Told {
    New(EntityStatusEffectS2c),
    Gone(RemoveEntityStatusEffectS2c),
    Armor(EntityEquipmentUpdateS2c),
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<ApplyEffect>()
        .add_systems(Update, add.in_set(GameSet::Input))
        .add_systems(Update, (apply, pass_time).chain().in_set(GameSet::Simulate))
        .add_systems(Update, (reveal, show).chain().in_set(GameSet::Present));
}

#[cfg(test)]
mod tests;
