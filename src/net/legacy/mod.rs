use std::collections::VecDeque;

use anyhow::{ensure, Result};
use valence::client::ReceivedPacket;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::client_settings_c2s::{
    ChatMode, DisplayedSkinParts, MainArm,
};
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::*;
use valence::protocol::{Bounded, Decode, Encode, Packet, PacketEncoder, VarInt};

pub(super) mod entities;
pub(super) mod sounds;
pub(super) mod world;

use super::versions::{shared, OLDEST};
use super::{received, write};

/// The most placements whose answers are awaited.
const PLACING: usize = 16;

pub(super) struct Play {
    /// Teleports that the client has not answered yet, oldest first. One that
    /// only turned the head has no position to answer with.
    teleports: VecDeque<(VarInt, Option<DVec3>)>,
    position: DVec3,
    sneaking: bool,
    sequence: i32,
    pub(super) shared: shared::Shared,
    /// Where the player lately tried to place blocks, oldest first. Fast clicks
    /// come before the answer to the ones before them.
    placing: VecDeque<BlockPos>,
}

impl Default for Play {
    fn default() -> Self {
        Self {
            teleports: VecDeque::new(),
            position: DVec3::ZERO,
            sneaking: false,
            sequence: 0,
            shared: shared::Shared::new(&OLDEST),
            placing: VecDeque::new(),
        }
    }
}

impl Play {
    pub fn serverbound(
        &mut self,
        frame: PacketFrame,
        encoder: &mut PacketEncoder,
    ) -> Result<Vec<ReceivedPacket>> {
        let mut body = frame.body.as_ref();
        let mut packets = Vec::with_capacity(2);
        macro_rules! emit {
            ($packet:expr) => {
                packets.push(received(&$packet)?)
            };
        }
        match frame.id {
            0x00 => {
                let id = VarInt::decode(&mut body)?;
                if let Some(full_id) = self.shared.answered(id.0) {
                    emit!(KeepAliveC2s { id: full_id });
                }
            }
            0x01 => packets.push(shared::said(<Bounded<&str, 256>>::decode(&mut body)?.0)?),
            0x02 => {
                let entity_id = VarInt::decode(&mut body)?;
                let interact = match VarInt::decode(&mut body)?.0 {
                    0 => EntityInteraction::Interact(Hand::Main),
                    1 => EntityInteraction::Attack,
                    2 => EntityInteraction::InteractAt {
                        target: Vec3::decode(&mut body)?,
                        hand: Hand::Main,
                    },
                    _ => return Ok(packets),
                };
                emit!(PlayerInteractEntityC2s {
                    entity_id,
                    interact,
                    sneaking: self.sneaking
                });
            }
            0x03 => emit!(OnGroundOnlyC2s {
                on_ground: bool::decode(&mut body)?
            }),
            0x04 => {
                let position = DVec3::decode(&mut body)?;
                let on_ground = bool::decode(&mut body)?;
                self.moving(position, false, &mut packets)?;
                emit!(PositionAndOnGroundC2s {
                    position,
                    on_ground
                });
            }
            0x05 => emit!(LookAndOnGroundC2s {
                yaw: f32::decode(&mut body)?,
                pitch: f32::decode(&mut body)?,
                on_ground: bool::decode(&mut body)?,
            }),
            0x06 => {
                let position = DVec3::decode(&mut body)?;
                let yaw = f32::decode(&mut body)?;
                let pitch = f32::decode(&mut body)?;
                let on_ground = bool::decode(&mut body)?;
                self.moving(position, true, &mut packets)?;
                emit!(FullC2s {
                    position,
                    yaw,
                    pitch,
                    on_ground
                });
            }
            0x07 => {
                let action = match VarInt::decode(&mut body)?.0 {
                    0 => PlayerAction::StartDestroyBlock,
                    1 => PlayerAction::AbortDestroyBlock,
                    2 => PlayerAction::StopDestroyBlock,
                    3 => PlayerAction::DropAllItems,
                    4 => PlayerAction::DropItem,
                    5 => PlayerAction::ReleaseUseItem,
                    _ => return Ok(packets),
                };
                let position = world::read_position(&mut body)?;
                let direction = match u8::decode(&mut body)? {
                    0 => Direction::Down,
                    1 => Direction::Up,
                    2 => Direction::North,
                    3 => Direction::South,
                    4 => Direction::West,
                    5 => Direction::East,
                    _ => Direction::Down,
                };
                emit!(PlayerActionC2s {
                    action,
                    position,
                    direction,
                    sequence: self.next_sequence()
                });
            }
            0x08 => {
                let position = world::read_position(&mut body)?;
                let face = u8::decode(&mut body)?;
                if face == 255 {
                    emit!(PlayerInteractItemC2s {
                        hand: Hand::Main,
                        sequence: self.next_sequence()
                    });
                } else {
                    let face = match face {
                        0 => Direction::Down,
                        1 => Direction::Up,
                        2 => Direction::North,
                        3 => Direction::South,
                        4 => Direction::West,
                        5 => Direction::East,
                        _ => return Ok(packets),
                    };
                    // The old held stack is client-reported. Only the cursor coordinates
                    // are needed because Valence owns and validates the player's inventory.
                    ensure!(body.len() >= 5, "invalid block interaction");
                    let cursor = &body[body.len() - 3..];
                    let cursor_pos =
                        Vec3::new(cursor[0].into(), cursor[1].into(), cursor[2].into()) / 16.0;
                    let target = position.get_in_direction(face);
                    if !self.placing.contains(&target) {
                        self.placing.push_back(target);
                    }
                    if self.placing.len() > PLACING {
                        self.placing.pop_front();
                    }
                    emit!(PlayerInteractBlockC2s {
                        hand: Hand::Main,
                        position,
                        face,
                        cursor_pos,
                        head_inside_block: false,
                        sequence: self.next_sequence(),
                    });
                }
            }
            0x09 => emit!(UpdateSelectedSlotC2s {
                slot: u16::try_from(i16::decode(&mut body)?)?
            }),
            0x0a => emit!(HandSwingC2s { hand: Hand::Main }),
            0x0b => {
                let entity_id = VarInt::decode(&mut body)?;
                let action = match VarInt::decode(&mut body)?.0 {
                    0 => {
                        self.sneaking = true;
                        ClientCommand::StartSneaking
                    }
                    1 => {
                        self.sneaking = false;
                        ClientCommand::StopSneaking
                    }
                    3 => ClientCommand::StartSprinting,
                    4 => ClientCommand::StopSprinting,
                    _ => return Ok(packets),
                };
                emit!(ClientCommandC2s {
                    entity_id,
                    action,
                    jump_boost: VarInt::decode(&mut body)?
                });
            }
            0x0d => {
                let window_id = i8::decode(&mut body)?;
                self.shared.windows.left(window_id as u8, encoder)?;
                emit!(CloseHandledScreenC2s { window_id });
            }
            0x0e => {
                if let Some(packet) = self.shared.windows.click(&mut body, encoder)? {
                    emit!(packet);
                }
            }
            0x13 => packets.push(shared::flying(&mut body)?),
            0x14 => packets.push(shared::complete(<&str>::decode(&mut body)?)?),
            0x15 => {
                let locale = <Bounded<&str, 16>>::decode(&mut body)?.0;
                let view_distance = i8::decode(&mut body)?.clamp(2, crate::arena::MAX_VIEW) as u8;
                let chat_mode = match u8::decode(&mut body)? {
                    0 => ChatMode::Enabled,
                    1 => ChatMode::CommandsOnly,
                    _ => ChatMode::Hidden,
                };
                let chat_colors = bool::decode(&mut body)?;
                let displayed_skin_parts = DisplayedSkinParts::decode(&mut body)?;
                emit!(ClientSettingsC2s {
                    locale,
                    view_distance,
                    chat_mode,
                    chat_colors,
                    displayed_skin_parts,
                    main_arm: MainArm::Right,
                    enable_text_filtering: false,
                    allow_server_listings: true,
                });
            }
            0x18 => emit!(SpectatorTeleportC2s {
                target: Uuid::decode(&mut body)?
            }),
            _ => {}
        }
        Ok(packets)
    }

    fn next_sequence(&mut self) -> VarInt {
        self.sequence = self.sequence.saturating_add(1);
        VarInt(self.sequence)
    }

    fn moving(
        &mut self,
        position: DVec3,
        looking: bool,
        packets: &mut Vec<ReceivedPacket>,
    ) -> Result<()> {
        ensure!(position.is_finite(), "invalid player position");
        // The client answers a teleport with its new position. Valence wants all
        // confirmations in order, so an answer also counts for the ones before.
        // The answer always has a look too.
        let answered = self.teleports.iter().position(|(_, expected)| {
            expected.map_or(looking, |expected| {
                expected.distance_squared(position) <= 0.0625
            })
        });
        for (teleport_id, _) in self
            .teleports
            .drain(..answered.map_or(0, |index| index + 1))
        {
            packets.push(received(&TeleportConfirmC2s { teleport_id })?);
        }
        self.position = position;
        Ok(())
    }

    pub fn clientbound(&mut self, frame: PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        match frame.id {
            GameJoinS2c::ID => {
                let packet = frame.decode::<GameJoinS2c<'_>>()?;
                write(encoder, 0x01, |out| {
                    packet.entity_id.encode(&mut *out)?;
                    ((packet.game_mode as u8) | if packet.is_hardcore { 8 } else { 0 })
                        .encode(&mut *out)?;
                    0i8.encode(&mut *out)?; // Rustbed arenas all use the overworld.
                    1u8.encode(&mut *out)?;
                    (crate::game::MAX_PLAYERS as u8).encode(&mut *out)?;
                    "flat".encode(&mut *out)?;
                    packet.reduced_debug_info.encode(out)
                })?;
            }
            PlayerRespawnS2c::ID => {
                let packet = frame.decode::<PlayerRespawnS2c<'_>>()?;
                // The new layer's chunks and entities arrive before this packet and
                // the old ones are unloaded one by one. A dimension change would make
                // the client throw all of them away, so stay in the overworld.
                write(encoder, 0x07, |out| {
                    0i32.encode(&mut *out)?;
                    1u8.encode(&mut *out)?;
                    (packet.game_mode as u8).encode(&mut *out)?;
                    "flat".encode(out)
                })?;
                self.shared.entities.respawned(encoder)?;
            }
            PlayerPositionLookS2c::ID => {
                let packet = frame.decode::<PlayerPositionLookS2c>()?;
                // Valence moves a player along all axes or none.
                let turned = packet.flags.x() && packet.flags.y() && packet.flags.z();
                let expected = (!turned).then_some(packet.position);
                self.teleports.push_back((packet.teleport_id, expected));
                write(encoder, 0x08, |out| {
                    packet.position.encode(&mut *out)?;
                    packet.yaw.encode(&mut *out)?;
                    packet.pitch.encode(&mut *out)?;
                    packet.flags.encode(out)
                })?;
            }
            ChunkDataS2c::ID => world::chunk(frame.decode::<ChunkDataS2c<'_>>()?, encoder)?,
            UnloadChunkS2c::ID => {
                let packet = frame.decode::<UnloadChunkS2c>()?;
                world::unload(packet.pos.x, packet.pos.z, encoder)?;
            }
            BlockUpdateS2c::ID => {
                let packet = frame.decode::<BlockUpdateS2c>()?;
                self.placed(packet.position, packet.block_id, encoder)?;
                world::change(packet.position, packet.block_id, encoder)?;
            }
            ChunkDeltaUpdateS2c::ID => {
                let packet = frame.decode::<ChunkDeltaUpdateS2c<'_>>()?;
                let section = packet.chunk_sect_pos;
                for block in packet.blocks.iter() {
                    let position = BlockPos::new(
                        section.x * 16 + i32::from(block.off_x()),
                        section.y * 16 + i32::from(block.off_y()),
                        section.z * 16 + i32::from(block.off_z()),
                    );
                    let state = u16::try_from(block.block_state()).ok();
                    if let Some(state) = state.and_then(BlockState::from_raw) {
                        self.placed(position, state, encoder)?;
                    }
                }
                world::changes(packet, encoder)?
            }
            ItemPickupAnimationS2c::ID => {
                let packet = frame.decode::<ItemPickupAnimationS2c>()?;
                let collector = packet.collector_entity_id.0;
                self.shared.clientbound(frame, encoder)?;
                // Unlike later releases, 1.8 does not play this sound by itself.
                let position = if collector == 0 {
                    Some(self.position)
                } else {
                    self.shared.entities.position(collector)
                };
                if let Some(position) = position {
                    sounds::write_sound("random.pop", position, 0.2, 2.0, encoder)?;
                }
            }
            _ => self.shared.clientbound(frame, encoder)?,
        }
        Ok(())
    }

    /// Unlike later releases, 1.8 leaves the sound of placing a block to the
    /// server, also for the player who places it.
    fn placed(
        &mut self,
        position: BlockPos,
        block: BlockState,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        let Some(index) = self.placing.iter().position(|at| *at == position) else {
            return Ok(());
        };
        self.placing.remove(index);
        if block == BlockState::AIR {
            return Ok(()); // The server refused it.
        }
        sounds::write_sound(
            sounds::placing(block),
            crate::arena::center(position),
            1.0,
            0.8,
            encoder,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::BytesMut;

    #[test]
    fn legacy_position_confirms_the_current_teleport_before_moving() {
        let mut play = Play::default();
        let mut encoder = PacketEncoder::new();
        let position = DVec3::new(-3.5, 65.0, 4.5);
        // A respawn follows the first one, and the client may skip its answer.
        play.teleports = [
            (VarInt(11), Some(position + DVec3::Y)),
            (VarInt(12), Some(position)),
        ]
        .into();
        let mut body = Vec::new();
        position.encode(&mut body).unwrap();
        true.encode(&mut body).unwrap();

        let packets = play
            .serverbound(
                PacketFrame {
                    id: 4,
                    body: BytesMut::from(body.as_slice()),
                },
                &mut encoder,
            )
            .unwrap();

        assert_eq!(packets.len(), 3);
        for (packet, id) in packets.iter().zip([11, 12]) {
            assert_eq!(packet.id, TeleportConfirmC2s::ID);
            assert_eq!(
                TeleportConfirmC2s::decode(&mut packet.body.as_ref())
                    .unwrap()
                    .teleport_id,
                VarInt(id)
            );
        }
        assert_eq!(packets[2].id, PositionAndOnGroundC2s::ID);
        assert!(play.teleports.is_empty());
    }

    #[test]
    fn the_server_has_a_name() {
        use valence::brand::SetBrand;

        let mut game = PacketEncoder::new();
        game.set_brand("Rustbed");
        let mut decoder = valence::protocol::PacketDecoder::new();
        decoder.queue_bytes(game.take());
        let frame = decoder.try_next_packet().unwrap().unwrap();
        let mut encoder = PacketEncoder::new();
        Play::default().clientbound(frame, &mut encoder).unwrap();
        decoder.queue_bytes(encoder.take());
        let sent = decoder.try_next_packet().unwrap().unwrap();
        assert_eq!(sent.id, 0x3f);
        assert_eq!(sent.body.as_ref(), b"\x08MC|Brand\x07Rustbed");
    }

    #[test]
    fn placing_a_block_is_heard_by_the_player_who_places_it() {
        let against = BlockPos::new(3, 64, -5);
        let wool = BlockState::RED_WOOL;
        for (position, block, heard) in [
            (BlockPos::new(3, 65, -5), wool, true),
            (BlockPos::new(3, 65, -5), BlockState::AIR, false),
            (BlockPos::new(4, 65, -5), wool, false),
        ] {
            let mut play = Play::default();
            let mut body = Vec::new();
            world::block_position(against, &mut body).unwrap();
            body.extend([1, 255, 255, 8, 16, 8]); // The top, with an empty hand.
            let frame = PacketFrame {
                id: 0x08,
                body: BytesMut::from(body.as_slice()),
            };
            play.serverbound(frame, &mut PacketEncoder::new()).unwrap();

            let mut body = Vec::new();
            let packet = BlockUpdateS2c {
                position,
                block_id: block,
            };
            packet.encode(&mut body).unwrap();
            let frame = PacketFrame {
                id: BlockUpdateS2c::ID,
                body: BytesMut::from(body.as_slice()),
            };
            let mut encoder = PacketEncoder::new();
            play.clientbound(frame, &mut encoder).unwrap();
            let sent = encoder.take();
            let found = sent.windows(9).any(|bytes| bytes == b"dig.cloth");
            assert_eq!(found, heard, "{position:?}");
        }
    }

    #[test]
    fn blocks_placed_faster_than_the_server_answers_are_all_heard() {
        let mut play = Play::default();
        for x in 0..3 {
            let mut body = Vec::new();
            world::block_position(BlockPos::new(x, 64, 0), &mut body).unwrap();
            body.extend([1, 255, 255, 8, 16, 8]);
            let frame = PacketFrame {
                id: 0x08,
                body: BytesMut::from(body.as_slice()),
            };
            play.serverbound(frame, &mut PacketEncoder::new()).unwrap();
        }
        for x in 0..3 {
            let mut encoder = PacketEncoder::new();
            let position = BlockPos::new(x, 65, 0);
            play.placed(position, BlockState::RED_WOOL, &mut encoder)
                .unwrap();
            assert!(!encoder.take().is_empty(), "block {x}");
            play.placed(position, BlockState::RED_WOOL, &mut encoder)
                .unwrap();
            assert!(encoder.take().is_empty(), "block {x} twice");
        }
    }

    #[test]
    fn legacy_slash_chat_enters_the_canonical_command_path() {
        let mut body = Vec::new();
        "/play bedwars_eight_one".encode(&mut body).unwrap();
        let packets = Play::default()
            .serverbound(
                PacketFrame {
                    id: 1,
                    body: BytesMut::from(body.as_slice()),
                },
                &mut PacketEncoder::new(),
            )
            .unwrap();
        assert_eq!(packets[0].id, CommandExecutionC2s::ID);
        assert_eq!(
            CommandExecutionC2s::decode(&mut packets[0].body.as_ref())
                .unwrap()
                .command
                .0,
            "play bedwars_eight_one"
        );
    }
}
