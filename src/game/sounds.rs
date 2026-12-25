//! Sounds that a client does not make by itself. Clients play their own
//! footsteps, the blocks they place and break, and their own pain.

use valence::entity::EntityId;
use valence::protocol::packets::play::{ItemPickupAnimationS2c, WorldEventS2c};
use valence::protocol::sound::{Sound, SoundCategory};

use super::*;

pub(super) const START: (Sound, f32) = (Sound::EntityPlayerLevelup, 1.0);
pub(super) const COUNTDOWN: (Sound, f32) = (Sound::BlockNoteBlockHat, 1.0);
pub(super) const RESPAWN: (Sound, f32) = (Sound::BlockNoteBlockPling, 1.5);
pub(super) const WIN: (Sound, f32) = (Sound::EntityPlayerLevelup, 0.8);
pub(super) const LOSS: (Sound, f32) = (Sound::EntityBlazeDeath, 0.8);
pub(super) const BED: (Sound, f32) = (Sound::EntityEnderDragonGrowl, 1.0);
pub(super) const KILL: (Sound, f32) = (Sound::EntityExperienceOrbPickup, 1.0);
pub(super) const PURCHASE: (Sound, f32) = (Sound::EntityExperienceOrbPickup, 1.4);
pub(super) const REFUSAL: (Sound, f32) = (Sound::EntityVillagerNo, 1.0);

const BLOCK_BROKEN: i32 = 2001;

/// Something that other players in the match hear.
pub(super) enum Noise {
    Placed(BlockPos, BlockState),
    Broken(BlockPos, BlockState),
}

/// Plays a sound for one player only.
pub(super) fn tell(client: &mut Client, position: DVec3, (sound, pitch): (Sound, f32)) {
    client.play_sound(sound, SoundCategory::Player, position, 1.0, pitch);
}

/// Every player in the match but the one who did it. That client has already
/// played the sound; the 1.8 adapter adds those which 1.8 leaves out.
pub(super) fn others(
    clients: &mut Query<PlayerQuery, Without<Despawned>>,
    maker: EntityId,
    mode: Mode,
    noise: &Noise,
) {
    for mut entry in clients {
        if *entry.entity_id == maker || entry.player.seat.is_none_or(|seat| seat.mode != mode) {
            continue;
        }
        match *noise {
            Noise::Placed(pos, block) => entry.client.play_sound(
                placing(block),
                SoundCategory::Block,
                arena::center(pos),
                1.0,
                0.8,
            ),
            // This also shows the particles.
            Noise::Broken(location, block) => entry.client.write_packet(&WorldEventS2c {
                event: BLOCK_BROKEN,
                location,
                data: block.to_raw().into(),
                disable_relative_volume: false,
            }),
        }
    }
}

fn placing(block: BlockState) -> Sound {
    match block {
        BlockState::OAK_PLANKS => Sound::BlockWoodPlace,
        BlockState::TERRACOTTA | BlockState::OBSIDIAN => Sound::BlockStonePlace,
        _ => Sound::BlockWoolPlace,
    }
}

/// Shows an item flying to a player, which clients play a sound for.
pub(super) fn collected(
    clients: &mut Query<PlayerQuery, (Without<Despawned>, Without<shop::Drop>)>,
    mode: Mode,
    item: EntityId,
    collector: EntityId,
    count: i8,
) {
    for mut entry in clients {
        if entry.player.seat.is_none_or(|seat| seat.mode != mode) {
            continue;
        }
        let own = *entry.entity_id == collector;
        entry.client.write_packet(&ItemPickupAnimationS2c {
            collected_entity_id: VarInt(item.get()),
            collector_entity_id: VarInt(if own { 0 } else { collector.get() }),
            pickup_item_count: VarInt(count.into()),
        });
    }
}
