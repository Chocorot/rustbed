//! Words, colors and numbers as players read them, for every screen.

use std::time::{SystemTime, UNIX_EPOCH};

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

/// A line without its colors, for the console.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// What a player typed, made harmless: no formatting codes, no control
/// characters, single spaces and at most `limit` characters.
pub fn clean(text: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else if c.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        } else if !c.is_control() {
            out.push(c);
        }
    }
    let out: String = out.chars().take(limit).collect();
    out.trim_end().to_owned()
}

/// Minutes and seconds of a number of ticks, counting a started second.
pub fn clock(ticks: i64) -> String {
    let seconds = (ticks.max(0) + 19) / 20;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Seconds since 1970.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// Days since 1970, in UTC.
pub fn today() -> u64 {
    now() / 86_400
}

/// The year, month and day of a number of days since 1970.
pub fn date_of(days: u64) -> (u64, u64, u64) {
    // Howard Hinnant's civil calendar arithmetic, for days after 1970.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * part + 2) / 5 + 1;
    let month = if part < 10 { part + 3 } else { part - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_loses_codes_and_control_characters() {
        assert_eq!(clean("  §cred\u{7}  and\n§lbold ", 100), "red and bold");
        assert_eq!(clean("abcdef", 3), "abc");
        assert_eq!(clean("§", 9), "");
    }

    #[test]
    fn dates_and_clocks_are_right() {
        assert_eq!(date_of(0), (1970, 1, 1));
        assert_eq!(date_of(19_782), (2024, 2, 29));
        assert_eq!(clock(61 * 20), "1:01");
        assert_eq!(clock(1), "0:01");
    }
}
