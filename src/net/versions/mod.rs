use anyhow::Result;
use valence::client::ReceivedPacket;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::client_settings_c2s::{
    ChatMode, DisplayedSkinParts, MainArm,
};
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::*;
use valence::protocol::{Bounded, Decode, Encode, Packet, PacketEncoder, VarInt};

use super::{legacy, received};

pub(super) mod block_entities;
mod config;
pub(super) mod entities;
mod fx;
mod items;
pub(super) mod login;
pub(super) mod secure;
pub(super) mod shared;
mod table;
pub(super) mod tables;
#[cfg(test)]
mod tests;
mod text;
mod ui;
pub(super) mod windows;
mod world;

use table::*;
pub(super) use table::{Table, OLDEST, V1_8};
use tables::{In, Out};

/// Translates between the game, which speaks 1.20.1, and one client.
pub(super) struct Play {
    table: &'static Table,
    online: bool,
    sneaking: bool,
    on_ground: bool,
    sequence: i32,
    pub(super) shared: shared::Shared,
}

impl Play {
    pub fn new(table: &'static Table, online: bool) -> Self {
        Self {
            table,
            online,
            sneaking: false,
            on_ground: true,
            sequence: 0,
            shared: shared::Shared::new(table),
        }
    }

    pub fn serverbound(
        &mut self,
        frame: PacketFrame,
        encoder: &mut PacketEncoder,
    ) -> Result<Vec<ReceivedPacket>> {
        let table = self.table;
        let protocol = table.protocol;
        let mut body = frame.body.as_ref();
        let mut packets = Vec::new();
        macro_rules! emit {
            ($packet:expr) => {
                packets.push(received(&$packet)?)
            };
        }
        let Some(packet) = table.serverbound(frame.id) else {
            return Ok(packets);
        };
        match packet {
            In::KeepAlive if protocol < V1_12_2 => {
                let id = VarInt::decode(&mut body)?;
                if let Some(full_id) = self.shared.answered(id.0) {
                    emit!(KeepAliveC2s { id: full_id });
                }
            }
            In::KeepAlive => emit!(KeepAliveC2s {
                id: u64::decode(&mut body)?
            }),
            // 26.3 adds the position it moved to, which the server already knows.
            In::ConfirmTeleport => emit!(TeleportConfirmC2s {
                teleport_id: VarInt::decode(&mut body)?,
            }),
            In::Spectate => emit!(SpectatorTeleportC2s {
                target: Uuid::decode(&mut body)?
            }),
            In::Chat => packets.push(shared::said(<Bounded<&str, 256>>::decode(&mut body)?.0)?),
            In::ChatCommand | In::SignedChatCommand => {
                emit!(shared::run(<Bounded<&str, 256>>::decode(&mut body)?.0))
            }
            In::Attack => emit!(PlayerInteractEntityC2s {
                entity_id: VarInt::decode(&mut body)?,
                interact: EntityInteraction::Attack,
                sneaking: self.sneaking,
            }),
            In::UseEntity if protocol < V26_1 => {
                let entity_id = VarInt::decode(&mut body)?;
                let interact = match VarInt::decode(&mut body)?.0 {
                    0 => EntityInteraction::Interact(Hand::decode(&mut body)?),
                    1 => EntityInteraction::Attack,
                    2 => EntityInteraction::InteractAt {
                        target: Vec3::decode(&mut body)?,
                        hand: Hand::decode(&mut body)?,
                    },
                    _ => return Ok(packets),
                };
                let sneaking = if protocol < V1_16 {
                    self.sneaking
                } else {
                    bool::decode(&mut body)?
                };
                emit!(PlayerInteractEntityC2s {
                    entity_id,
                    interact,
                    sneaking
                });
            }
            In::UseEntity => {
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
            In::Ground => emit!(OnGroundOnlyC2s {
                on_ground: self.ground(&mut body)?
            }),
            In::Position => emit!(PositionAndOnGroundC2s {
                position: DVec3::decode(&mut body)?,
                on_ground: self.ground(&mut body)?,
            }),
            In::Look => emit!(LookAndOnGroundC2s {
                yaw: f32::decode(&mut body)?,
                pitch: f32::decode(&mut body)?,
                on_ground: self.ground(&mut body)?,
            }),
            In::PositionLook => emit!(FullC2s {
                position: DVec3::decode(&mut body)?,
                yaw: f32::decode(&mut body)?,
                pitch: f32::decode(&mut body)?,
                on_ground: self.ground(&mut body)?,
            }),
            In::Dig => {
                let Some(action) = action(protocol, VarInt::decode(&mut body)?.0) else {
                    return Ok(packets);
                };
                let position = read_position(protocol, &mut body)?;
                let direction = face(u8::decode(&mut body)?.into())?;
                emit!(PlayerActionC2s {
                    action,
                    position,
                    direction,
                    sequence: self.sequence(&mut body)?
                });
            }
            In::Place => {
                let mut hand = Hand::Main;
                if protocol >= V1_14 {
                    hand = Hand::decode(&mut body)?;
                }
                let position = read_position(protocol, &mut body)?;
                let face = face(VarInt::decode(&mut body)?.0)?;
                if protocol < V1_14 {
                    hand = Hand::decode(&mut body)?;
                }
                let cursor_pos = if protocol < V1_11 {
                    let cursor = <[u8; 3]>::decode(&mut body)?;
                    Vec3::from_array(cursor.map(f32::from)) / 16.0
                } else {
                    Vec3::decode(&mut body)?
                };
                let head_inside_block = protocol >= V1_14 && bool::decode(&mut body)?;
                if protocol >= V1_21_2 {
                    bool::decode(&mut body)?; // World-border state is owned by the server.
                }
                emit!(PlayerInteractBlockC2s {
                    hand,
                    position,
                    face,
                    cursor_pos,
                    head_inside_block,
                    sequence: self.sequence(&mut body)?
                });
            }
            In::UseItem => {
                let hand = Hand::decode(&mut body)?;
                let sequence = self.sequence(&mut body)?;
                // Until 1.20.6 a movement packet with the aim came just before.
                if protocol >= V1_21 {
                    emit!(LookAndOnGroundC2s {
                        yaw: f32::decode(&mut body)?,
                        pitch: f32::decode(&mut body)?,
                        on_ground: self.on_ground,
                    });
                }
                emit!(PlayerInteractItemC2s { hand, sequence });
            }
            In::HeldSlot => {
                let slot = u16::decode(&mut body)?;
                self.shared.windows.select(slot);
                self.shared.windows.dig(encoder)?;
                emit!(UpdateSelectedSlotC2s { slot });
            }
            In::Swing => emit!(HandSwingC2s {
                hand: if protocol < V26_3 {
                    Hand::decode(&mut body)?
                } else {
                    Hand::Main
                }
            }),
            In::Command => {
                let entity_id = VarInt::decode(&mut body)?;
                let mut action = VarInt::decode(&mut body)?.0;
                if protocol >= V1_21_6 {
                    action = action.saturating_add(2); // Sneaking left this list.
                }
                let action = match action {
                    0 | 1 => {
                        self.sneak(action == 0, &mut packets)?;
                        return Ok(packets);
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
            In::Input => self.sneak(u8::decode(&mut body)? & 0x20 != 0, &mut packets)?,
            In::CloseWindow => {
                let id = windows::read_window(table, &mut body)?;
                self.shared.windows.left(id, encoder)?;
                emit!(CloseHandledScreenC2s {
                    window_id: id as i8
                });
            }
            In::Click => {
                if let Some(packet) = self.shared.windows.click(&mut body, encoder)? {
                    emit!(packet);
                }
                self.shared.windows.dig(encoder)?;
            }
            In::Settings => packets.push(settings(table, body)?),
            In::Abilities => packets.push(shared::flying(&mut body)?),
            In::Suggest if protocol < V1_13 => {
                packets.push(shared::complete(<&str>::decode(&mut body)?)?)
            }
            In::Suggest => emit!(RequestCommandCompletionsC2s::decode(&mut body)?),
            In::ConfigSettings | In::ConfigFinish | In::ConfigPacks => {}
        }
        Ok(packets)
    }

    fn ground(&mut self, body: &mut &[u8]) -> Result<bool> {
        self.on_ground = u8::decode(body)? & 1 != 0;
        Ok(self.on_ground)
    }

    /// The client's number for an action, or our own before 1.19 had them.
    fn sequence(&mut self, body: &mut &[u8]) -> Result<VarInt> {
        if self.table.protocol >= V1_19 {
            return VarInt::decode(body);
        }
        self.sequence = self.sequence.saturating_add(1);
        Ok(VarInt(self.sequence))
    }

    fn sneak(&mut self, sneaking: bool, packets: &mut Vec<ReceivedPacket>) -> Result<()> {
        if self.sneaking != sneaking {
            self.sneaking = sneaking;
            packets.push(received(&ClientCommandC2s {
                entity_id: VarInt(0),
                action: if sneaking {
                    ClientCommand::StartSneaking
                } else {
                    ClientCommand::StopSneaking
                },
                jump_boost: VarInt(0),
            })?);
        }
        Ok(())
    }

    pub fn clientbound(&mut self, frame: PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        let table = self.table;
        let protocol = table.protocol;
        match frame.id {
            GameJoinS2c::ID => {
                let p = frame.decode::<GameJoinS2c<'_>>()?;
                self.shared.entities.join();
                table.write(encoder, Out::Login, |out| join(table, &p, self.online, out))?;
                if (V1_13..V1_20_2).contains(&protocol) {
                    table.write(encoder, Out::Tags, |out| config::tags(table, out))?;
                }
                loading(table, encoder)?;
            }
            PlayerRespawnS2c::ID => {
                let p = frame.decode::<PlayerRespawnS2c<'_>>()?;
                // Clients keep their entities and chunks here: every Rustbed layer is
                // the overworld, and only a dimension change clears the world.
                table.write(encoder, Out::Respawn, |out| respawn(table, &p, out))?;
                loading(table, encoder)?;
                self.shared.entities.respawned(encoder)?;
            }
            PlayerPositionLookS2c::ID => {
                let p = frame.decode::<PlayerPositionLookS2c>()?;
                table.write(encoder, Out::Position, |out| {
                    if protocol >= V1_21_2 {
                        p.teleport_id.encode(&mut *out)?;
                    }
                    p.position.encode(&mut *out)?;
                    if protocol >= V1_21_2 {
                        DVec3::ZERO.encode(&mut *out)?;
                    }
                    p.yaw.encode(&mut *out)?;
                    p.pitch.encode(&mut *out)?;
                    if protocol >= V1_21_2 {
                        return i32::from(u8::from(p.flags)).encode(out);
                    }
                    p.flags.encode(&mut *out)?;
                    p.teleport_id.encode(&mut *out)?;
                    if (V1_17..V1_19_4).contains(&protocol) {
                        false.encode(out)?; // Stay in a vehicle.
                    }
                    Ok(())
                })?;
            }
            ChunkDataS2c::ID => world::chunk(table, frame.decode::<ChunkDataS2c<'_>>()?, encoder)?,
            UnloadChunkS2c::ID => {
                let p = frame.decode::<UnloadChunkS2c>()?;
                table.write(encoder, Out::UnloadChunk, |out| {
                    let (first, second) = if protocol < V1_20_2 {
                        (p.pos.x, p.pos.z)
                    } else {
                        (p.pos.z, p.pos.x)
                    };
                    first.encode(&mut *out)?;
                    second.encode(out)
                })?;
            }
            BlockUpdateS2c::ID => {
                let p = frame.decode::<BlockUpdateS2c>()?;
                world::change(table, p.position, p.block_id, encoder)?;
            }
            ChunkDeltaUpdateS2c::ID => {
                world::changes(table, frame.decode::<ChunkDeltaUpdateS2c<'_>>()?, encoder)?
            }
            // Older clients settle on the block updates alone.
            PlayerActionResponseS2c::ID if protocol < V1_19 => {}
            PlayerActionResponseS2c::ID => copy(table, encoder, Out::Acknowledge, &frame)?,
            ChunkRenderDistanceCenterS2c::ID | ChunkLoadDistanceS2c::ID if protocol < V1_14 => {}
            ChunkRenderDistanceCenterS2c::ID => copy(table, encoder, Out::ViewPosition, &frame)?,
            ChunkLoadDistanceS2c::ID => copy(table, encoder, Out::ViewDistance, &frame)?,
            SimulationDistanceS2c::ID if protocol < V1_18 => {}
            SimulationDistanceS2c::ID => copy(table, encoder, Out::SimulationDistance, &frame)?,
            CommandTreeS2c::ID if protocol >= V1_13 => {
                let p = frame.decode::<CommandTreeS2c>()?;
                table.write(encoder, Out::Commands, |out| commands(table, p, out))?;
            }
            _ => self.shared.clientbound(frame, encoder)?,
        }
        Ok(())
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

fn join(table: &Table, p: &GameJoinS2c<'_>, online: bool, out: &mut Vec<u8>) -> Result<()> {
    let protocol = table.protocol;
    let mode = p.game_mode as u8;
    let hardcore = u8::from(p.is_hardcore) << 3;
    entities::own(table).encode(&mut *out)?;
    if protocol < V1_16 {
        (mode | hardcore).encode(&mut *out)?;
        if protocol < V1_9_1 {
            0i8.encode(&mut *out)?; // Overworld.
        } else {
            0i32.encode(&mut *out)?;
        }
        if protocol < V1_14 {
            1u8.encode(&mut *out)?; // Easy difficulty.
        }
        if protocol >= V1_15 {
            p.hashed_seed.encode(&mut *out)?;
        }
        (crate::game::MAX_PLAYERS as u8).encode(&mut *out)?;
        "flat".encode(&mut *out)?;
        if protocol >= V1_14 {
            p.view_distance.encode(&mut *out)?;
        }
        p.reduced_debug_info.encode(&mut *out)?;
        if protocol >= V1_15 {
            p.enable_respawn_screen.encode(out)?;
        }
        return Ok(());
    }
    if protocol >= V1_16_2 {
        p.is_hardcore.encode(&mut *out)?;
    }
    if protocol < V1_20_2 {
        (if protocol < V1_16_2 {
            mode | hardcore
        } else {
            mode
        })
        .encode(&mut *out)?;
        previous(p.previous_game_mode.0).encode(&mut *out)?;
        [world::OVERWORLD].as_slice().encode(&mut *out)?;
        config::codec(table)?.encode(&mut *out)?;
        dimension(table, out)?;
        world::OVERWORLD.encode(&mut *out)?;
        p.hashed_seed.encode(&mut *out)?;
        if protocol < V1_16_2 {
            (crate::game::MAX_PLAYERS as u8).encode(&mut *out)?;
        } else {
            p.max_players.encode(&mut *out)?;
        }
        p.view_distance.encode(&mut *out)?;
        if protocol >= V1_18 {
            p.simulation_distance.encode(&mut *out)?;
        }
        p.reduced_debug_info.encode(&mut *out)?;
        p.enable_respawn_screen.encode(&mut *out)?;
        false.encode(&mut *out)?; // Debug world.
        p.is_flat.encode(&mut *out)?;
        if protocol >= V1_19 {
            false.encode(out)?; // Last death location.
        }
        return Ok(());
    }
    [world::OVERWORLD].as_slice().encode(&mut *out)?;
    p.max_players.encode(&mut *out)?;
    p.view_distance.encode(&mut *out)?;
    p.simulation_distance.encode(&mut *out)?;
    p.reduced_debug_info.encode(&mut *out)?;
    p.enable_respawn_screen.encode(&mut *out)?;
    false.encode(&mut *out)?; // Limited crafting.
    let previous = p.previous_game_mode.0;
    spawn_info(
        table,
        p.hashed_seed as u64,
        p.game_mode,
        previous,
        p.is_flat,
        p.portal_cooldown,
        out,
    )?;
    if protocol >= V26_2 {
        online.encode(&mut *out)?;
    }
    if protocol >= V1_20_5 {
        false.encode(out)?; // Rustbed sends system chat and allows unsigned slash commands.
    }
    Ok(())
}

fn respawn(table: &Table, p: &PlayerRespawnS2c<'_>, out: &mut Vec<u8>) -> Result<()> {
    let protocol = table.protocol;
    if protocol < V1_16 {
        0i32.encode(&mut *out)?; // Overworld.
        if protocol >= V1_15 {
            p.hashed_seed.encode(&mut *out)?;
        }
        if protocol < V1_14 {
            1u8.encode(&mut *out)?; // Easy difficulty.
        }
        (p.game_mode as u8).encode(&mut *out)?;
        return "flat".encode(out);
    }
    // Until 1.19.2 this is a yes or no, then one flag for attributes and one
    // for metadata.
    let keep = match (p.copy_metadata, protocol < V1_19_3) {
        (false, _) => 0u8,
        (true, true) => 1,
        (true, false) => 3,
    };
    if protocol < V1_20_2 {
        dimension(table, out)?;
        world::OVERWORLD.encode(&mut *out)?;
        p.hashed_seed.encode(&mut *out)?;
        (p.game_mode as u8).encode(&mut *out)?;
        previous(p.previous_game_mode.0).encode(&mut *out)?;
        false.encode(&mut *out)?; // Debug world.
        p.is_flat.encode(&mut *out)?;
        keep.encode(&mut *out)?;
        if protocol >= V1_19 {
            false.encode(out)?; // Last death location.
        }
        return Ok(());
    }
    let previous = p.previous_game_mode.0;
    spawn_info(
        table,
        p.hashed_seed,
        p.game_mode,
        previous,
        p.is_flat,
        p.portal_cooldown,
        out,
    )?;
    keep.encode(out)
}

/// Names the overworld's dimension type, or spells it out from 1.16.2 to 1.18.2.
fn dimension(table: &Table, out: &mut Vec<u8>) -> Result<()> {
    if (V1_16_2..V1_19).contains(&table.protocol) {
        config::overworld(table)?.encode(out)
    } else {
        world::OVERWORLD.encode(out)
    }
}

fn previous(mode: Option<GameMode>) -> i8 {
    mode.map_or(-1, |mode| mode as i8)
}

fn spawn_info(
    table: &Table,
    seed: u64,
    mode: GameMode,
    last: Option<GameMode>,
    flat: bool,
    cooldown: VarInt,
    out: &mut Vec<u8>,
) -> Result<()> {
    let protocol = table.protocol;
    if protocol < V1_20_5 {
        world::OVERWORLD.encode(&mut *out)?;
    } else {
        VarInt(0).encode(&mut *out)?; // Overworld dimension type.
    }
    world::OVERWORLD.encode(&mut *out)?;
    if protocol < V26_4 {
        seed.encode(&mut *out)?;
    }
    if protocol < V26_3 {
        (mode as u8).encode(&mut *out)?;
        previous(last).encode(&mut *out)?;
    } else {
        VarInt(mode as i32).encode(&mut *out)?;
        VarInt(last.map_or(0, |mode| mode as i32 + 1)).encode(&mut *out)?;
    }
    if protocol < V26_4 {
        false.encode(&mut *out)?; // Debug world.
    }
    flat.encode(&mut *out)?;
    false.encode(&mut *out)?; // Last death location.
    cooldown.encode(&mut *out)?;
    if protocol >= V1_21_2 {
        VarInt(63).encode(out)?; // Sea level.
    }
    Ok(())
}

/// Since 1.20.3 clients keep the loading screen up until they are told that
/// chunks are on their way.
fn loading(table: &Table, encoder: &mut PacketEncoder) -> Result<()> {
    if table.protocol < V1_20_3 {
        return Ok(());
    }
    table.write(encoder, Out::GameEvent, |out| {
        13u8.encode(&mut *out)?;
        0f32.encode(out)
    })
}

fn action(protocol: i32, id: i32) -> Option<PlayerAction> {
    // 26.3 inserted a change of direction at 1, and 26.4 a canceled use at 7.
    let id = match id {
        1 if protocol >= V26_3 => return None,
        7.. if protocol >= V26_4 => id - 2,
        1.. if protocol >= V26_3 => id - 1,
        id => id,
    };
    Some(match id {
        0 => PlayerAction::StartDestroyBlock,
        1 => PlayerAction::AbortDestroyBlock,
        2 => PlayerAction::StopDestroyBlock,
        3 => PlayerAction::DropAllItems,
        4 => PlayerAction::DropItem,
        5 => PlayerAction::ReleaseUseItem,
        6 => PlayerAction::SwapItemWithOffhand,
        _ => return None,
    })
}

fn read_position(protocol: i32, body: &mut &[u8]) -> Result<BlockPos> {
    if protocol < V1_14 {
        legacy::world::read_position(body)
    } else {
        BlockPos::decode(body)
    }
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

pub(super) fn settings(table: &Table, mut body: &[u8]) -> Result<ReceivedPacket> {
    let body = &mut body;
    received(&ClientSettingsC2s {
        locale: <Bounded<&str, 16>>::decode(body)?.0,
        view_distance: i8::decode(body)?.clamp(2, crate::arena::MAX_VIEW) as u8,
        chat_mode: ChatMode::decode(body)?,
        chat_colors: bool::decode(body)?,
        displayed_skin_parts: DisplayedSkinParts::decode(body)?,
        main_arm: MainArm::decode(body)?,
        enable_text_filtering: table.protocol >= V1_17 && bool::decode(body)?,
        allow_server_listings: table.protocol < V1_18 || bool::decode(body)?,
    })
}

/// The numbers of `brigadier:string`'s other two kinds since 26.4.
const QUOTED_STRING: i32 = 42;
const GREEDY_STRING: i32 = 20;

/// Writes the command tree, with every argument as a string: Rustbed's commands
/// take words, and the other parsers are numbered differently by each release.
fn commands(table: &Table, packet: CommandTreeS2c, out: &mut Vec<u8>) -> Result<()> {
    use valence::protocol::packets::play::command_tree_s2c::{
        NodeData, Parser, StringArg, Suggestion,
    };

    VarInt(packet.commands.len() as i32).encode(&mut *out)?;
    for node in packet.commands {
        let (kind, suggestion) = match &node.data {
            NodeData::Root => (0u8, None),
            NodeData::Literal { .. } => (1, None),
            NodeData::Argument { suggestion, .. } => (2, *suggestion),
        };
        let flags = kind
            | (u8::from(node.executable) * 4)
            | (u8::from(node.redirect_node.is_some()) * 8)
            | (u8::from(suggestion.is_some()) * 16);
        flags.encode(&mut *out)?;
        node.children.encode(&mut *out)?;
        if let Some(target) = node.redirect_node {
            target.encode(&mut *out)?;
        }
        match node.data {
            NodeData::Root => {}
            NodeData::Literal { name } => name.encode(&mut *out)?,
            NodeData::Argument { name, parser, .. } => {
                name.encode(&mut *out)?;
                let words = match parser {
                    Parser::String(StringArg::QuotablePhrase) => 1,
                    Parser::String(StringArg::GreedyPhrase) => 2,
                    _ => 0, // A single word.
                };
                if table.protocol < V1_19 {
                    "brigadier:string".encode(&mut *out)?;
                } else if table.protocol >= V26_4 && words != 0 {
                    // 26.4 split the string argument into one type for each kind.
                    VarInt(if words == 1 {
                        QUOTED_STRING
                    } else {
                        GREEDY_STRING
                    })
                    .encode(&mut *out)?;
                } else {
                    VarInt(table.string_parser).encode(&mut *out)?;
                }
                if table.protocol < V26_4 {
                    VarInt(words).encode(&mut *out)?;
                }
                if let Some(suggestion) = suggestion.filter(|_| table.protocol >= V26_4) {
                    // 26.4 numbers them, and lost the recipe and biome lists.
                    VarInt(match suggestion {
                        Suggestion::AvailableSounds => 1,
                        Suggestion::SummonableEntities => 2,
                        _ => 0, // Ask the server.
                    })
                    .encode(&mut *out)?;
                } else if let Some(suggestion) = suggestion {
                    match suggestion {
                        Suggestion::AskServer => "minecraft:ask_server",
                        Suggestion::AllRecipes => "minecraft:all_recipes",
                        Suggestion::AvailableSounds => "minecraft:available_sounds",
                        Suggestion::AvailableBiomes => "minecraft:available_biomes",
                        Suggestion::SummonableEntities => "minecraft:summonable_entities",
                    }
                    .encode(&mut *out)?;
                }
            }
        }
    }
    packet.root_index.encode(out)
}
