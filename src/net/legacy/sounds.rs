use anyhow::Result;
use valence::prelude::*;
use valence::protocol::{Encode, PacketEncoder};

use super::super::write;

/// What a 1.20.1 sound was called in 1.8. Sounds without anything alike in that
/// release have no entry.
pub(in crate::net) fn old_name(modern: &str) -> Option<&'static str> {
    Some(match modern.strip_prefix("minecraft:").unwrap_or(modern) {
        "block.wool.place" | "block.wool.break" | "block.wool.hit" => "dig.cloth",
        "block.wool.step" => "step.cloth",
        "block.wood.place" | "block.wood.break" | "block.wood.hit" => "dig.wood",
        "block.wood.step" => "step.wood",
        "block.stone.place" | "block.stone.break" | "block.stone.hit" => "dig.stone",
        "block.stone.step" => "step.stone",
        "block.gravel.place" | "block.gravel.break" => "dig.gravel",
        "block.sand.place" | "block.sand.break" => "dig.sand",
        "block.grass.place" | "block.grass.break" => "dig.grass",
        "block.glass.break" => "dig.glass",
        "block.anvil.land" => "random.anvil_land",
        "block.anvil.use" => "random.anvil_use",
        "block.anvil.break" => "random.anvil_break",
        "block.chest.open" | "block.ender_chest.open" => "random.chestopen",
        "block.chest.close" | "block.ender_chest.close" => "random.chestclosed",
        "block.note_block.hat" => "note.hat",
        "block.note_block.pling" => "note.pling",
        "block.note_block.bass" => "note.bass",
        "block.note_block.harp" => "note.harp",
        "block.note_block.basedrum" => "note.bd",
        "block.note_block.snare" => "note.snare",
        "block.lever.click" | "ui.button.click" => "random.click",
        "block.portal.travel" => "portal.travel",
        "block.fire.extinguish" => "random.fizz",
        "entity.arrow.shoot"
        | "entity.egg.throw"
        | "entity.snowball.throw"
        | "entity.ender_pearl.throw"
        | "entity.splash_potion.throw" => "random.bow",
        "entity.arrow.hit" => "random.bowhit",
        "entity.arrow.hit_player" => "random.successful_hit",
        "entity.blaze.death" => "mob.blaze.death",
        "entity.blaze.shoot" => "mob.ghast.fireball",
        "entity.ghast.shoot" => "mob.ghast.fireball",
        "entity.creeper.primed" => "creeper.primed",
        "entity.ender_dragon.growl" => "mob.enderdragon.growl",
        "entity.ender_dragon.flap" => "mob.enderdragon.wings",
        "entity.ender_dragon.death" => "mob.enderdragon.end",
        "entity.enderman.teleport" => "mob.endermen.portal",
        "entity.experience_orb.pickup" => "random.orb",
        "entity.generic.drink" => "random.drink",
        "entity.generic.eat" => "random.eat",
        "entity.generic.explode" => "random.explode",
        "entity.iron_golem.death" => "mob.irongolem.death",
        "entity.iron_golem.hurt" => "mob.irongolem.hit",
        "entity.item.pickup" => "random.pop",
        "entity.item.break" => "random.break",
        "entity.lightning_bolt.thunder" => "ambient.weather.thunder",
        "entity.player.hurt" => "game.player.hurt",
        "entity.player.death" => "game.player.die",
        "entity.player.levelup" => "random.levelup",
        "entity.player.burp" => "random.burp",
        "entity.silverfish.death" => "mob.silverfish.kill",
        "entity.silverfish.hurt" => "mob.silverfish.hit",
        "entity.tnt.primed" => "game.tnt.primed",
        "entity.villager.no" => "mob.villager.no",
        "entity.villager.yes" => "mob.villager.yes",
        "entity.villager.ambient" => "mob.villager.idle",
        "entity.firework_rocket.launch" => "fireworks.launch",
        "entity.firework_rocket.blast" => "fireworks.blast",
        "entity.wither.spawn" => "mob.wither.spawn",
        _ => return None,
    })
}

pub(super) fn placing(block: BlockState) -> &'static str {
    let name = block.to_kind().to_str();
    let has = |part: &str| name.ends_with(part);
    if has("_wool") {
        "dig.cloth"
    } else if has("_planks") || has("_log") || name == "bookshelf" {
        "dig.wood"
    } else if name == "ladder" {
        "dig.ladder"
    } else if name == "sponge" {
        "dig.grass"
    } else if ["dirt", "coarse_dirt", "clay"].contains(&name) {
        "dig.gravel"
    } else {
        "dig.stone"
    }
}

/// The pitch was a single byte until 1.9.4.
pub(in crate::net) fn pitch(value: f32) -> u8 {
    (value * 63.0) as u8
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sounds_of_the_game_exist_on_the_oldest_release() {
        for (sound, _) in crate::game::sounds::ALL {
            let name = sound.to_ident();
            assert!(old_name(name.as_str()).is_some(), "{name} is silent on 1.8");
        }
    }
}
