//! Entities: spawning, metadata, equipment, attributes, movement and the player
//! list. Every release but 1.20.1 goes through here, 1.8 included.
//!
//! # Players without a client
//!
//! A shopkeeper or other fake player needs a player list entry with a
//! `textures` property and `listed` off, then a player entity with the same
//! UUID. Releases until 1.19.2 cannot hide an entry, so theirs is added just
//! before the entity appears and removed a moment later, once the skin loaded.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::Result;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::entity_attributes_s2c::AttributeProperty;
use valence::protocol::packets::play::*;
use valence::protocol::{ByteAngle, Decode, Encode, Packet, PacketEncoder, VarInt, Velocity};

use super::super::legacy::entities::skip;
use super::items;
use super::table::*;
use super::tables::Out;

/// How long a player list entry has to stay for a client to load its skin.
const SKIN_TIME: Duration = Duration::from_secs(3);

/// The kinds Rustbed shows, in the order of `Table::entities`, with their
/// numbers before 1.13: mobs have one set and everything else another.
const KINDS: [(EntityKind, u8); 17] = [
    (EntityKind::PLAYER, 0),
    (EntityKind::VILLAGER, 120),
    (EntityKind::ITEM, 2),
    (EntityKind::ARMOR_STAND, 78),
    (EntityKind::ARROW, 60),
    (EntityKind::FIREBALL, 63),
    (EntityKind::SMALL_FIREBALL, 64),
    (EntityKind::EGG, 62),
    (EntityKind::SNOWBALL, 61),
    (EntityKind::ENDER_PEARL, 65),
    (EntityKind::TNT, 50),
    (EntityKind::IRON_GOLEM, 99),
    (EntityKind::SILVERFISH, 60),
    (EntityKind::ENDER_DRAGON, 63),
    (EntityKind::FIREWORK_ROCKET, 76),
    (EntityKind::LIGHTNING, 1),
    (EntityKind::FALLING_BLOCK, 70),
];

/// The number of the client's own player. Valence calls it 0, which clients from
/// 26.2 on take for an entity without a number yet, and crash. Valence counts the
/// other entities up from 1, so they stay clear of this one.
pub(super) fn own(table: &Table) -> i32 {
    if table.protocol < V26_2 {
        0
    } else {
        i32::MAX
    }
}

/// Metadata for 1.8 that says nothing: flags of 0, then the end. That release
/// throws an error over a list without a field.
const OLD_METADATA: [u8; 3] = [0, 0, 127];

/// Puts that number into a packet about one entity, which starts with its ID.
pub(super) fn renumber(table: &Table, frame: &mut PacketFrame) -> Result<()> {
    if own(table) == 0 {
        return Ok(());
    }
    let mut rest = &frame.body[..];
    let mut body = Vec::new();
    match frame.id {
        EntityStatusS2c::ID if i32::decode(&mut rest)? == 0 => own(table).encode(&mut body)?,
        EntityTrackerUpdateS2c::ID
        | EntityEquipmentUpdateS2c::ID
        | EntityVelocityUpdateS2c::ID
        | EntityPositionS2c::ID
        | EntityAnimationS2c::ID
        | EntityDamageS2c::ID
        | DamageTiltS2c::ID
        | EntityAttributesS2c::ID
        | EntityStatusEffectS2c::ID
        | RemoveEntityStatusEffectS2c::ID
        | SetCameraEntityS2c::ID
            if VarInt::decode(&mut rest)?.0 == 0 =>
        {
            VarInt(own(table)).encode(&mut body)?
        }
        _ => return Ok(()),
    }
    body.extend_from_slice(rest);
    frame.body = body.as_slice().into();
    Ok(())
}

/// What the adapter remembers about an entity the client can see. Metadata
/// fields only have a meaning together with the kind, and 1.8 also needs to know
/// where an entity is.
struct Entity {
    kind: EntityKind,
    position: DVec3,
    yaw: ByteAngle,
    pitch: ByteAngle,
    flags: u8,
    blocking: bool,
}

/// A player list entry, for releases that have to add and remove it around the
/// entity of a player without a client.
struct Listing {
    username: String,
    properties: Vec<valence::protocol::profile::Property>,
    game_mode: GameMode,
    ping: i32,
    display_name: Option<Text>,
    listed: bool,
}

pub(in crate::net) struct Entities {
    table: &'static Table,
    visible: HashMap<i32, Entity>,
    listings: HashMap<Uuid, Listing>,
    /// Entries to take off the list again, and when.
    hiding: Vec<(Instant, Uuid)>,
    pub(super) skin_time: Duration,
    /// The attributes of the client's own player.
    own: Vec<AttributeProperty<'static>>,
}

impl Entities {
    pub fn new(table: &'static Table) -> Self {
        Self {
            table,
            visible: HashMap::new(),
            listings: HashMap::new(),
            hiding: Vec::new(),
            skin_time: SKIN_TIME,
            own: Vec::new(),
        }
    }

    /// Clients until 1.15 forget their attributes at a respawn, and the game
    /// sends them only when they change.
    pub fn respawned(&mut self, encoder: &mut PacketEncoder) -> Result<()> {
        if self.table.protocol >= V1_16 {
            return Ok(());
        }
        let packet = EntityAttributesS2c {
            entity_id: VarInt(own(self.table)),
            properties: self.own.clone(),
        };
        attributes(self.table, &packet, encoder)
    }

    /// Keeps the attributes of the own player. The new player after a respawn
    /// neither sprints nor has effects, so modifiers are not kept.
    fn remember(&mut self, p: &EntityAttributesS2c<'_>) {
        if p.entity_id.0 != own(self.table) || self.table.protocol >= V1_16 {
            return;
        }
        for property in &p.properties {
            self.own.retain(|known| known.key != property.key);
            self.own.push(AttributeProperty {
                key: property.key.to_string_ident().into(),
                value: property.value,
                modifiers: Vec::new(),
            });
        }
        self.own.sort_by(|a, b| a.key.as_str().cmp(b.key.as_str()));
    }

    pub fn join(&mut self) {
        let player = Entity::new(EntityKind::PLAYER, DVec3::ZERO, ByteAngle(0), ByteAngle(0));
        self.visible.insert(own(self.table), player);
    }

    pub fn position(&self, id: i32) -> Option<DVec3> {
        self.visible.get(&id).map(|entity| entity.position)
    }

    pub fn packet(&mut self, frame: &PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        let table = self.table;
        let old = table.protocol < V1_9;
        match frame.id {
            PlayerSpawnS2c::ID => self.player(frame.decode::<PlayerSpawnS2c>()?, encoder)?,
            EntitySpawnS2c::ID => self.spawn(frame.decode::<EntitySpawnS2c>()?, encoder)?,
            EntityTrackerUpdateS2c::ID => {
                let p = frame.decode::<EntityTrackerUpdateS2c<'_>>()?;
                if let Some(entity) = self.visible.get_mut(&p.entity_id.0) {
                    metadata(table, entity, p, encoder)?;
                }
            }
            EntityEquipmentUpdateS2c::ID => {
                equipment(table, frame.decode::<EntityEquipmentUpdateS2c>()?, encoder)?
            }
            // 1.8 counts movement in 32nds of a block, so its entities are
            // moved to where they ended up instead.
            MoveRelativeS2c::ID if old => {
                let p = frame.decode::<MoveRelativeS2c>()?;
                self.moved(p.entity_id, p.delta, None, p.on_ground, encoder)?;
            }
            RotateAndMoveRelativeS2c::ID if old => {
                let p = frame.decode::<RotateAndMoveRelativeS2c>()?;
                let look = Some((p.yaw, p.pitch));
                self.moved(p.entity_id, p.delta, look, p.on_ground, encoder)?;
            }
            EntityPositionS2c::ID if old => {
                let p = frame.decode::<EntityPositionS2c>()?;
                if let Some(entity) = self.visible.get_mut(&p.entity_id.0) {
                    entity.position = p.position;
                    (entity.yaw, entity.pitch) = (p.yaw, p.pitch);
                    teleport(table, p.entity_id, entity, p.on_ground, encoder)?;
                }
            }
            MoveRelativeS2c::ID if table.protocol >= V26_3 => {
                let p = frame.decode::<MoveRelativeS2c>()?;
                table.write(encoder, Out::Move, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(i32::from(p.on_ground)).encode(&mut *out)?;
                    p.delta.encode(out)
                })?;
            }
            MoveRelativeS2c::ID => copy(table, encoder, Out::Move, frame)?,
            RotateAndMoveRelativeS2c::ID if table.protocol >= V26_3 => {
                let p = frame.decode::<RotateAndMoveRelativeS2c>()?;
                table.write(encoder, Out::MoveLook, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(i32::from(p.on_ground)).encode(&mut *out)?;
                    p.delta.encode(&mut *out)?;
                    p.yaw.encode(&mut *out)?;
                    p.pitch.encode(out)
                })?;
            }
            RotateAndMoveRelativeS2c::ID => copy(table, encoder, Out::MoveLook, frame)?,
            RotateS2c::ID if table.protocol >= V26_3 => {
                let p = frame.decode::<RotateS2c>()?;
                table.write(encoder, Out::Look, |out| {
                    p.entity_id.encode(&mut *out)?;
                    p.on_ground.encode(&mut *out)?;
                    p.yaw.encode(&mut *out)?;
                    p.pitch.encode(out)
                })?;
            }
            RotateS2c::ID => copy(table, encoder, Out::Look, frame)?,
            EntityPositionS2c::ID if table.protocol >= V1_21_2 => {
                let p = frame.decode::<EntityPositionS2c>()?;
                table.write(encoder, Out::PositionSync, |out| {
                    p.entity_id.encode(&mut *out)?;
                    if table.protocol >= V26_3 {
                        VarInt(0).encode(&mut *out)?; // Linear path.
                    }
                    p.position.encode(&mut *out)?;
                    if table.protocol < V26_3 {
                        DVec3::ZERO.encode(&mut *out)?; // Movement.
                    }
                    p.yaw.to_degrees().encode(&mut *out)?;
                    p.pitch.to_degrees().encode(&mut *out)?;
                    if table.protocol >= V26_4 {
                        p.yaw.to_degrees().encode(&mut *out)?; // Head.
                    }
                    p.on_ground.encode(out)
                })?;
            }
            EntityPositionS2c::ID => copy(table, encoder, Out::Teleport, frame)?,
            EntitySetHeadYawS2c::ID => copy(table, encoder, Out::HeadYaw, frame)?,
            EntityStatusS2c::ID => copy(table, encoder, Out::Status, frame)?,
            EntityVelocityUpdateS2c::ID if table.protocol < V1_21_9 => {
                copy(table, encoder, Out::Velocity, frame)?
            }
            EntityVelocityUpdateS2c::ID => {
                let p = frame.decode::<EntityVelocityUpdateS2c>()?;
                table.write(encoder, Out::Velocity, |out| {
                    p.entity_id.encode(&mut *out)?;
                    velocity(p.velocity, out)
                })?;
            }
            EntityAnimationS2c::ID => {
                animation(table, frame.decode::<EntityAnimationS2c>()?, encoder)?
            }
            ItemPickupAnimationS2c::ID => {
                let p = frame.decode::<ItemPickupAnimationS2c>()?;
                table.write(encoder, Out::Collect, |out| {
                    p.collected_entity_id.encode(&mut *out)?;
                    match p.collector_entity_id {
                        VarInt(0) => VarInt(own(table)).encode(&mut *out)?,
                        other => other.encode(&mut *out)?,
                    }
                    if table.protocol >= V1_11 {
                        p.pickup_item_count.encode(out)?;
                    }
                    Ok(())
                })?;
            }
            EntitiesDestroyS2c::ID => {
                let p = frame.decode::<EntitiesDestroyS2c<'_>>()?;
                for id in p.entity_ids.iter() {
                    self.visible.remove(&id.0);
                    // 1.17 alone removes entities one at a time.
                    if table.protocol == V1_17 {
                        table.write(encoder, Out::Destroy, |out| id.encode(out))?;
                    }
                }
                if table.protocol != V1_17 {
                    copy(table, encoder, Out::Destroy, frame)?;
                }
            }
            EntityDamageS2c::ID => {
                let p = frame.decode::<EntityDamageS2c>()?;
                if table.protocol < V1_19_4 {
                    return table.write(encoder, Out::Status, |out| {
                        p.entity_id.0.encode(&mut *out)?;
                        2u8.encode(out) // Hurt.
                    });
                }
                table.write(encoder, Out::Damage, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(table.player_attack).encode(&mut *out)?;
                    p.source_cause_id.encode(&mut *out)?;
                    p.source_direct_id.encode(&mut *out)?;
                    p.source_pos.encode(out)
                })?;
            }
            // Says from where the own player was hit, to tilt the view.
            DamageTiltS2c::ID if table.protocol >= V1_19_4 => {
                copy(table, encoder, Out::HurtAnimation, frame)?
            }
            EntityAttributesS2c::ID => {
                let p = frame.decode::<EntityAttributesS2c<'_>>()?;
                self.remember(&p);
                attributes(table, &p, encoder)?
            }
            PlayerListS2c::ID => self.list(frame.decode::<PlayerListS2c<'_>>()?, encoder)?,
            PlayerRemoveS2c::ID => {
                let p = frame.decode::<PlayerRemoveS2c<'_>>()?;
                for uuid in p.uuids.iter() {
                    self.listings.remove(uuid);
                }
                if table.protocol >= V1_19_3 {
                    return copy(table, encoder, Out::PlayerRemove, frame);
                }
                remove_entries(table, &p.uuids, encoder)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Starts the wait anew, so that no earlier removal cuts it short.
    fn hide_later(&mut self, uuid: Uuid) {
        self.hiding.retain(|(_, waiting)| *waiting != uuid);
        self.hiding.push((Instant::now() + self.skin_time, uuid));
    }

    /// Takes hidden entries off the list once their skins had time to load.
    pub fn flush(&mut self, encoder: &mut PacketEncoder) -> Result<()> {
        if self.hiding.is_empty() {
            return Ok(());
        }
        let now = Instant::now();
        let (due, waiting) = std::mem::take(&mut self.hiding)
            .into_iter()
            .partition::<Vec<_>, _>(|(when, _)| *when <= now);
        self.hiding = waiting;
        let uuids: Vec<_> = due
            .into_iter()
            .map(|(_, uuid)| uuid)
            .filter(|uuid| self.listings.get(uuid).is_some_and(|entry| !entry.listed))
            .collect();
        if uuids.is_empty() {
            return Ok(());
        }
        remove_entries(self.table, &uuids, encoder)
    }

    fn player(&mut self, p: PlayerSpawnS2c, encoder: &mut PacketEncoder) -> Result<()> {
        let table = self.table;
        let entity = Entity::new(EntityKind::PLAYER, p.position, p.yaw, p.pitch);
        self.visible.insert(p.entity_id.0, entity);
        let uuid = p.player_uuid;
        if let Some(listing) = self.listings.get(&uuid).filter(|listing| !listing.listed) {
            add_entry(table, uuid, listing, encoder)?;
            self.hide_later(uuid);
        }
        if table.protocol >= V1_20_2 {
            let entity = EntitySpawnS2c {
                entity_id: p.entity_id,
                object_uuid: p.player_uuid,
                kind: VarInt(0),
                position: p.position,
                pitch: p.pitch,
                yaw: p.yaw,
                head_yaw: p.yaw,
                data: VarInt(0),
                velocity: Velocity([0; 3]),
            };
            return spawn_object(table, 0, entity, encoder);
        }
        table.write(encoder, Out::SpawnPlayer, |out| {
            p.entity_id.encode(&mut *out)?;
            p.player_uuid.encode(&mut *out)?;
            position(table, p.position, out)?;
            p.yaw.encode(&mut *out)?;
            p.pitch.encode(&mut *out)?;
            if table.protocol == V1_8 {
                0i16.encode(&mut *out)?; // Nothing in the hand yet.
                OLD_METADATA.encode(out)?;
            } else if table.protocol < V1_15 {
                255u8.encode(out)?; // The metadata follows in its own packet.
            }
            Ok(())
        })
    }

    fn spawn(&mut self, mut p: EntitySpawnS2c, encoder: &mut PacketEncoder) -> Result<()> {
        let table = self.table;
        let protocol = table.protocol;
        let kind = EntityKind::new(p.kind.0);
        let Some(index) = KINDS.iter().position(|(known, _)| *known == kind) else {
            return Ok(());
        };
        if kind == EntityKind::FALLING_BLOCK {
            let block = u16::try_from(p.data.0).ok().and_then(BlockState::from_raw);
            let state = table.state(block.unwrap_or(BlockState::SAND));
            p.data = VarInt(if protocol < V1_13 {
                state >> 4 | (state & 15) << 12
            } else {
                state
            });
        }
        self.visible
            .insert(p.entity_id.0, Entity::new(kind, p.position, p.yaw, p.pitch));
        // Lightning was not an entity of its own until 1.16.
        if kind == EntityKind::LIGHTNING && protocol < V1_16 {
            table.write(encoder, Out::SpawnGlobal, |out| {
                p.entity_id.encode(&mut *out)?;
                1u8.encode(&mut *out)?;
                position(table, p.position, out)
            })?;
            return super::fx::thunder(table, p.position, encoder);
        }
        // From 1.17 on the client makes the thunder itself.
        if kind == EntityKind::LIGHTNING && protocol < V1_17 {
            super::fx::thunder(table, p.position, encoder)?;
        }
        let living = [
            EntityKind::VILLAGER,
            EntityKind::IRON_GOLEM,
            EntityKind::SILVERFISH,
            EntityKind::ENDER_DRAGON,
        ]
        .contains(&kind)
            // Before 1.14 an armor stand came as an object, and until 1.19 then as a mob.
            || (kind == EntityKind::ARMOR_STAND && protocol >= V1_14);
        if living && protocol < V1_19 {
            return spawn_mob(table, index, p, encoder);
        }
        spawn_object(table, index, p, encoder)
    }

    fn moved(
        &mut self,
        id: VarInt,
        delta: [i16; 3],
        look: Option<(ByteAngle, ByteAngle)>,
        ground: bool,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        let Some(entity) = self.visible.get_mut(&id.0) else {
            return Ok(());
        };
        entity.position += DVec3::from_array(delta.map(f64::from)) / 4096.0;
        if let Some(look) = look {
            (entity.yaw, entity.pitch) = look;
        }
        teleport(self.table, id, entity, ground, encoder)
    }

    fn list(&mut self, p: PlayerListS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
        let table = self.table;
        // Later releases can hide an entry themselves.
        if table.protocol >= V1_19_3 {
            return player_list(table, p, encoder);
        }
        let actions = p.actions;
        let mut shown = Vec::new();
        for entry in p.entries.iter() {
            let uuid = entry.player_uuid;
            if actions.add_player() {
                let listing = Listing {
                    username: entry.username.to_owned(),
                    properties: entry.properties.to_vec(),
                    game_mode: entry.game_mode,
                    ping: entry.ping,
                    display_name: entry.display_name.as_deref().cloned(),
                    listed: entry.listed || !actions.update_listed(),
                };
                if listing.listed {
                    shown.push(entry.clone());
                }
                self.listings.insert(uuid, listing);
                continue;
            }
            let Some(listing) = self.listings.get_mut(&uuid) else {
                shown.push(entry.clone());
                continue;
            };
            if actions.update_game_mode() {
                listing.game_mode = entry.game_mode;
            }
            if actions.update_latency() {
                listing.ping = entry.ping;
            }
            if actions.update_display_name() {
                listing.display_name = entry.display_name.as_deref().cloned();
            }
            let was = listing.listed;
            if actions.update_listed() {
                listing.listed = entry.listed;
            }
            match (was, listing.listed) {
                (true, true) => shown.push(entry.clone()),
                (false, true) => add_entry(table, uuid, listing, encoder)?,
                (true, false) => self.hide_later(uuid),
                (false, false) => {}
            }
        }
        if shown.is_empty() {
            return Ok(());
        }
        let p = PlayerListS2c {
            actions,
            entries: shown.into(),
        };
        old_player_list(table, p, encoder)
    }
}

impl Entity {
    fn new(kind: EntityKind, position: DVec3, yaw: ByteAngle, pitch: ByteAngle) -> Self {
        Self {
            kind,
            position,
            yaw,
            pitch,
            flags: 0,
            blocking: false,
        }
    }
}

fn copy(
    table: &Table,
    encoder: &mut PacketEncoder,
    packet: Out,
    frame: &PacketFrame,
) -> Result<()> {
    table.write(encoder, packet, |out| {
        out.extend_from_slice(&frame.body);
        Ok(())
    })
}

/// 1.8 counts positions in 32nds of a block.
fn position(table: &Table, position: DVec3, out: &mut Vec<u8>) -> Result<()> {
    if table.protocol >= V1_9 {
        return position.encode(out);
    }
    for component in position.to_array() {
        ((component * 32.0).floor() as i32).encode(&mut *out)?;
    }
    Ok(())
}

fn teleport(
    table: &Table,
    id: VarInt,
    entity: &Entity,
    ground: bool,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    table.write(encoder, Out::Teleport, |out| {
        id.encode(&mut *out)?;
        position(table, entity.position, out)?;
        entity.yaw.encode(&mut *out)?;
        entity.pitch.encode(&mut *out)?;
        ground.encode(out)
    })
}

fn spawn_mob(
    table: &Table,
    index: usize,
    p: EntitySpawnS2c,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let protocol = table.protocol;
    table.write(encoder, Out::SpawnMob, |out| {
        p.entity_id.encode(&mut *out)?;
        if protocol >= V1_9 {
            p.object_uuid.encode(&mut *out)?;
        }
        if protocol < V1_11 {
            KINDS[index].1.encode(&mut *out)?;
        } else if protocol < V1_13 {
            VarInt(KINDS[index].1.into()).encode(&mut *out)?;
        } else {
            VarInt(table.entities[index]).encode(&mut *out)?;
        }
        position(table, p.position, out)?;
        p.yaw.encode(&mut *out)?;
        p.pitch.encode(&mut *out)?;
        p.head_yaw.encode(&mut *out)?;
        p.velocity.encode(&mut *out)?;
        if protocol == V1_8 {
            OLD_METADATA.encode(out)?;
        } else if protocol < V1_15 {
            255u8.encode(out)?; // The metadata follows in its own packet.
        }
        Ok(())
    })
}

/// Everything that is not a mob, and from 1.19 everything.
fn spawn_object(
    table: &Table,
    index: usize,
    p: EntitySpawnS2c,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let protocol = table.protocol;
    let moving = p.velocity.0 != [0; 3];
    let item = KINDS[index].0 == EntityKind::ITEM;
    table.write(encoder, Out::SpawnEntity, |out| {
        p.entity_id.encode(&mut *out)?;
        if protocol >= V1_9 {
            p.object_uuid.encode(&mut *out)?;
        }
        if protocol < V1_14 {
            KINDS[index].1.encode(&mut *out)?;
        } else {
            VarInt(table.entities[index]).encode(&mut *out)?;
        }
        position(table, p.position, out)?;
        if protocol >= V1_21_9 {
            velocity(p.velocity, out)?;
        }
        p.pitch.encode(&mut *out)?;
        p.yaw.encode(&mut *out)?;
        if protocol >= V1_19 {
            p.head_yaw.encode(&mut *out)?;
            p.data.encode(&mut *out)?;
        } else {
            // Objects before 1.19 carry their velocity when this is not zero.
            // An item that is told none hops off in a random direction.
            let told = moving || protocol >= V1_9 || item;
            let data = if p.data.0 == 0 && told { 1 } else { p.data.0 };
            data.encode(&mut *out)?;
            if protocol == V1_8 && data == 0 {
                return Ok(());
            }
        }
        if protocol < V1_21_9 {
            p.velocity.encode(out)?;
        }
        Ok(())
    })?;
    // From 1.14 on clients leave the velocity above unread for some kinds, so
    // the vanilla server repeats it.
    if (V1_14..V1_21_9).contains(&protocol) && (item || moving) {
        table.write(encoder, Out::Velocity, |out| {
            p.entity_id.encode(&mut *out)?;
            p.velocity.encode(out)
        })?;
    }
    Ok(())
}

fn equipment(
    table: &Table,
    p: EntityEquipmentUpdateS2c,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    if table.protocol < V1_16 {
        for entry in &p.equipment {
            let slot = match (table.protocol, entry.slot) {
                (V1_8, 0) => 0,
                // 1.8 has no offhand, so the armor follows the hand.
                (V1_8, 1) => continue,
                (V1_8, slot) => i16::from(slot) - 1,
                (_, slot) => slot.into(),
            };
            table.write(encoder, Out::Equipment, |out| {
                p.entity_id.encode(&mut *out)?;
                if table.protocol == V1_8 {
                    slot.encode(&mut *out)?;
                } else {
                    VarInt(slot.into()).encode(&mut *out)?;
                }
                items::stack(table, &entry.item, out)
            })?;
        }
        return Ok(());
    }
    table.write(encoder, Out::Equipment, |out| {
        p.entity_id.encode(&mut *out)?;
        for (index, entry) in p.equipment.iter().enumerate() {
            let more = index + 1 < p.equipment.len();
            (entry.slot as u8 | u8::from(more) << 7).encode(&mut *out)?;
            items::stack(table, &entry.item, out)?;
        }
        Ok(())
    })
}

/// The attributes Rustbed changes, with their names until 1.15 and in the order
/// of `Table::attributes`.
const ATTRIBUTES: [(&str, &str); 5] = [
    ("attack_speed", "attackSpeed"),
    ("movement_speed", "movementSpeed"),
    ("max_health", "maxHealth"),
    ("armor", "armor"),
    ("mining_efficiency", ""), // Since 1.21.
];

/// Tells a client from 1.21 on how much faster its tool digs. Before that,
/// clients work it out from the item.
pub(super) fn mining(table: &Table, value: f64, encoder: &mut PacketEncoder) -> Result<()> {
    if table.protocol < V1_21 {
        return Ok(());
    }
    let packet = EntityAttributesS2c {
        entity_id: VarInt(own(table)),
        properties: vec![AttributeProperty {
            key: ident!("mining_efficiency").into(),
            value,
            modifiers: Vec::new(),
        }],
    };
    attributes(table, &packet, encoder)
}

fn attributes(
    table: &Table,
    p: &EntityAttributesS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let protocol = table.protocol;
    let known: Vec<_> = p
        .properties
        .iter()
        .filter_map(|property| {
            let name = property.key.as_str().rsplit(['.', ':']).next()?;
            let index = ATTRIBUTES.iter().position(|(known, _)| *known == name)?;
            // 1.8 has no attack speed, and adds up its armor by itself.
            let fits = protocol >= V1_9 || matches!(name, "movement_speed" | "max_health");
            fits.then_some((index, property))
        })
        .collect();
    if known.is_empty() {
        return Ok(());
    }
    table.write(encoder, Out::Attributes, |out| {
        p.entity_id.encode(&mut *out)?;
        if protocol < V1_17 {
            (known.len() as i32).encode(&mut *out)?;
        } else {
            VarInt(known.len() as i32).encode(&mut *out)?;
        }
        for (index, property) in &known {
            let (name, old) = ATTRIBUTES[*index];
            if protocol < V1_16 {
                format!("generic.{old}").encode(&mut *out)?;
            } else if protocol < V1_20_5 {
                format!("minecraft:generic.{name}").encode(&mut *out)?;
            } else {
                VarInt(table.attributes[*index]).encode(&mut *out)?;
            }
            property.value.encode(&mut *out)?;
            VarInt(property.modifiers.len() as i32).encode(&mut *out)?;
            for modifier in &property.modifiers {
                // Modifiers got names instead of UUIDs in 1.21.
                if protocol >= V1_21 {
                    format!("rustbed:{}", modifier.uuid).encode(&mut *out)?;
                } else {
                    modifier.uuid.encode(&mut *out)?;
                }
                modifier.amount.encode(&mut *out)?;
                modifier.operation.encode(&mut *out)?;
            }
        }
        Ok(())
    })
}

pub(super) fn velocity(velocity: Velocity, out: &mut Vec<u8>) -> Result<()> {
    let components = velocity.0.map(|component| f64::from(component) / 8000.0);
    let magnitude = components
        .iter()
        .fold(0.0f64, |max, value| max.max(value.abs()));
    if magnitude == 0.0 {
        return 0u8.encode(out);
    }
    let scale = magnitude.ceil() as u64;
    let extended = scale > 3;
    let mut packed = (scale & 3) | (u64::from(extended) << 2);
    for (index, component) in components.into_iter().enumerate() {
        let scaled = ((component / scale as f64 + 1.0) * 16383.0).round() as u64;
        packed |= scaled << (3 + index * 15);
    }
    out.extend_from_slice(&(packed as u16).to_le_bytes());
    ((packed >> 16) as u32).encode(&mut *out)?;
    if extended {
        VarInt((scale >> 2) as i32).encode(out)?;
    }
    Ok(())
}

pub(super) fn skip_lp_vector(data: &mut &[u8]) -> Result<()> {
    let first = u8::decode(data)?;
    if first == 0 {
        return Ok(());
    }
    u8::decode(data)?;
    u32::decode(data)?;
    if first & 4 != 0 {
        VarInt::decode(data)?;
    }
    Ok(())
}

fn animation(table: &Table, p: EntityAnimationS2c, encoder: &mut PacketEncoder) -> Result<()> {
    let protocol = table.protocol;
    if protocol < V26_3 {
        // 1.8 has one arm to swing, and uses the number of the other for eating.
        let animation = match p.animation {
            3 if protocol == V1_8 => 0,
            other => other,
        };
        return table.write(encoder, Out::Animation, |out| {
            p.entity_id.encode(&mut *out)?;
            animation.encode(out)
        });
    }
    let action = match p.animation {
        0 | 3 => {
            return table.write(encoder, Out::Swing, |out| {
                p.entity_id.encode(&mut *out)?;
                VarInt(i32::from(p.animation == 3)).encode(&mut *out)?;
                VarInt(1).encode(&mut *out)?; // The usual "whack" swing.
                VarInt(6).encode(out) // Ticks.
            });
        }
        2 => 0u8, // Wake up.
        4 => 1,   // Critical hit.
        5 => 2,   // Enchanted critical hit.
        _ => return Ok(()),
    };
    table.write(encoder, Out::Animation, |out| {
        p.entity_id.encode(&mut *out)?;
        action.encode(out)
    })
}

/// The numbers a release gives to the metadata fields and types in use.
struct Fields {
    /// Index of the first field that belongs to a living entity or an item.
    base: u8,
    /// Index of the first field after those of a living entity.
    after_living: u8,
    skin: u8,
    absorption: u8,
    arm: u8,
    arm_type: i32,
    float: i32,
    name: i32,
    slot: i32,
    boolean: i32,
    pose: i32,
}

impl Fields {
    fn new(table: &Table) -> Self {
        let protocol = table.protocol;
        // Gravity took a field in 1.10, the pose in 1.14, and freezing in 1.17.
        // Living entities gained one for beds in 1.14 and bee stings in 1.15.
        let (base, after_living) = match protocol {
            ..V1_10 => (5, 10),
            V1_10..V1_14 => (6, 11),
            V1_14..V1_15 => (7, 13),
            V1_15..V1_17 => (7, 14),
            _ => (8, 15),
        };
        let skin = if protocol < V1_21_9 {
            after_living + 2
        } else {
            16
        };
        let (float, name, slot, boolean) = match protocol {
            ..V1_13 => (2, 4, 5, 6),
            V1_13..V1_19_3 => (2, 5, 6, 7),
            _ => (3, 6, 7, 8),
        };
        Self {
            base,
            after_living,
            skin,
            absorption: if protocol < V1_21_9 { after_living } else { 17 },
            arm: if protocol < V1_21_9 { skin + 1 } else { 15 },
            arm_type: match protocol {
                ..V1_21_11 => 0,
                V1_21_11 => 38,
                _ => 42,
            },
            float,
            name,
            slot,
            boolean,
            pose: match protocol {
                ..V1_19_3 => 18,
                V1_19_3 => 19,
                V1_19_4..V1_20_5 => 20,
                V1_20_5..V1_21_9 => 21,
                _ => 20,
            },
        }
    }
}

/// One translated field: the release's index and type, and the value.
struct Field {
    index: u8,
    kind: i32,
    value: Vec<u8>,
}

/// Translates the metadata Rustbed relies on and leaves out the rest, since
/// field numbers and types differ between releases.
fn metadata(
    table: &Table,
    entity: &mut Entity,
    p: EntityTrackerUpdateS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let old = table.protocol < V1_9;
    let fields = Fields::new(table);
    let mut source = p.tracked_values.0;
    let mut translated = Vec::new();
    let mut update_flags = false;
    while !source.is_empty() {
        let index = u8::decode(&mut source)?;
        if index == 255 {
            break;
        }
        let kind = VarInt::decode(&mut source)?.0;
        // 1.8 keeps blocking among the flags of everyone.
        if old && kind == 0 && (index == 0 || (index == 8 && entity.kind == EntityKind::PLAYER)) {
            let value = u8::decode(&mut source)?;
            if index == 0 {
                entity.flags = value & 0x2b;
            } else {
                entity.blocking = value & 1 != 0;
            }
            update_flags = true;
            continue;
        }
        let field = if old {
            old_field(entity.kind, index, kind, &mut source)?
        } else {
            field(table, &fields, entity.kind, index, kind, &mut source)?
        };
        match field {
            Read::Field(field) => translated.push(field),
            Read::Skipped => {}
            Read::Unknown => break,
        }
    }
    if update_flags {
        translated.push(Field {
            index: 0,
            kind: 0,
            value: vec![entity.flags | if entity.blocking { 0x10 } else { 0 }],
        });
    }
    if translated.is_empty() {
        return Ok(());
    }
    table.write(encoder, Out::Metadata, |out| {
        p.entity_id.encode(&mut *out)?;
        for field in &translated {
            if old {
                // The type and the index share one byte.
                ((field.kind as u8) << 5 | field.index).encode(&mut *out)?;
            } else {
                field.index.encode(&mut *out)?;
                VarInt(field.kind).encode(&mut *out)?;
            }
            out.extend_from_slice(&field.value);
        }
        (if old { 127u8 } else { 255 }).encode(out)
    })
}

enum Read {
    Field(Field),
    Skipped,
    /// A type of unknown size, after which nothing more can be read.
    Unknown,
}

fn is_living(kind: EntityKind) -> bool {
    [
        EntityKind::PLAYER,
        EntityKind::VILLAGER,
        EntityKind::ARMOR_STAND,
        EntityKind::IRON_GOLEM,
        EntityKind::SILVERFISH,
        EntityKind::ENDER_DRAGON,
    ]
    .contains(&kind)
}

/// Kinds whose first field of their own is the item they look like.
fn shows_item(kind: EntityKind) -> bool {
    [
        EntityKind::ITEM,
        EntityKind::FIREBALL,
        EntityKind::SMALL_FIREBALL,
        EntityKind::EGG,
        EntityKind::SNOWBALL,
        EntityKind::ENDER_PEARL,
        EntityKind::FIREWORK_ROCKET,
    ]
    .contains(&kind)
}

/// Reads one 1.20.1 value and places it where a release from 1.9 has it.
fn field(
    table: &Table,
    fields: &Fields,
    entity: EntityKind,
    index: u8,
    kind: i32,
    source: &mut &[u8],
) -> Result<Read> {
    let protocol = table.protocol;
    let living = is_living(entity);
    let player = entity == EntityKind::PLAYER;
    let mut value = Vec::new();
    let place = match kind {
        0 => {
            u8::decode(source)?.encode(&mut value)?;
            match index {
                0 => Some((0, 0)),
                8 if living => Some((fields.base, 0)),
                8 if entity == EntityKind::ARROW => Some((fields.base, 0)),
                15 if entity == EntityKind::ARMOR_STAND => Some((fields.after_living, 0)),
                17 if player => Some((fields.skin, 0)),
                18 if player => Some((fields.arm, fields.arm_type)),
                _ => None,
            }
        }
        1 => {
            VarInt::decode(source)?.encode(&mut value)?;
            match index {
                // Since 1.20.5 effects show as a list of particles instead.
                10 if living && protocol < V1_20_5 => Some((fields.base + 2, 1)),
                8 if entity == EntityKind::TNT => Some((fields.base, 1)),
                16 if entity == EntityKind::ENDER_DRAGON => Some((fields.after_living + 1, 1)),
                _ => None,
            }
        }
        3 => {
            f32::decode(source)?.encode(&mut value)?;
            match index {
                9 if living => Some((fields.base + 1, fields.float)),
                15 if player => Some((fields.absorption, fields.float)),
                _ => None,
            }
        }
        6 => {
            let content = Option::<Text>::decode(source)?;
            if protocol < V1_13 {
                let plain = content.map(|name| name.to_legacy_lossy());
                plain.unwrap_or_default().encode(&mut value)?;
                // A plain string until names became components.
                (index == 2).then_some((2, 3))
            } else {
                content.is_some().encode(&mut value)?;
                if let Some(content) = content {
                    table.text(&content, &mut value)?;
                }
                (index == 2).then_some((2, fields.name))
            }
        }
        7 => {
            items::stack(table, &ItemStack::decode(source)?, &mut value)?;
            let shown = shows_item(entity)
                && (entity == EntityKind::ITEM
                    || protocol >= V1_14
                    || entity == EntityKind::FIREWORK_ROCKET);
            (index == 8 && shown).then_some((fields.base, fields.slot))
        }
        8 => {
            bool::decode(source)?.encode(&mut value)?;
            match index {
                3 | 4 => Some((index, fields.boolean)),
                5 if protocol >= V1_10 => Some((index, fields.boolean)),
                11 if living => Some((fields.base + 3, fields.boolean)),
                _ => None,
            }
        }
        20 => {
            VarInt::decode(source)?.encode(&mut value)?;
            (index == 6 && protocol >= V1_14).then_some((6, fields.pose))
        }
        _ => {
            return Ok(if skip(kind, source)? {
                Read::Skipped
            } else {
                Read::Unknown
            })
        }
    };
    Ok(place.map_or(Read::Skipped, |(index, kind)| {
        Read::Field(Field { index, kind, value })
    }))
}

/// Reads one 1.20.1 value and places it where 1.8 has it. Its types are byte 0,
/// int 2, float 3, string 4 and stack 5.
fn old_field(entity: EntityKind, index: u8, kind: i32, source: &mut &[u8]) -> Result<Read> {
    let living = is_living(entity);
    let mut value = Vec::new();
    let place = match kind {
        0 => {
            u8::decode(source)?.encode(&mut value)?;
            match index {
                8 if entity == EntityKind::ARROW => Some((16, 0)),
                15 if entity == EntityKind::ARMOR_STAND => Some((10, 0)),
                17 if entity == EntityKind::PLAYER => Some((10, 0)),
                _ => None,
            }
        }
        1 => {
            let number = VarInt::decode(source)?.0;
            number.encode(&mut value)?;
            (index == 10 && living).then_some((7, 2))
        }
        3 => {
            f32::decode(source)?.encode(&mut value)?;
            match index {
                9 if living => Some((6, 3)),
                15 if entity == EntityKind::PLAYER => Some((17, 3)),
                _ => None,
            }
        }
        6 => {
            let name = Option::<Text>::decode(source)?;
            let name = name.map(|name| name.to_legacy_lossy());
            name.unwrap_or_default().encode(&mut value)?;
            (index == 2 && entity != EntityKind::PLAYER).then_some((2, 4))
        }
        7 => {
            let stack = ItemStack::decode(source)?;
            items::stack(&OLDEST, &stack, &mut value)?;
            match entity {
                EntityKind::ITEM => (index == 8).then_some((10, 5)),
                EntityKind::FIREWORK_ROCKET => (index == 8).then_some((8, 5)),
                _ => None,
            }
        }
        8 => {
            u8::from(bool::decode(source)?).encode(&mut value)?;
            match index {
                3 | 4 => Some((index, 0)),
                11 if living => Some((8, 0)),
                _ => None,
            }
        }
        _ => {
            return Ok(if skip(kind, source)? {
                Read::Skipped
            } else {
                Read::Unknown
            })
        }
    };
    Ok(place.map_or(Read::Skipped, |(index, kind)| {
        Read::Field(Field { index, kind, value })
    }))
}

fn remove_entries(table: &Table, uuids: &[Uuid], encoder: &mut PacketEncoder) -> Result<()> {
    table.write(encoder, Out::PlayerInfo, |out| {
        VarInt(4).encode(&mut *out)?;
        uuids.encode(out)
    })
}

fn add_entry(
    table: &Table,
    uuid: Uuid,
    listing: &Listing,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let entry = player_list_s2c::PlayerListEntry {
        player_uuid: uuid,
        username: &listing.username,
        properties: listing.properties.as_slice().into(),
        chat_data: None,
        listed: true,
        ping: listing.ping,
        game_mode: listing.game_mode,
        display_name: listing
            .display_name
            .as_ref()
            .map(std::borrow::Cow::Borrowed),
    };
    let actions = player_list_s2c::PlayerListActions::new().with_add_player(true);
    let packet = PlayerListS2c {
        actions,
        entries: vec![entry].into(),
    };
    old_player_list(table, packet, encoder)
}

/// Writes the player list as it was until 1.19.2. The last two of those
/// releases also expect a chat key, which Rustbed never sends.
fn old_player_list(
    table: &Table,
    packet: PlayerListS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let actions = packet.actions;
    for (enabled, action) in [
        (actions.add_player(), 0),
        (!actions.add_player() && actions.update_game_mode(), 1),
        (!actions.add_player() && actions.update_latency(), 2),
        (!actions.add_player() && actions.update_display_name(), 3),
    ] {
        if !enabled {
            continue;
        }
        table.write(encoder, Out::PlayerInfo, |out| {
            VarInt(action).encode(&mut *out)?;
            VarInt(packet.entries.len() as i32).encode(&mut *out)?;
            for entry in packet.entries.iter() {
                entry.player_uuid.encode(&mut *out)?;
                let name = |out: &mut Vec<u8>| {
                    entry.display_name.is_some().encode(&mut *out)?;
                    match &entry.display_name {
                        Some(name) => table.text(name, out),
                        None => Ok(()),
                    }
                };
                match action {
                    0 => {
                        entry.username.encode(&mut *out)?;
                        entry.properties.encode(&mut *out)?;
                        VarInt(entry.game_mode as i32).encode(&mut *out)?;
                        VarInt(entry.ping).encode(&mut *out)?;
                        name(out)?;
                        if table.protocol >= V1_19 {
                            false.encode(&mut *out)?;
                        }
                    }
                    1 => VarInt(entry.game_mode as i32).encode(&mut *out)?,
                    2 => VarInt(entry.ping).encode(&mut *out)?,
                    _ => name(out)?,
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn player_list(table: &Table, p: PlayerListS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    table.write(encoder, Out::PlayerInfo, |out| {
        let flags = [
            p.actions.add_player(),
            p.actions.initialize_chat(),
            p.actions.update_game_mode(),
            p.actions.update_listed(),
            p.actions.update_latency(),
            p.actions.update_display_name(),
        ]
        .into_iter()
        .enumerate()
        .fold(0u8, |flags, (bit, enabled)| {
            flags | (u8::from(enabled) << bit)
        });
        flags.encode(&mut *out)?;
        VarInt(p.entries.len() as i32).encode(&mut *out)?;
        for player in p.entries.iter() {
            player.player_uuid.encode(&mut *out)?;
            if p.actions.add_player() {
                player.username.encode(&mut *out)?;
                player.properties.encode(&mut *out)?;
            }
            if p.actions.initialize_chat() {
                player.chat_data.encode(&mut *out)?;
            }
            if p.actions.update_game_mode() {
                VarInt(player.game_mode as i32).encode(&mut *out)?;
            }
            if p.actions.update_listed() {
                player.listed.encode(&mut *out)?;
            }
            if p.actions.update_latency() {
                VarInt(player.ping).encode(&mut *out)?;
            }
            if p.actions.update_display_name() {
                player.display_name.is_some().encode(&mut *out)?;
                if let Some(value) = &player.display_name {
                    table.text(value, out)?;
                }
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use valence::protocol::{PacketDecoder, RawBytes};

    fn translated(kind: EntityKind, fields: &[u8]) -> Option<Vec<u8>> {
        let mut encoder = PacketEncoder::new();
        let packet = EntityTrackerUpdateS2c {
            entity_id: VarInt(7),
            tracked_values: RawBytes(fields),
        };
        let table = Table::newest();
        let mut entity = Entity::new(kind, DVec3::ZERO, ByteAngle(0), ByteAngle(0));
        metadata(table, &mut entity, packet, &mut encoder).unwrap();
        let mut decoder = PacketDecoder::new();
        decoder.queue_bytes(encoder.take());
        let frame = decoder.try_next_packet().unwrap()?;
        assert_eq!(frame.id, table.clientbound(Out::Metadata).unwrap());
        Some(frame.body.to_vec())
    }

    #[test]
    fn player_metadata_moves_to_its_new_fields() {
        // Skin parts, absorption, main hand and the sneaking pose.
        let old = [17, 0, 0x7f, 15, 3, 0, 0, 0, 0, 18, 0, 1, 6, 20, 5, 255];
        assert_eq!(
            translated(EntityKind::PLAYER, &old).unwrap(),
            [7, 16, 0, 0x7f, 17, 3, 0, 0, 0, 0, 15, 42, 1, 6, 20, 5, 255]
        );
    }

    #[test]
    fn fields_after_an_unsupported_one_are_kept() {
        let old = [18, 18, 2, 0, 1, 3, 8, 1, 255];
        assert_eq!(
            translated(EntityKind::VILLAGER, &old).unwrap(),
            [7, 3, 8, 1, 255]
        );
        assert!(translated(EntityKind::ITEM, &[8, 0, 1, 255]).is_none());
    }

    #[test]
    fn sneaking_shows_on_1_8_when_the_pose_comes_first() {
        let mut entity = Entity::new(EntityKind::PLAYER, DVec3::ZERO, ByteAngle(0), ByteAngle(0));
        let mut encoder = PacketEncoder::new();
        let packet = EntityTrackerUpdateS2c {
            entity_id: VarInt(7),
            tracked_values: RawBytes(&[6, 20, 5, 0, 0, 2, 255]),
        };
        metadata(&OLDEST, &mut entity, packet, &mut encoder).unwrap();
        let mut decoder = PacketDecoder::new();
        decoder.queue_bytes(encoder.take());
        let frame = decoder.try_next_packet().unwrap().unwrap();
        assert_eq!(frame.id, 0x1c);
        assert_eq!(&frame.body[..], [7, 0, 2, 127]);
    }

    #[test]
    fn a_hidden_player_is_listed_until_the_skin_has_loaded() {
        let table = Table::find(V1_9).unwrap();
        let mut entities = Entities::new(table);
        entities.skin_time = Duration::ZERO;
        let mut encoder = PacketEncoder::new();
        let uuid = Uuid::from_u128(9);
        let entry = player_list_s2c::PlayerListEntry {
            player_uuid: uuid,
            username: "Shop",
            ..Default::default()
        };
        let list = PlayerListS2c {
            actions: player_list_s2c::PlayerListActions::new()
                .with_add_player(true)
                .with_update_listed(true),
            entries: vec![entry].into(),
        };
        entities.list(list, &mut encoder).unwrap();
        assert!(encoder.take().is_empty());
        let spawn = PlayerSpawnS2c {
            entity_id: VarInt(5),
            player_uuid: uuid,
            position: DVec3::ZERO,
            yaw: ByteAngle(0),
            pitch: ByteAngle(0),
        };
        entities.player(spawn, &mut encoder).unwrap();
        entities.flush(&mut encoder).unwrap();
        let mut decoder = PacketDecoder::new();
        decoder.queue_bytes(encoder.take());
        let ids: Vec<_> = std::iter::from_fn(|| decoder.try_next_packet().unwrap())
            .map(|frame| frame.id)
            .collect();
        let list = table.clientbound(Out::PlayerInfo).unwrap();
        let spawned = table.clientbound(Out::SpawnPlayer).unwrap();
        assert_eq!(ids, [list, spawned, list]);
    }

    #[test]
    fn a_hidden_player_who_comes_back_gets_the_whole_wait_again() {
        let mut entities = Entities::new(Table::find(V1_9).unwrap());
        let mut encoder = PacketEncoder::new();
        let uuid = Uuid::from_u128(9);
        let entry = player_list_s2c::PlayerListEntry {
            player_uuid: uuid,
            username: "Shop",
            ..Default::default()
        };
        let list = PlayerListS2c {
            actions: player_list_s2c::PlayerListActions::new()
                .with_add_player(true)
                .with_update_listed(true),
            entries: vec![entry].into(),
        };
        entities.list(list, &mut encoder).unwrap();
        for _ in 0..2 {
            let spawn = PlayerSpawnS2c {
                entity_id: VarInt(5),
                player_uuid: uuid,
                position: DVec3::ZERO,
                yaw: ByteAngle(0),
                pitch: ByteAngle(0),
            };
            entities.player(spawn, &mut encoder).unwrap();
        }
        // An older removal would take the entry away before the skin loaded.
        assert_eq!(entities.hiding.len(), 1);
    }

    #[test]
    fn velocity_round_trips_through_its_packed_form() {
        let mut out = Vec::new();
        velocity(Velocity([0; 3]), &mut out).unwrap();
        assert_eq!(out, [0]);

        for sent in [[4000i16, -8000, 1], [32000, 0, -32000]] {
            out.clear();
            velocity(Velocity(sent), &mut out).unwrap();
            let low = u64::from(u16::from_le_bytes([out[0], out[1]]));
            let high = u64::from(u32::from_be_bytes([out[2], out[3], out[4], out[5]]));
            let packed = low | high << 16;
            let mut rest = &out[6..];
            let mut scale = packed & 3;
            if packed & 4 != 0 {
                scale |= (VarInt::decode(&mut rest).unwrap().0 as u64) << 2;
            }
            assert!(rest.is_empty());
            for (index, component) in sent.into_iter().enumerate() {
                let raw = (packed >> (3 + index * 15) & 0x7fff) as f64;
                let value = (raw * 2.0 / 32766.0 - 1.0) * scale as f64;
                assert!((value - f64::from(component) / 8000.0).abs() < 0.001);
            }
            let mut data = out.as_slice();
            skip_lp_vector(&mut data).unwrap();
            assert!(data.is_empty());
        }
    }
}
