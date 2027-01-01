//! Words, colors and numbers as players read them, for every screen.

pub use rustgate_sdk::format::*;
use valence::protocol::packets::play::team_s2c::TeamColor as PacketColor;

use crate::arena::TeamColor;

/// The formatting code of a team's color.
pub fn code(color: TeamColor) -> char {
    match color {
        TeamColor::Red => 'c',
        TeamColor::Blue => '9',
        TeamColor::Green => 'a',
        TeamColor::Yellow => 'e',
        TeamColor::Aqua => 'b',
        TeamColor::White => 'f',
        TeamColor::Pink => 'd',
        TeamColor::Gray => '8',
    }
}

/// The color of a team, as it goes before a text.
pub fn color(color: TeamColor) -> String {
    format!("§{}", code(color))
}

/// The same color for a teams packet.
pub fn packet_color(color: TeamColor) -> PacketColor {
    match color {
        TeamColor::Red => PacketColor::Red,
        TeamColor::Blue => PacketColor::Blue,
        TeamColor::Green => PacketColor::BrightGreen,
        TeamColor::Yellow => PacketColor::Yellow,
        TeamColor::Aqua => PacketColor::Cyan,
        TeamColor::White => PacketColor::White,
        TeamColor::Pink => PacketColor::Pink,
        TeamColor::Gray => PacketColor::DarkGray,
    }
}

/// "Red", in its color.
pub fn team(color: TeamColor) -> String {
    format!("§{}{}§r", code(color), color.name())
}
