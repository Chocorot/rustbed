//! Sounds that a client does not make by itself. Clients play their own
//! footsteps, the blocks they place and break, and their own pain.

use valence::entity::EntityId;
use valence::prelude::*;
use valence::protocol::packets::play::{ItemPickupAnimationS2c, WorldEventS2c};
use valence::protocol::sound::{Sound, SoundCategory};
use valence::protocol::{VarInt, WritePacket};

use super::combat::Cause;
use super::matches::Match;
use super::signals::*;
use super::GameSet;
use crate::arena;

pub const START: (Sound, f32) = (Sound::EntityPlayerLevelup, 1.0);
pub const COUNTDOWN: (Sound, f32) = (Sound::BlockNoteBlockHat, 1.0);
pub const RESPAWN: (Sound, f32) = (Sound::BlockNoteBlockPling, 1.5);
pub const WIN: (Sound, f32) = (Sound::EntityPlayerLevelup, 0.8);
pub const LOSS: (Sound, f32) = (Sound::EntityBlazeDeath, 0.8);
pub const BED: (Sound, f32) = (Sound::EntityEnderDragonGrowl, 1.0);
pub const KILL: (Sound, f32) = (Sound::EntityExperienceOrbPickup, 1.0);
pub const PURCHASE: (Sound, f32) = (Sound::EntityExperienceOrbPickup, 1.4);
pub const REFUSAL: (Sound, f32) = (Sound::EntityVillagerNo, 1.0);

const BLOCK_BROKEN: i32 = 2001;

/// Plays a sound for one player only.
pub fn tell(client: &mut Client, position: DVec3, (sound, pitch): (Sound, f32)) {
    client.play_sound(sound, SoundCategory::Player, position, 1.0, pitch);
}

#[derive(bevy_ecs::system::SystemParam)]
struct Listeners<'w, 's> {
    matches: Query<'w, 's, &'static Match>,
    clients: Query<
        'w,
        's,
        (&'static mut Client, &'static Position, &'static EntityId),
        Without<Despawned>,
    >,
}

impl Listeners<'_, '_> {
    fn one(&mut self, player: Entity, sound: (Sound, f32)) {
        if let Ok((mut client, position, _)) = self.clients.get_mut(player) {
            tell(&mut client, position.0, sound);
        }
    }

    /// Runs for every player in the match.
    fn each(&mut self, id: Entity, mut hear: impl FnMut(Entity, &mut Client, DVec3, EntityId)) {
        let Ok(game) = self.matches.get(id) else {
            return;
        };
        for &player in &game.roster {
            if let Ok((mut client, position, entity_id)) = self.clients.get_mut(player) {
                hear(player, &mut client, position.0, *entity_id);
            }
        }
    }

    fn all(&mut self, id: Entity, sound: (Sound, f32)) {
        self.each(id, |_, client, position, _| tell(client, position, sound));
    }
}

fn match_events(
    mut countdown: EventReader<CountdownTick>,
    mut started: EventReader<MatchStarted>,
    mut respawned: EventReader<PlayerRespawned>,
    mut died: EventReader<PlayerDied>,
    mut ended: EventReader<MatchEnded>,
    mut listeners: Listeners,
) {
    for event in countdown.read() {
        listeners.all(event.id, COUNTDOWN);
    }
    for event in started.read() {
        listeners.all(event.id, START);
    }
    for event in respawned.read() {
        listeners.one(event.player, RESPAWN);
    }
    for event in died.read() {
        if let Some(killer) = event.killer.filter(|killer| *killer != event.victim) {
            listeners.one(killer, KILL);
        }
    }
    for event in ended.read() {
        for &(player, team) in &event.players {
            let won = event.winner == Some(team);
            listeners.one(player, if won { WIN } else { LOSS });
        }
    }
}

/// What others in the match hear and see of a player's doings. That player's
/// client has already played it; the 1.8 adapter adds what 1.8 leaves out.
fn doings(
    mut placed: EventReader<BlockPlaced>,
    mut broken: EventReader<BlockBroken>,
    mut beds: EventReader<BedBroken>,
    mut hurt: EventReader<PlayerHurt>,
    positions: Query<&Position>,
    mut listeners: Listeners,
) {
    for event in placed.read() {
        listeners.each(event.id, |player, client, _, _| {
            if player != event.player {
                client.play_sound(
                    placing(event.block),
                    SoundCategory::Block,
                    arena::center(event.pos),
                    1.0,
                    0.8,
                );
            }
        });
    }
    for event in broken.read() {
        listeners.each(event.id, |player, client, _, _| {
            if player != event.player {
                // This also shows the particles.
                client.write_packet(&WorldEventS2c {
                    event: BLOCK_BROKEN,
                    location: event.pos,
                    data: event.block.to_raw().into(),
                    disable_relative_volume: false,
                });
            }
        });
    }
    for event in beds.read() {
        listeners.all(event.id, BED);
    }
    for event in hurt.read() {
        if event.cause != Cause::Melee || !event.fresh || event.lethal {
            continue;
        }
        let Ok(at) = positions.get(event.victim) else {
            continue;
        };
        listeners.each(event.id, |player, client, _, _| {
            if player != event.victim {
                let sound = Sound::EntityPlayerHurt;
                client.play_sound(sound, SoundCategory::Player, at.0, 1.0, 1.0);
            }
        });
    }
}

/// Shows an item flying to a player, which clients play a sound for.
fn pickups(mut picked: EventReader<ItemPickedUp>, mut listeners: Listeners) {
    for event in picked.read() {
        if event.partial {
            // Older clients would remove the rest with the animation.
            listeners.one(event.player, (Sound::EntityItemPickup, 1.0));
            continue;
        }
        let collector = listeners
            .clients
            .get(event.player)
            .map(|(_, _, id)| id.get());
        let Ok(collector) = collector else {
            continue;
        };
        listeners.each(event.id, |player, client, _, _| {
            let own = player == event.player;
            client.write_packet(&ItemPickupAnimationS2c {
                collected_entity_id: VarInt(event.dropped.get()),
                collector_entity_id: VarInt(if own { 0 } else { collector }),
                pickup_item_count: VarInt(event.count.into()),
            });
        });
    }
}

fn shopping(
    mut bought: EventReader<Purchased>,
    mut upgraded: EventReader<UpgradeBought>,
    mut refused: EventReader<PurchaseRefused>,
    mut listeners: Listeners,
) {
    for event in refused.read() {
        if !matches!(event.refusal, Refusal::Unknown | Refusal::TooFar) {
            listeners.one(event.player, REFUSAL);
        }
    }
    for event in bought.read() {
        listeners.one(event.player, PURCHASE);
    }
    for event in upgraded.read() {
        listeners.one(event.player, PURCHASE);
    }
}

pub fn placing(block: BlockState) -> Sound {
    match block {
        BlockState::OAK_PLANKS => Sound::BlockWoodPlace,
        BlockState::TERRACOTTA | BlockState::OBSIDIAN => Sound::BlockStonePlace,
        _ => Sound::BlockWoolPlace,
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (match_events, doings, pickups, shopping)
            .chain()
            .in_set(GameSet::Present),
    );
}

#[cfg(test)]
mod tests;
