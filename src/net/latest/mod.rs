use anyhow::{ensure, Result};
use valence::client::ReceivedPacket;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::client_settings_c2s::{
    ChatMode, DisplayedSkinParts, MainArm,
};
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::scoreboard_objective_update_s2c::ObjectiveMode;
use valence::protocol::packets::play::scoreboard_player_update_s2c::ScoreboardPlayerUpdateAction;
use valence::protocol::packets::play::*;
use valence::protocol::{Bounded, Decode, Encode, FixedBitSet, Packet, PacketEncoder, VarInt};

use super::{received, write};

pub(super) mod config;
mod entities;
mod ids;
mod items;
pub(super) mod secure;
mod world;

use ids::{play_in, play_out};

pub(super) const PROTOCOL: i32 = 779;
pub(super) const RELEASE: &str = "26.4.1";

#[derive(Default)]
pub(super) struct Play {
    online: bool,
    sneaking: bool,
    windows: items::Windows,
    entities: entities::Entities,
}

impl Play {
    pub fn new(online: bool) -> Self {
        Self {
            online,
            ..Self::default()
        }
    }

    pub fn serverbound(
        &mut self,
        frame: PacketFrame,
        encoder: &mut PacketEncoder,
    ) -> Result<Vec<ReceivedPacket>> {
        let mut body = frame.body.as_ref();
        let mut packets = Vec::new();
        macro_rules! emit {
            ($packet:expr) => {
                packets.push(received(&$packet)?)
            };
        }
        macro_rules! unchanged {
            ($packet:ty) => {
                packets.push(super::to_received(PacketFrame {
                    id: <$packet>::ID,
                    body: frame.body,
                }))
            };
        }
        match frame.id {
            play_in::KEEP_ALIVE => unchanged!(KeepAliveC2s),
            // 26.4.1 adds the position it moved to, which the server already knows.
            play_in::ACCEPT_TELEPORTATION => emit!(TeleportConfirmC2s {
                teleport_id: VarInt::decode(&mut body)?,
            }),
            play_in::TELEPORT_TO_ENTITY => unchanged!(SpectatorTeleportC2s),
            play_in::CHAT_COMMAND | play_in::CHAT_COMMAND_SIGNED => {
                let command = <Bounded<&str, 256>>::decode(&mut body)?;
                emit!(CommandExecutionC2s {
                    command,
                    timestamp: 0,
                    salt: 0,
                    argument_signatures: Vec::new(),
                    message_count: VarInt(0),
                    acknowledgement: FixedBitSet([0; 3]),
                });
            }
            play_in::ATTACK => emit!(PlayerInteractEntityC2s {
                entity_id: VarInt::decode(&mut body)?,
                interact: EntityInteraction::Attack,
                sneaking: self.sneaking,
            }),
            play_in::INTERACT => {
                let entity_id = VarInt::decode(&mut body)?;
                let hand = Hand::decode(&mut body)?;
                entities::skip_lp_vector(&mut body)?;
                let sneaking = bool::decode(&mut body)?;
                emit!(PlayerInteractEntityC2s {
                    entity_id,
                    interact: EntityInteraction::Interact(hand),
                    sneaking
                });
            }
            play_in::MOVE_PLAYER_STATUS_ONLY => emit!(OnGroundOnlyC2s {
                on_ground: ground(&mut body)?
            }),
            play_in::MOVE_PLAYER_POS => emit!(PositionAndOnGroundC2s {
                position: DVec3::decode(&mut body)?,
                on_ground: ground(&mut body)?,
            }),
            play_in::MOVE_PLAYER_ROT => emit!(LookAndOnGroundC2s {
                yaw: f32::decode(&mut body)?,
                pitch: f32::decode(&mut body)?,
                on_ground: ground(&mut body)?,
            }),
            play_in::MOVE_PLAYER_POS_ROT => emit!(FullC2s {
                position: DVec3::decode(&mut body)?,
                yaw: f32::decode(&mut body)?,
                pitch: f32::decode(&mut body)?,
                on_ground: ground(&mut body)?,
            }),
            play_in::PLAYER_ACTION => {
                let action = match VarInt::decode(&mut body)?.0 {
                    0 => PlayerAction::StartDestroyBlock,
                    2 => PlayerAction::AbortDestroyBlock,
                    3 => PlayerAction::StopDestroyBlock,
                    4 => PlayerAction::DropAllItems,
                    5 => PlayerAction::DropItem,
                    6 | 7 => PlayerAction::ReleaseUseItem,
                    8 => PlayerAction::SwapItemWithOffhand,
                    _ => return Ok(packets),
                };
                let position = BlockPos::decode(&mut body)?;
                let direction = face(u8::decode(&mut body)?.into())?;
                emit!(PlayerActionC2s {
                    action,
                    position,
                    direction,
                    sequence: VarInt::decode(&mut body)?
                });
            }
            play_in::USE_ITEM_ON => {
                let hand = Hand::decode(&mut body)?;
                let position = BlockPos::decode(&mut body)?;
                let face = face(VarInt::decode(&mut body)?.0)?;
                let cursor_pos = Vec3::decode(&mut body)?;
                let head_inside_block = bool::decode(&mut body)?;
                bool::decode(&mut body)?; // World-border state is owned by the server.
                let sequence = VarInt::decode(&mut body)?;
                emit!(PlayerInteractBlockC2s {
                    hand,
                    position,
                    face,
                    cursor_pos,
                    head_inside_block,
                    sequence
                });
            }
            play_in::USE_ITEM => emit!(PlayerInteractItemC2s {
                hand: Hand::decode(&mut body)?,
                sequence: VarInt::decode(&mut body)?,
            }),
            play_in::SET_CARRIED_ITEM => unchanged!(UpdateSelectedSlotC2s),
            play_in::PUNCH => emit!(HandSwingC2s { hand: Hand::Main }),
            play_in::PLAYER_COMMAND => {
                let entity_id = VarInt::decode(&mut body)?;
                let action = match VarInt::decode(&mut body)?.0 {
                    1 => ClientCommand::StartSprinting,
                    2 => ClientCommand::StopSprinting,
                    _ => return Ok(packets),
                };
                emit!(ClientCommandC2s {
                    entity_id,
                    action,
                    jump_boost: VarInt::decode(&mut body)?
                });
            }
            play_in::PLAYER_INPUT => {
                let sneaking = u8::decode(&mut body)? & 0x20 != 0;
                if self.sneaking != sneaking {
                    self.sneaking = sneaking;
                    emit!(ClientCommandC2s {
                        entity_id: VarInt(0),
                        action: if sneaking {
                            ClientCommand::StartSneaking
                        } else {
                            ClientCommand::StopSneaking
                        },
                        jump_boost: VarInt(0),
                    });
                }
            }
            play_in::CONTAINER_CLOSE => {
                let id = u8::try_from(VarInt::decode(&mut body)?.0)?;
                self.windows.close(id);
                emit!(CloseHandledScreenC2s {
                    window_id: id as i8
                });
            }
            play_in::CONTAINER_CLICK => {
                if let Some(packet) = self.windows.click(&mut body, encoder)? {
                    emit!(packet);
                }
            }
            play_in::CLIENT_INFORMATION => emit!(settings(&mut body)?),
            play_in::PLAYER_ABILITIES => unchanged!(UpdatePlayerAbilitiesC2s),
            _ => {}
        }
        Ok(packets)
    }

    pub fn clientbound(&mut self, frame: PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        match frame.id {
            GameJoinS2c::ID => {
                let p = frame.decode::<GameJoinS2c<'_>>()?;
                self.entities.join(p.entity_id);
                write(encoder, play_out::LOGIN, |out| {
                    p.entity_id.encode(&mut *out)?;
                    p.is_hardcore.encode(&mut *out)?;
                    [world::OVERWORLD].as_slice().encode(&mut *out)?;
                    p.max_players.encode(&mut *out)?;
                    p.view_distance.encode(&mut *out)?;
                    p.simulation_distance.encode(&mut *out)?;
                    p.reduced_debug_info.encode(&mut *out)?;
                    p.enable_respawn_screen.encode(&mut *out)?;
                    false.encode(&mut *out)?; // Limited crafting.
                    spawn_info(
                        p.game_mode,
                        p.previous_game_mode.0,
                        p.is_flat,
                        p.portal_cooldown,
                        out,
                    )?;
                    self.online.encode(&mut *out)?;
                    false.encode(out) // Skyforge sends system chat and allows unsigned slash commands.
                })?;
            }
            PlayerRespawnS2c::ID => {
                let p = frame.decode::<PlayerRespawnS2c<'_>>()?;
                // Clients keep their entities and chunks here: every Skyforge layer is
                // the overworld, and only a dimension change clears the world.
                write(encoder, play_out::RESPAWN, |out| {
                    spawn_info(
                        p.game_mode,
                        p.previous_game_mode.0,
                        p.is_flat,
                        p.portal_cooldown,
                        out,
                    )?;
                    (if p.copy_metadata { 3u8 } else { 0 }).encode(out)
                })?;
            }
            PlayerPositionLookS2c::ID => {
                let p = frame.decode::<PlayerPositionLookS2c>()?;
                write(encoder, play_out::PLAYER_POSITION, |out| {
                    p.teleport_id.encode(&mut *out)?;
                    p.position.encode(&mut *out)?;
                    DVec3::ZERO.encode(&mut *out)?;
                    p.yaw.encode(&mut *out)?;
                    p.pitch.encode(&mut *out)?;
                    i32::from(u8::from(p.flags)).encode(out)
                })?;
            }
            PlayerSpawnPositionS2c::ID => {
                let p = frame.decode::<PlayerSpawnPositionS2c>()?;
                write(encoder, play_out::SET_DEFAULT_SPAWN_POSITION, |out| {
                    world::OVERWORLD.encode(&mut *out)?;
                    p.position.encode(&mut *out)?;
                    p.angle.encode(&mut *out)?;
                    0f32.encode(out)
                })?;
            }
            ChunkDataS2c::ID => world::chunk(frame.decode::<ChunkDataS2c<'_>>()?, encoder)?,
            UnloadChunkS2c::ID => {
                let p = frame.decode::<UnloadChunkS2c>()?;
                write(encoder, play_out::FORGET_LEVEL_CHUNK, |out| {
                    p.pos.z.encode(&mut *out)?;
                    p.pos.x.encode(out)
                })?;
            }
            BlockUpdateS2c::ID => {
                let p = frame.decode::<BlockUpdateS2c>()?;
                write(encoder, play_out::BLOCK_UPDATE, |out| {
                    p.position.encode(&mut *out)?;
                    VarInt(world::state_id(p.block_id) as i32).encode(out)
                })?;
            }
            ChunkDeltaUpdateS2c::ID => {
                world::changes(frame.decode::<ChunkDeltaUpdateS2c<'_>>()?, encoder)?
            }
            PlayerActionResponseS2c::ID => copy(encoder, play_out::BLOCK_CHANGED_ACK, &frame)?,
            ChunkRenderDistanceCenterS2c::ID => {
                copy(encoder, play_out::SET_CHUNK_CACHE_CENTER, &frame)?
            }
            ChunkLoadDistanceS2c::ID => copy(encoder, play_out::SET_CHUNK_CACHE_RADIUS, &frame)?,
            SimulationDistanceS2c::ID => copy(encoder, play_out::SET_SIMULATION_DISTANCE, &frame)?,
            HealthUpdateS2c::ID => copy(encoder, play_out::SET_HEALTH, &frame)?,
            GameStateChangeS2c::ID => copy(encoder, play_out::GAME_EVENT, &frame)?,
            PlayerAbilitiesS2c::ID => copy(encoder, play_out::PLAYER_ABILITIES, &frame)?,
            UpdateSelectedSlotS2c::ID => {
                let p = frame.decode::<UpdateSelectedSlotS2c>()?;
                write(encoder, play_out::SET_HELD_SLOT, |out| {
                    VarInt(p.slot.into()).encode(out)
                })?;
            }
            KeepAliveS2c::ID => copy(encoder, play_out::KEEP_ALIVE, &frame)?,
            GameMessageS2c::ID => {
                let p = frame.decode::<GameMessageS2c<'_>>()?;
                write(encoder, play_out::SYSTEM_CHAT, |out| {
                    text(&p.chat, out)?;
                    p.overlay.encode(out)
                })?;
            }
            OverlayMessageS2c::ID => {
                let p = frame.decode::<OverlayMessageS2c<'_>>()?;
                write(encoder, play_out::SET_ACTION_BAR_TEXT, |out| {
                    text(&p.action_bar_text, out)
                })?;
            }
            DisconnectS2c::ID => {
                let p = frame.decode::<DisconnectS2c<'_>>()?;
                write(encoder, play_out::DISCONNECT, |out| text(&p.reason, out))?;
            }
            InventoryS2c::ID => self
                .windows
                .contents(frame.decode::<InventoryS2c<'_>>()?, encoder)?,
            ScreenHandlerSlotUpdateS2c::ID => self
                .windows
                .slot(frame.decode::<ScreenHandlerSlotUpdateS2c<'_>>()?, encoder)?,
            OpenScreenS2c::ID => {
                let p = frame.decode::<OpenScreenS2c<'_>>()?;
                write(encoder, play_out::OPEN_SCREEN, |out| {
                    p.window_id.encode(&mut *out)?;
                    VarInt(0).encode(&mut *out)?; // Skyforge uses a generic nine-slot shop.
                    text(&p.window_title, out)
                })?;
            }
            CloseScreenS2c::ID => {
                let p = frame.decode::<CloseScreenS2c>()?;
                self.windows.close(p.window_id);
                write(encoder, play_out::CONTAINER_CLOSE, |out| {
                    VarInt(p.window_id.into()).encode(out)
                })?;
            }
            ScoreboardObjectiveUpdateS2c::ID => {
                objective(frame.decode::<ScoreboardObjectiveUpdateS2c<'_>>()?, encoder)?
            }
            ScoreboardPlayerUpdateS2c::ID => {
                score(frame.decode::<ScoreboardPlayerUpdateS2c<'_>>()?, encoder)?
            }
            ScoreboardDisplayS2c::ID => copy(encoder, play_out::SET_DISPLAY_OBJECTIVE, &frame)?,
            CommandTreeS2c::ID => commands(frame.decode::<CommandTreeS2c>()?, encoder)?,
            _ => self.entities.packet(frame, encoder)?,
        }
        Ok(())
    }
}

fn copy(encoder: &mut PacketEncoder, id: i32, packet: &PacketFrame) -> Result<()> {
    write(encoder, id, |out| {
        out.extend_from_slice(&packet.body);
        Ok(())
    })
}

fn spawn_info(
    mode: GameMode,
    previous: Option<GameMode>,
    flat: bool,
    cooldown: VarInt,
    out: &mut Vec<u8>,
) -> Result<()> {
    VarInt(0).encode(&mut *out)?; // Overworld dimension type.
    world::OVERWORLD.encode(&mut *out)?;
    VarInt(mode as i32).encode(&mut *out)?;
    VarInt(previous.map_or(0, |mode| mode as i32 + 1)).encode(&mut *out)?;
    flat.encode(&mut *out)?;
    false.encode(&mut *out)?; // Last death location.
    cooldown.encode(&mut *out)?;
    VarInt(63).encode(out)
}

fn ground(body: &mut &[u8]) -> Result<bool> {
    Ok(u8::decode(body)? & 1 != 0)
}

fn face(id: i32) -> Result<Direction> {
    Ok(match id {
        0 => Direction::Down,
        1 => Direction::Up,
        2 => Direction::North,
        3 => Direction::South,
        4 => Direction::West,
        5 => Direction::East,
        _ => anyhow::bail!("invalid block face"),
    })
}

fn settings<'a>(body: &mut &'a [u8]) -> Result<ClientSettingsC2s<'a>> {
    Ok(ClientSettingsC2s {
        locale: <Bounded<&str, 16>>::decode(body)?.0,
        view_distance: i8::decode(body)?.clamp(2, 8) as u8,
        chat_mode: ChatMode::decode(body)?,
        chat_colors: bool::decode(body)?,
        displayed_skin_parts: DisplayedSkinParts::decode(body)?,
        main_arm: MainArm::decode(body)?,
        enable_text_filtering: bool::decode(body)?,
        allow_server_listings: bool::decode(body)?,
    })
}

pub(super) fn text(value: &Text, out: &mut Vec<u8>) -> Result<()> {
    let literal = value.to_legacy_lossy();
    let bytes = literal.as_bytes();
    ensure!(
        bytes.len() <= u16::MAX.into(),
        "text component exceeds wire size"
    );
    // A string is a valid unnamed-NBT Text component and suffices for Skyforge's labels.
    8u8.encode(&mut *out)?;
    (bytes.len() as u16).encode(&mut *out)?;
    out.extend_from_slice(bytes);
    Ok(())
}

fn objective(p: ScoreboardObjectiveUpdateS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    write(encoder, play_out::SET_OBJECTIVE, |out| {
        p.objective_name.encode(&mut *out)?;
        let (action, value) = match p.mode {
            ObjectiveMode::Create {
                objective_display_name,
                render_type,
            } => (0u8, Some((objective_display_name, render_type))),
            ObjectiveMode::Remove => (1, None),
            ObjectiveMode::Update {
                objective_display_name,
                render_type,
            } => (2, Some((objective_display_name, render_type))),
        };
        action.encode(&mut *out)?;
        if let Some((name, render)) = value {
            text(&name, out)?;
            VarInt(render as i32).encode(&mut *out)?;
            false.encode(out)?; // No custom number format.
        }
        Ok(())
    })
}

fn score(p: ScoreboardPlayerUpdateS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    match p.action {
        ScoreboardPlayerUpdateAction::Update {
            objective_name,
            objective_score,
        } => {
            write(encoder, play_out::SET_SCORE, |out| {
                p.entity_name.encode(&mut *out)?;
                objective_name.encode(&mut *out)?;
                objective_score.encode(&mut *out)?;
                false.encode(&mut *out)?; // No separate display name.
                false.encode(out) // No custom number format.
            })
        }
        ScoreboardPlayerUpdateAction::Remove { objective_name } => {
            write(encoder, play_out::RESET_SCORE, |out| {
                p.entity_name.encode(&mut *out)?;
                true.encode(&mut *out)?;
                objective_name.encode(out)
            })
        }
    }
}

fn commands(packet: CommandTreeS2c, encoder: &mut PacketEncoder) -> Result<()> {
    use valence::protocol::packets::play::command_tree_s2c::NodeData;

    write(encoder, play_out::COMMANDS, |out| {
        VarInt(packet.commands.len() as i32).encode(&mut *out)?;
        for node in packet.commands {
            let kind = match &node.data {
                NodeData::Root => 0u8,
                NodeData::Literal { .. } => 1,
                NodeData::Argument { .. } => 2,
            };
            (kind | (u8::from(node.executable) * 4)).encode(&mut *out)?;
            node.children.encode(&mut *out)?;
            match node.data {
                NodeData::Root => {}
                NodeData::Literal { name } => name.encode(&mut *out)?,
                NodeData::Argument { name, .. } => {
                    name.encode(&mut *out)?;
                    VarInt(42).encode(&mut *out)?; // minecraft:quoted_string, one shop item argument.
                }
            }
        }
        packet.root_index.encode(out)
    })
}
