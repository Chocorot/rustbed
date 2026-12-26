//! Effects on the world and the player: particles, explosions, sounds, status
//! effects, block events and the like.

use std::borrow::Cow;
use std::collections::HashMap;

use anyhow::Result;
use valence::ident;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::*;
use valence::protocol::sound::{SoundCategory, SoundId};
use valence::protocol::{Decode, Encode, Packet, PacketEncoder, VarInt, VarLong, Velocity};

use super::super::legacy::sounds;
use super::entities::own;
use super::items;
use super::table::*;
use super::tables::{Out, PARTICLES};

/// The 1.20.1 ID of the block that the world event for breaking one carries.
const BLOCK_BROKEN: i32 = 2001;

pub(in crate::net) struct Fx {
    table: &'static Table,
    /// Who rides what, which 1.8 has to be told about one by one.
    riders: HashMap<i32, Vec<i32>>,
}

impl Fx {
    pub fn new(table: &'static Table) -> Self {
        Self {
            table,
            riders: HashMap::new(),
        }
    }

    /// Translates a packet if it is one of these, and says whether it was.
    pub fn packet(&mut self, frame: &PacketFrame, encoder: &mut PacketEncoder) -> Result<bool> {
        let table = self.table;
        match frame.id {
            ParticleS2c::ID => {
                if let Some(burst) = Burst::read(table, &frame.body)? {
                    burst.write(table, encoder)?;
                }
            }
            ExplosionS2c::ID => explosion(table, frame.decode::<ExplosionS2c>()?, encoder)?,
            PlaySoundS2c::ID => sound(table, frame.decode::<PlaySoundS2c<'_>>()?, encoder)?,
            WorldEventS2c::ID => world_event(table, frame.decode::<WorldEventS2c>()?, encoder)?,
            BlockEventS2c::ID => block_event(table, frame.decode::<BlockEventS2c>()?, encoder)?,
            BlockBreakingProgressS2c::ID => {
                let p = frame.decode::<BlockBreakingProgressS2c>()?;
                table.write(encoder, Out::BlockBreak, |out| {
                    p.entity_id.encode(&mut *out)?;
                    table.position(p.position, out)?;
                    p.destroy_stage.encode(out)
                })?;
            }
            EntityStatusEffectS2c::ID => {
                effect(table, frame.decode::<EntityStatusEffectS2c>()?, encoder)?
            }
            RemoveEntityStatusEffectS2c::ID => {
                let p = frame.decode::<RemoveEntityStatusEffectS2c>()?;
                if let Some(effect) = effect_id(table, p.effect_id.0) {
                    table.write(encoder, Out::RemoveEffect, |out| {
                        p.entity_id.encode(&mut *out)?;
                        if table.protocol < V1_18_2 {
                            (effect as u8).encode(out)
                        } else {
                            VarInt(effect).encode(out)
                        }
                    })?;
                }
            }
            ExperienceBarUpdateS2c::ID => copy(table, Out::Experience, frame, encoder)?,
            SetCameraEntityS2c::ID => copy(table, Out::Camera, frame, encoder)?,
            EntityPassengersSetS2c::ID => {
                self.passengers(frame.decode::<EntityPassengersSetS2c<'_>>()?, encoder)?
            }
            CooldownUpdateS2c::ID => {
                cooldown(table, frame.decode::<CooldownUpdateS2c>()?, encoder)?
            }
            WorldTimeUpdateS2c::ID => time(table, frame.decode::<WorldTimeUpdateS2c>()?, encoder)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn passengers(
        &mut self,
        p: EntityPassengersSetS2c<'_>,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        let table = self.table;
        let riders: Vec<i32> = p
            .passengers
            .iter()
            .map(|id| if id.0 == 0 { own(table) } else { id.0 })
            .collect();
        if table.protocol >= V1_9 {
            return table.write(encoder, Out::Passengers, |out| {
                p.entity_id.encode(&mut *out)?;
                VarInt(riders.len() as i32).encode(&mut *out)?;
                riders
                    .iter()
                    .try_for_each(|id| VarInt(*id).encode(&mut *out))
            });
        }
        // 1.8 attaches one entity to another, and detaches with no vehicle.
        let before = self.riders.insert(p.entity_id.0, riders.clone());
        let left = before
            .unwrap_or_default()
            .into_iter()
            .filter(|rider| !riders.contains(rider))
            .map(|rider| (rider, -1));
        let joined = riders.iter().map(|&rider| (rider, p.entity_id.0));
        for (rider, vehicle) in left.chain(joined) {
            table.write(encoder, Out::Passengers, |out| {
                rider.encode(&mut *out)?;
                vehicle.encode(&mut *out)?;
                false.encode(out) // Not a leash.
            })?;
        }
        Ok(())
    }
}

fn copy(
    table: &Table,
    packet: Out,
    frame: &PacketFrame,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    table.write(encoder, packet, |out| {
        out.extend_from_slice(&frame.body);
        Ok(())
    })
}

/// The data a particle of the client's release carries after its ID.
enum Data {
    None,
    Block(BlockState),
    Item(ItemStack),
    Dust {
        from: [f32; 3],
        scale: f32,
        to: Option<[f32; 3]>,
    },
    /// Fixed values for particles that only gained data after 1.20.1.
    Color,
    Power,
    ColorPower,
}

struct Burst {
    id: i32,
    long_distance: bool,
    position: DVec3,
    offset: Vec3,
    speed: f32,
    count: i32,
    data: Data,
}

fn index(name: &str) -> usize {
    PARTICLES
        .iter()
        .position(|known| *known == name)
        .unwrap_or(0)
}

/// The release's particle for a 1.20.1 one, by name.
fn named(table: &Table, name: &str) -> Option<i32> {
    table.particle(index(name))
}

impl Burst {
    /// Reads a 1.20.1 particle packet. Returns nothing for a particle that the
    /// release lacks.
    fn read(table: &Table, mut body: &[u8]) -> Result<Option<Self>> {
        let body = &mut body;
        let source = usize::try_from(VarInt::decode(body)?.0)?;
        let long_distance = bool::decode(body)?;
        let position = DVec3::decode(body)?;
        let offset = Vec3::decode(body)?;
        let speed = f32::decode(body)?;
        let count = i32::decode(body)?;
        let Some(name) = PARTICLES.get(source) else {
            return Ok(None);
        };
        let data = match *name {
            "block" | "block_marker" | "falling_dust" => {
                let state = u16::try_from(VarInt::decode(body)?.0)?;
                Data::Block(BlockState::from_raw(state).unwrap_or(BlockState::STONE))
            }
            "item" => Data::Item(ItemStack::decode(body)?),
            "dust" => Data::Dust {
                from: <[f32; 3]>::decode(body)?,
                scale: f32::decode(body)?,
                to: None,
            },
            "dust_color_transition" => Data::Dust {
                from: <[f32; 3]>::decode(body)?,
                scale: f32::decode(body)?,
                to: Some(<[f32; 3]>::decode(body)?),
            },
            // Sculk has nothing to stand in for it, and Rustbed has none.
            "sculk_charge" | "shriek" | "vibration" => return Ok(None),
            _ => Data::None,
        };
        let Some(id) = table.particle(source) else {
            return Ok(None);
        };
        Ok(Some(Self {
            id,
            long_distance,
            position,
            offset,
            speed,
            count,
            data: fit(table, id, data),
        }))
    }

    fn write(&self, table: &Table, encoder: &mut PacketEncoder) -> Result<()> {
        let protocol = table.protocol;
        // Before 1.13 a colored dust is a single red one whose spread is its color.
        if protocol < V1_13 {
            if let Data::Dust { from, .. } = self.data {
                let [red, green, blue] = from;
                let color = Vec3::new(red.max(0.001), green, blue);
                for _ in 0..self.count.clamp(1, 16) {
                    table.write(encoder, Out::Particle, |out| {
                        self.head(table, color, 1.0, 0, out)
                    })?;
                }
                return Ok(());
            }
        }
        table.write(encoder, Out::Particle, |out| {
            if protocol >= V26_3 {
                VarInt(self.id).encode(&mut *out)?;
                self.data(table, out)?;
                self.long_distance.encode(&mut *out)?;
                false.encode(&mut *out)?; // Respect the particle setting.
                self.position.encode(&mut *out)?;
                self.offset.encode(&mut *out)?;
                [self.speed; 3]
                    .iter()
                    .try_for_each(|v| v.encode(&mut *out))?;
                VarInt(self.count).encode(&mut *out)?;
                return VarInt(0).encode(out); // No randomization.
            }
            self.head(table, self.offset, self.speed, self.count, out)?;
            self.data(table, out)
        })
    }

    /// Everything before the data, until 26.3 moved it.
    fn head(
        &self,
        table: &Table,
        offset: Vec3,
        speed: f32,
        count: i32,
        out: &mut Vec<u8>,
    ) -> Result<()> {
        let protocol = table.protocol;
        if protocol < V1_19 {
            self.id.encode(&mut *out)?;
        } else if protocol < V1_20_5 {
            VarInt(self.id).encode(&mut *out)?;
        }
        self.long_distance.encode(&mut *out)?;
        if protocol >= V1_21_4 {
            false.encode(&mut *out)?; // Respect the particle setting.
        }
        if protocol < V1_15 {
            self.position.as_vec3().encode(&mut *out)?;
        } else {
            self.position.encode(&mut *out)?;
        }
        offset.encode(&mut *out)?;
        speed.encode(&mut *out)?;
        count.encode(&mut *out)?;
        if protocol >= V1_20_5 {
            VarInt(self.id).encode(out)?;
        }
        Ok(())
    }

    fn data(&self, table: &Table, out: &mut Vec<u8>) -> Result<()> {
        let protocol = table.protocol;
        match &self.data {
            Data::None => Ok(()),
            Data::Block(block) if protocol < V1_13 => {
                let state = table.state(*block);
                // Cracks pack the two numbers, falling dust has its own form.
                VarInt(state >> 4 | (state & 15) << 12).encode(out)
            }
            Data::Block(block) => VarInt(table.state(*block)).encode(out),
            Data::Item(item) if protocol < V1_13 => {
                let id = table.item(item.item);
                VarInt(id >> 16).encode(&mut *out)?;
                VarInt(id & 0xffff).encode(out)
            }
            // 26.1 writes the item alone, without the flag for an empty stack.
            Data::Item(item) if protocol >= V26_1 => {
                VarInt(table.item(item.item)).encode(&mut *out)?;
                VarInt(item.count.max(1).into()).encode(&mut *out)?;
                VarInt(0).encode(&mut *out)?;
                VarInt(0).encode(out)
            }
            Data::Item(item) => items::stack(table, item, out),
            Data::Dust { from, scale, to } if protocol >= V1_21_2 => {
                rgb(*from).encode(&mut *out)?;
                if let Some(to) = to {
                    rgb(*to).encode(&mut *out)?;
                }
                scale.encode(out)
            }
            // The target color came last until the colors became integers.
            Data::Dust { from, scale, to } => {
                from.iter().try_for_each(|v| v.encode(&mut *out))?;
                if protocol >= V1_20_5 {
                    if let Some(to) = to {
                        to.iter().try_for_each(|v| v.encode(&mut *out))?;
                    }
                    return scale.encode(out);
                }
                scale.encode(&mut *out)?;
                to.iter().flatten().try_for_each(|v| v.encode(&mut *out))
            }
            Data::Color => (-1i32).encode(out),
            Data::Power => 1f32.encode(out),
            Data::ColorPower => {
                (-1i32).encode(&mut *out)?;
                1f32.encode(out)
            }
        }
    }
}

fn rgb(color: [f32; 3]) -> i32 {
    color.iter().fold(0, |rgb, part| {
        rgb << 8 | (part.clamp(0.0, 1.0) * 255.0) as i32
    })
}

/// Matches the data to the particle the release shows, which may be a stand-in
/// of another kind.
fn fit(table: &Table, id: i32, data: Data) -> Data {
    let protocol = table.protocol;
    let is = |name: &str| named(table, name) == Some(id);
    match data {
        Data::Dust { from, scale, to } => Data::Dust {
            from,
            scale,
            to: to.filter(|_| !is("dust")),
        },
        Data::None if protocol >= V1_20_5 && is("entity_effect") => Data::Color,
        Data::None if protocol >= V1_21_9 && is("flash") => Data::Color,
        Data::None if protocol >= V1_21_9 && is("dragon_breath") => Data::Power,
        Data::None if protocol >= V1_21_9 && (is("effect") || is("instant_effect")) => {
            Data::ColorPower
        }
        other => other,
    }
}

/// Releases differ in how they show an explosion, so it becomes particles, its
/// sound and a push, which all of them know. Blocks arrive as block changes.
fn explosion(table: &Table, p: ExplosionS2c, encoder: &mut PacketEncoder) -> Result<()> {
    let name = if p.strength >= 2.0 {
        "explosion_emitter"
    } else {
        "explosion"
    };
    if let Some(id) = named(table, name) {
        let burst = Burst {
            id,
            long_distance: true,
            position: p.pos,
            offset: Vec3::ZERO,
            speed: 0.0,
            count: 1,
            data: Data::None,
        };
        burst.write(table, encoder)?;
    }
    let boom = PlaySoundS2c {
        id: SoundId::Direct {
            id: ident!("entity.generic.explode").into(),
            range: None,
        },
        category: SoundCategory::Block,
        position: (p.pos * 8.0).as_ivec3(),
        volume: 4.0,
        pitch: 0.8,
        seed: 0,
    };
    sound(table, boom, encoder)?;
    if p.player_motion == Vec3::ZERO {
        return Ok(());
    }
    // This sets the velocity, where the explosion packet would add to it.
    let push = p.player_motion.to_array();
    let velocity = Velocity(push.map(|part| (part * 8000.0) as i16));
    let mut body = Vec::new();
    VarInt(own(table)).encode(&mut body)?;
    if table.protocol < V1_21_9 {
        velocity.encode(&mut body)?;
    } else {
        super::entities::velocity(velocity, &mut body)?;
    }
    table.write(encoder, Out::Velocity, |out| {
        out.extend_from_slice(&body);
        Ok(())
    })
}

/// The thunder of a bolt, which old clients leave to the server.
pub(super) fn thunder(table: &Table, at: DVec3, encoder: &mut PacketEncoder) -> Result<()> {
    let thunder = PlaySoundS2c {
        id: SoundId::Direct {
            id: ident!("entity.lightning_bolt.thunder").into(),
            range: None,
        },
        category: SoundCategory::Weather,
        position: (at * 8.0).as_ivec3(),
        volume: 4.0,
        pitch: 0.9,
        seed: 0,
    };
    sound(table, thunder, encoder)
}

/// Sounds renamed in 1.13, as parts of their names.
const OLD_SOUNDS: [(&str, &str); 11] = [
    ("block.wool.", "block.cloth."),
    ("block.note_block.", "block.note."),
    ("block.lily_pad.", "block.waterlily."),
    ("block.ender_chest.", "block.enderchest."),
    ("entity.enderman.", "entity.endermen."),
    ("entity.iron_golem.", "entity.irongolem."),
    ("entity.ender_dragon.", "entity.enderdragon."),
    ("entity.ender_pearl.", "entity.enderpearl."),
    ("entity.ender_eye.", "entity.endereye."),
    ("entity.firework_rocket.", "entity.firework."),
    ("entity.lightning_bolt.", "entity.lightning."),
];

fn old_sound(name: &str) -> String {
    OLD_SOUNDS
        .iter()
        .fold(name.to_owned(), |name, (new, old)| name.replace(new, old))
}

fn sound(table: &Table, p: PlaySoundS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    let protocol = table.protocol;
    if protocol >= V1_19_3 {
        return table.write(encoder, Out::Sound, |out| p.encode(out));
    }
    let SoundId::Direct { id, .. } = &p.id else {
        return Ok(());
    };
    let name: Cow<str> = if protocol == V1_8 {
        // Most later sounds have nothing alike in 1.8, so they are left out.
        match sounds::old_name(id.as_str()) {
            Some(name) => name.into(),
            None => return Ok(()),
        }
    } else if protocol < V1_13 {
        old_sound(id.as_str()).into()
    } else {
        id.as_str().into()
    };
    table.write(encoder, Out::Sound, |out| {
        name.as_ref().encode(&mut *out)?;
        if protocol >= V1_9 {
            p.category.encode(&mut *out)?;
        }
        p.position.encode(&mut *out)?;
        p.volume.encode(&mut *out)?;
        if protocol < V1_10 {
            return sounds::pitch(p.pitch).encode(out);
        }
        p.pitch.encode(&mut *out)?;
        if protocol >= V1_19 {
            p.seed.encode(out)?;
        }
        Ok(())
    })
}

fn world_event(table: &Table, p: WorldEventS2c, encoder: &mut PacketEncoder) -> Result<()> {
    table.write(encoder, Out::WorldEvent, |out| {
        p.event.encode(&mut *out)?;
        table.position(p.location, out)?;
        let mut data = p.data;
        if p.event == BLOCK_BROKEN {
            let block = u16::try_from(data).ok().and_then(BlockState::from_raw);
            data = table.state(block.unwrap_or(BlockState::STONE));
            if table.protocol < V1_13 {
                data = data >> 4 | (data & 15) << 12;
            }
        }
        data.encode(&mut *out)?;
        p.disable_relative_volume.encode(out)
    })
}

/// Chest lids, note blocks and pistons.
fn block_event(table: &Table, p: BlockEventS2c, encoder: &mut PacketEncoder) -> Result<()> {
    let block = if table.protocol < V1_13 {
        table.state(p.block_type.to_state()) >> 4
    } else {
        let blocks = &table.ids.get().blocks;
        let id = blocks.get(usize::from(p.block_type.to_raw()));
        id.copied().unwrap_or(0)
    };
    table.write(encoder, Out::BlockEvent, |out| {
        table.position(p.position, out)?;
        p.action_id.encode(&mut *out)?;
        p.action_parameter.encode(&mut *out)?;
        VarInt(block).encode(out)
    })
}

/// The number of a 1.20.1 effect in a release, if the release has it.
fn effect_id(table: &Table, id: i32) -> Option<i32> {
    let last = match table.protocol {
        ..V1_9 => 23,
        V1_9..V1_13 => 27,
        V1_13..V1_14 => 30,
        V1_14..V1_19 => 32,
        _ => 33,
    };
    // Effects count from 0 since 1.20.2.
    let first = i32::from(table.protocol >= V1_20_2);
    (id <= last).then_some(id - first)
}

fn effect(table: &Table, p: EntityStatusEffectS2c, encoder: &mut PacketEncoder) -> Result<()> {
    let protocol = table.protocol;
    let Some(effect) = effect_id(table, p.effect_id.0) else {
        return Ok(());
    };
    let mut flags = Vec::new();
    p.flags.encode(&mut flags)?;
    table.write(encoder, Out::Effect, |out| {
        p.entity_id.encode(&mut *out)?;
        if protocol < V1_18_2 {
            (effect as u8).encode(&mut *out)?;
        } else {
            VarInt(effect).encode(&mut *out)?;
        }
        if protocol >= V1_20_5 {
            VarInt(p.amplifier.into()).encode(&mut *out)?;
        } else {
            p.amplifier.encode(&mut *out)?;
        }
        p.duration.encode(&mut *out)?;
        if protocol == V1_8 {
            return (!p.flags.show_particles()).encode(out);
        }
        out.extend_from_slice(&flags);
        if (V1_19..V1_20_5).contains(&protocol) {
            false.encode(out)?; // No darkness pulse.
        }
        Ok(())
    })
}

fn cooldown(table: &Table, p: CooldownUpdateS2c, encoder: &mut PacketEncoder) -> Result<()> {
    // 1.8 has no cooldowns to draw.
    if table.protocol < V1_9 {
        return Ok(());
    }
    table.write(encoder, Out::Cooldown, |out| {
        if table.protocol >= V1_21_2 {
            format!("minecraft:{}", p.item_id.to_str()).encode(&mut *out)?;
        } else {
            let id = table.item(p.item_id);
            let numbered = table.protocol < V1_13;
            VarInt(if numbered { id >> 16 } else { id }).encode(&mut *out)?;
        }
        p.cooldown_ticks.encode(out)
    })
}

fn time(table: &Table, p: WorldTimeUpdateS2c, encoder: &mut PacketEncoder) -> Result<()> {
    table.write(encoder, Out::Time, |out| {
        p.world_age.encode(&mut *out)?;
        // Until 1.21.1 a negative time of day stands still.
        let ticking = p.time_of_day >= 0;
        if table.protocol < V1_21_2 {
            return p.time_of_day.encode(out);
        }
        let time = p.time_of_day.saturating_abs();
        if table.protocol < V26_1 {
            time.encode(&mut *out)?;
            return ticking.encode(out);
        }
        VarInt(1).encode(&mut *out)?; // One clock.
        VarInt(table.overworld_clock).encode(&mut *out)?;
        VarLong(time).encode(&mut *out)?;
        0f32.encode(&mut *out)?; // Part of a tick.
        f32::from(u8::from(ticking)).encode(out) // Rate.
    })
}

#[cfg(test)]
mod tests {
    use super::old_sound;

    #[test]
    fn sounds_have_the_names_that_1_12_knew() {
        // From the sounds.json of 1.9.4 and 1.12.2.
        for (new, old) in [
            ("block.wool.place", "block.cloth.place"),
            ("block.note_block.pling", "block.note.pling"),
            ("block.ender_chest.open", "block.enderchest.open"),
            ("block.chest.open", "block.chest.open"),
            ("entity.ender_dragon.growl", "entity.enderdragon.growl"),
            ("entity.ender_pearl.throw", "entity.enderpearl.throw"),
            ("entity.enderman.teleport", "entity.endermen.teleport"),
            ("entity.iron_golem.hurt", "entity.irongolem.hurt"),
            ("entity.firework_rocket.blast", "entity.firework.blast"),
            ("entity.lightning_bolt.thunder", "entity.lightning.thunder"),
        ] {
            assert_eq!(old_sound(new), old);
        }
    }
}
