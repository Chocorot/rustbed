use anyhow::Result;
use valence::prelude::*;
use valence::protocol::packets::play::PlaySoundS2c;
use valence::protocol::sound::SoundId;
use valence::protocol::{Encode, PacketEncoder};

use super::super::write;

/// The names that the sounds in Skyforge had in 1.8.
fn name(modern: &str) -> Option<&'static str> {
    Some(match modern {
        "minecraft:block.wool.place" => "dig.cloth",
        "minecraft:block.wood.place" => "dig.wood",
        "minecraft:block.stone.place" => "dig.stone",
        "minecraft:block.note_block.hat" => "note.hat",
        "minecraft:block.note_block.pling" => "note.pling",
        "minecraft:entity.blaze.death" => "mob.blaze.death",
        "minecraft:entity.ender_dragon.growl" => "mob.enderdragon.growl",
        "minecraft:entity.experience_orb.pickup" => "random.orb",
        "minecraft:entity.item.pickup" => "random.pop",
        "minecraft:entity.player.hurt" => "game.player.hurt",
        "minecraft:entity.player.levelup" => "random.levelup",
        "minecraft:entity.villager.no" => "mob.villager.no",
        _ => return None,
    })
}

pub(super) fn placing(block: BlockState) -> &'static str {
    match block {
        BlockState::OAK_PLANKS => "dig.wood",
        BlockState::TERRACOTTA | BlockState::OBSIDIAN => "dig.stone",
        _ => "dig.cloth",
    }
}

/// The pitch was a single byte until 1.9.4.
pub(in crate::net) fn pitch(value: f32) -> u8 {
    (value * 63.0) as u8
}

pub(super) fn play(packet: PlaySoundS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    let SoundId::Direct { id, .. } = &packet.id else {
        return Ok(());
    };
    let Some(name) = name(id.as_str()) else {
        return Ok(());
    };
    let position = packet.position.as_dvec3() / 8.0;
    write_sound(name, position, packet.volume, packet.pitch, encoder)
}

pub(super) fn write_sound(
    name: &str,
    position: DVec3,
    volume: f32,
    tone: f32,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    write(encoder, 0x29, |out| {
        name.encode(&mut *out)?;
        (position * 8.0).as_ivec3().encode(&mut *out)?;
        volume.encode(&mut *out)?;
        pitch(tone).encode(out)
    })
}
