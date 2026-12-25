//! The translation that 1.8 and the releases from 1.9 have in common: all that
//! is left once joining, moving, chunks and blocks are taken out.

use anyhow::Result;
use valence::client::ReceivedPacket;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::command_tree_s2c::NodeData;
use valence::protocol::packets::play::*;
use valence::protocol::{Bounded, Decode, Encode, FixedBitSet, Packet, PacketEncoder, VarInt};

use super::super::{received, write};
use super::entities::{self, Entities};
use super::fx::Fx;
use super::table::*;
use super::tables::Out;
use super::ui::Ui;
use super::windows::Windows;

pub(in crate::net) struct Shared {
    table: &'static Table,
    pub windows: Windows,
    pub entities: Entities,
    ui: Ui,
    fx: Fx,
    keepalive: Option<u64>,
    /// The commands, for completing them on releases that ask the server to.
    commands: Option<CommandTreeS2c>,
}

impl Shared {
    pub fn new(table: &'static Table) -> Self {
        Self {
            table,
            windows: Windows::new(Some(table)),
            entities: Entities::new(table),
            ui: Ui::new(table),
            fx: Fx::new(table),
            keepalive: None,
            commands: None,
        }
    }

    pub fn clientbound(&mut self, frame: PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        self.translate(frame, encoder)?;
        self.windows.dig(encoder)
    }

    fn translate(&mut self, mut frame: PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        let table = self.table;
        entities::renumber(table, &mut frame)?;
        match frame.id {
            InventoryS2c::ID => self
                .windows
                .contents(frame.decode::<InventoryS2c<'_>>()?, encoder)?,
            ScreenHandlerSlotUpdateS2c::ID => self
                .windows
                .slot(frame.decode::<ScreenHandlerSlotUpdateS2c<'_>>()?, encoder)?,
            OpenScreenS2c::ID => self
                .windows
                .open(frame.decode::<OpenScreenS2c<'_>>()?, encoder)?,
            CloseScreenS2c::ID => {
                let p = frame.decode::<CloseScreenS2c>()?;
                self.windows.close(p.window_id);
                // Rustbed's window IDs are below 128, so the byte is a valid VarInt too.
                copy(table, encoder, Out::CloseWindow, &frame)?;
            }
            PlayerSpawnPositionS2c::ID => {
                let p = frame.decode::<PlayerSpawnPositionS2c>()?;
                table.write(encoder, Out::SpawnPosition, |out| {
                    if table.protocol >= V1_21_9 {
                        super::world::OVERWORLD.encode(&mut *out)?;
                    }
                    table.position(p.position, out)?;
                    if table.protocol >= V1_17 {
                        p.angle.encode(&mut *out)?;
                    }
                    if table.protocol >= V1_21_9 {
                        0f32.encode(out)?;
                    }
                    Ok(())
                })?;
            }
            KeepAliveS2c::ID if table.protocol < V1_12_2 => {
                let p = frame.decode::<KeepAliveS2c>()?;
                self.keepalive = Some(p.id);
                table.write(encoder, Out::KeepAlive, |out| {
                    VarInt(p.id as i32).encode(out)
                })?;
            }
            KeepAliveS2c::ID => copy(table, encoder, Out::KeepAlive, &frame)?,
            DisconnectS2c::ID => {
                let p = frame.decode::<DisconnectS2c<'_>>()?;
                table.write(encoder, Out::Disconnect, |out| table.text(&p.reason, out))?;
            }
            HealthUpdateS2c::ID => copy(table, encoder, Out::Health, &frame)?,
            GameStateChangeS2c::ID => copy(table, encoder, Out::GameEvent, &frame)?,
            PlayerAbilitiesS2c::ID => copy(table, encoder, Out::Abilities, &frame)?,
            // A slot is below 128, so the byte is a valid VarInt too.
            UpdateSelectedSlotS2c::ID => {
                let p = frame.decode::<UpdateSelectedSlotS2c>()?;
                self.windows.select(p.slot.into());
                copy(table, encoder, Out::HeldSlot, &frame)?;
            }
            CommandTreeS2c::ID if table.protocol < V1_13 => {
                self.commands = Some(frame.decode::<CommandTreeS2c>()?);
            }
            _ => {
                if !self.ui.packet(&frame, encoder)? && !self.fx.packet(&frame, encoder)? {
                    self.entities.packet(&frame, encoder)?;
                }
            }
        }
        Ok(())
    }

    /// The full keep-alive ID that a short one of an old client answers.
    pub fn answered(&mut self, id: i32) -> Option<u64> {
        let full = self.keepalive.filter(|full| *full as i32 == id)?;
        self.keepalive = None;
        Some(full)
    }

    /// Releases before 1.13 send what was typed and get the words that fit.
    pub fn complete(&self, text: &str, encoder: &mut PacketEncoder) -> Result<()> {
        let matching = self
            .commands
            .as_ref()
            .map_or_else(Vec::new, |commands| completions(commands, text));
        write(encoder, self.table.clientbound(Out::Suggestions)?, |out| {
            VarInt(matching.len() as i32).encode(&mut *out)?;
            matching
                .iter()
                .try_for_each(|word| word.as_str().encode(&mut *out))
        })
    }
}

fn completions(tree: &CommandTreeS2c, text: &str) -> Vec<String> {
    let Some(command) = text.strip_prefix('/') else {
        return Vec::new();
    };
    let node = |id: i32| {
        usize::try_from(id)
            .ok()
            .and_then(|id| tree.commands.get(id))
    };
    // A redirected command goes on with the children of its target.
    let children = |id: i32| {
        let id = node(id)
            .and_then(|node| node.redirect_node)
            .map_or(id, |target| target.0);
        node(id).map_or(&[][..], |node| &node.children[..])
    };
    let mut words: Vec<_> = command.split(' ').collect();
    let start = words.pop().unwrap_or_default();
    let first = words.is_empty();
    let mut current = tree.root_index.0;
    for word in words {
        let literal = |id: &VarInt| {
            matches!(
                node(id.0).map(|node| &node.data),
                Some(NodeData::Literal { name }) if name == word
            )
        };
        let argument = |id: &VarInt| {
            matches!(
                node(id.0).map(|node| &node.data),
                Some(NodeData::Argument { .. })
            )
        };
        let next = children(current);
        let Some(found) = next
            .iter()
            .find(|id| literal(id))
            .or_else(|| next.iter().find(|id| argument(id)))
        else {
            return Vec::new();
        };
        current = found.0;
    }
    let mut matching: Vec<_> = children(current)
        .iter()
        .filter_map(|id| match &node(id.0)?.data {
            NodeData::Literal { name } if name.starts_with(start) => Some(if first {
                format!("/{name}")
            } else {
                name.clone()
            }),
            _ => None,
        })
        .collect();
    matching.sort_unstable();
    matching
}

pub(in crate::net) fn run(command: &str) -> CommandExecutionC2s<'_> {
    CommandExecutionC2s {
        command: Bounded(command),
        timestamp: 0,
        salt: 0,
        argument_signatures: Vec::new(),
        message_count: VarInt(0),
        acknowledgement: FixedBitSet([0; 3]),
    }
}

/// A line typed into the chat: a command, or a message that the game reads as
/// Valence's `ChatMessageEvent`.
pub(in crate::net) fn said(text: &str) -> Result<ReceivedPacket> {
    match text.strip_prefix('/') {
        Some(command) => received(&run(command)),
        None => received(&ChatMessageC2s {
            message: Bounded(text),
            timestamp: 0,
            salt: 0,
            signature: None,
            message_count: VarInt(0),
            acknowledgement: FixedBitSet([0; 3]),
        }),
    }
}

/// An old client's report of whether it flies.
pub(in crate::net) fn flying(body: &mut &[u8]) -> Result<ReceivedPacket> {
    let flying = u8::decode(body)? & 2;
    let mut packet = received(&UpdatePlayerAbilitiesC2s::StopFlying)?;
    packet.body = bytes::Bytes::copy_from_slice(&[flying]);
    Ok(packet)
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

#[cfg(test)]
mod tests {
    use valence::protocol::packets::play::command_tree_s2c::Node;

    use super::*;

    #[test]
    fn completes_words_from_the_command_tree() {
        let literal = |name: &str, children: &[i32]| Node {
            data: NodeData::Literal { name: name.into() },
            executable: true,
            children: children.iter().map(|&id| VarInt(id)).collect(),
            redirect_node: None,
        };
        let tree = CommandTreeS2c {
            commands: vec![
                Node {
                    data: NodeData::Root,
                    executable: false,
                    children: vec![VarInt(1), VarInt(2)],
                    redirect_node: None,
                },
                literal("play", &[3]),
                literal("lobby", &[]),
                literal("solo", &[]),
            ],
            root_index: VarInt(0),
        };
        assert_eq!(completions(&tree, "/"), ["/lobby", "/play"]);
        assert_eq!(completions(&tree, "/pl"), ["/play"]);
        assert_eq!(completions(&tree, "/play s"), ["solo"]);
        assert!(completions(&tree, "hello").is_empty());
    }
}
