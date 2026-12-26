//! The translation that 1.8 and the releases from 1.9 have in common: all that
//! is left once joining, moving, chunks and blocks are taken out.

use anyhow::Result;
use valence::client::ReceivedPacket;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::*;
use valence::protocol::{Bounded, Decode, Encode, FixedBitSet, Packet, PacketEncoder, VarInt};

use super::super::received;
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
            CustomPayloadS2c::ID => {
                let p = frame.decode::<CustomPayloadS2c<'_>>()?;
                let old = table.protocol < V1_13 && p.channel.as_str() == "minecraft:brand";
                table.write(encoder, Out::Payload, |out| {
                    if old { "MC|Brand" } else { p.channel.as_str() }.encode(&mut *out)?;
                    p.data.encode(out)
                })?;
            }
            // Older clients ask about every word instead.
            CommandTreeS2c::ID if table.protocol < V1_13 => {}
            CommandSuggestionsS2c::ID => self.suggestions(&frame, encoder)?,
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

    /// The answer to Tab. Releases before 1.13 want whole words, with the slash
    /// of a command, and put them over the last one.
    fn suggestions(&self, frame: &PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        if self.table.protocol >= V1_13 {
            return copy(self.table, encoder, Out::Suggestions, frame);
        }
        let p = frame.decode::<CommandSuggestionsS2c<'_>>()?;
        let slash = if p.start.0 == 1 { "/" } else { "" };
        self.table.write(encoder, Out::Suggestions, |out| {
            VarInt(p.matches.len() as i32).encode(&mut *out)?;
            p.matches
                .iter()
                .try_for_each(|one| format!("{slash}{}", one.suggested_match).encode(&mut *out))
        })
    }
}

/// Tab on a release before 1.13, as the later ones ask.
pub(in crate::net) fn complete(text: &str) -> Result<ReceivedPacket> {
    received(&RequestCommandCompletionsC2s {
        transaction_id: VarInt(0),
        text: Bounded(text),
    })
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
