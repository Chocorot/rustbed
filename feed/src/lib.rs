//! What Rustbed tells a program that plays bots, and what that answers.
//!
//! The program is an extension of Rustgate that needs `rustbed` and connects to its
//! service [`SERVICE`]. After the first line, which says who it is, each side sends
//! lines of JSON: [`ToBots`] and [`FromBots`]. `docs/feed.md` of Rustbed describes how
//! the two work together.
//!
//! - Ticks are those of the server, 20 in a second.
//! - Places are in blocks, and speeds in blocks per tick.
//! - Blocks and items are numbers, and packets are bytes, all as in Minecraft 1.20.1
//!   (protocol 763).
//! - Players, mobs, things that fly and matches have an `id`. It means nothing by itself,
//!   and is not used again for long after.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What Rustbed calls the service. The number grows when programs for the old one would
/// no longer work.
pub const SERVICE: &str = "rustbed.bots/1";

/// How often [`Round::piles`] comes, in ticks.
pub const PILES: i64 = 4;

/// A block, or the corner of a box of them.
pub type Cell = [i32; 3];
pub type Point = [f64; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToBots {
    /// The rules of matches, as in `gameplay.toml`. They come first, and again when the
    /// host changes them.
    Rules(Value),
    /// A shop that a round will name.
    Shop(Shop),
    /// A map that a round will name.
    Map(Box<Map>),
    Frame(Frame),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromBots {
    Answer(Answer),
}

/// What keepers sell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shop {
    pub id: u32,
    /// Everything in `shop.toml`, also what the host left out.
    pub shop: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Map {
    pub id: u32,
    pub name: String,
    pub title: String,
    /// The place of a base in this list is the number of its team.
    pub bases: Vec<Base>,
    pub generators: Vec<Generator>,
    /// Where players wait. All blocks in it are gone once the match starts.
    pub waiting: Box3,
    /// Nobody can build outside of this.
    pub build: Box3,
    /// Below this height a player dies.
    pub void_height: f64,
    /// Where nobody can build.
    pub zones: Vec<Zone>,
    /// This far around a bed it is allowed all the same.
    pub bed_free: i32,
    pub sections: Vec<Section>,
}

/// A box of blocks, including both corners.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Box3 {
    pub min: Cell,
    pub max: Cell,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Base {
    /// The color of the team, such as `red`.
    pub color: String,
    pub spawn: Point,
    pub yaw: f32,
    /// The two blocks of the bed: the foot and the head.
    pub bed: [Cell; 2],
    /// The keeper of the shop, and the one for upgrades.
    pub shop: Cell,
    pub upgrades: Cell,
    /// Where iron and gold appear.
    pub forges: Vec<Cell>,
    pub team_chest: Cell,
    pub ender_chest: Cell,
}

/// A generator of diamonds or emeralds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Generator {
    pub at: Cell,
    pub item: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub at: Cell,
    /// In a circle, and as far up and down.
    pub radius: i32,
}

/// 16 blocks a side. What is in no section is air.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Its lowest corner, divided by 16.
    pub at: Cell,
    /// A block and how often it follows, in turn. `x` runs first, then `z`, then `y`.
    pub runs: Vec<u16>,
}

impl Section {
    pub fn pack(at: Cell, blocks: impl IntoIterator<Item = u16>) -> Self {
        let mut runs: Vec<u16> = Vec::new();
        for block in blocks {
            match runs[..] {
                [.., last, ref mut count] if last == block => *count += 1,
                _ => runs.extend([block, 1]),
            }
        }
        Self { at, runs }
    }

    /// The blocks one by one.
    pub fn blocks(&self) -> impl Iterator<Item = u16> + '_ {
        let (runs, _) = self.runs.as_chunks();
        let blocks = |&[block, count]: &[u16; 2]| std::iter::repeat_n(block, count.into());
        runs.iter().flat_map(blocks)
    }
}

/// What a tick has left behind. Answer it before the next one, in about 40 ms. Rustbed
/// does not wait: a late answer counts one tick later.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// The tick that is about to come.
    pub tick: i64,
    /// Every bot that is on the server. One that is no longer here has left.
    pub bots: Vec<Bot>,
    /// The matches that they are in.
    pub rounds: Vec<Round>,
}

/// A bot, as its client would know about itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bot {
    pub id: u64,
    /// Only in its first frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joins: Option<Joins>,
    /// The `id` of its match, and its team there once that has started.
    pub round: Option<u64>,
    pub team: Option<usize>,
    pub life: Life,
    pub health: f32,
    /// Everything that it carries, after a change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bag: Option<Vec<Stack>>,
    /// Goes along with every click in a window.
    pub window_state: i32,
    pub effects: Vec<Effect>,
    pub gear: Gear,
    /// The packets of the last tick, as far as a bot has a use for them.
    pub told: Vec<Told>,
}

/// Who somebody wants to play against.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joins {
    pub name: String,
    /// `noob`, `pro` or `youtuber`.
    pub level: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Life {
    /// In the lobby or on the way somewhere. It cannot do anything.
    #[default]
    Away,
    /// In a match that has not started.
    Waiting,
    Alive,
    /// Dead for a moment.
    Dead,
    /// Dead for good.
    Out,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stack {
    pub slot: u16,
    pub item: u16,
    pub count: i8,
    /// Its name, enchantments and so on, as NBT.
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "hex")]
    pub nbt: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Effect {
    /// The number of a potion effect.
    pub id: u8,
    /// From 1.
    pub level: u8,
}

/// What stays when a player dies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gear {
    /// 0 leather, 1 chain, 2 iron, 3 diamond.
    pub armor: u8,
    /// 0 without one, then 1 to 4.
    pub pickaxe: u8,
    pub axe: u8,
    pub shears: bool,
}

/// What the server said to a bot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    /// Put somewhere. Answer with the packets of a client: that it was accepted, and where
    /// the bot is now.
    Teleport {
        position: Point,
        yaw: f32,
        pitch: f32,
        /// Whether `x`, `y`, `z`, `yaw` and `pitch` are added to what is there.
        relative: [bool; 5],
        id: i32,
    },
    /// The speed from now on.
    Push(Point),
    /// An explosion, and what it adds to the speed.
    Blast {
        at: Point,
        push: Point,
    },
    Health(f32),
    /// A window has opened. The number goes along with every click in it.
    Opened(u8),
    Closed,
    /// The hotbar slot, from 0 to 8.
    Slot(u8),
    /// Hurt from this side: degrees, as a client tilts its view.
    Tilt(f32),
    Sound {
        name: String,
        at: Point,
        volume: f32,
    },
    /// Somebody else broke the block here.
    Broke(Cell),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Round {
    pub id: u64,
    /// Only in its first frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub begins: Option<Begins>,
    /// The tick in which it started, while it is being played.
    pub started: Option<i64>,
    pub teams: Vec<Team>,
    /// Who and what moves in it, and the bots themselves.
    pub figures: Vec<Figure>,
    /// Those who sell, who never move.
    pub keepers: Vec<Keeper>,
    /// The items that lie around, every [`PILES`] ticks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piles: Option<Vec<Pile>>,
    /// The blocks that have changed since the last frame. In the first frame all that are
    /// not as on the map.
    pub blocks: Vec<(Cell, u16)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Begins {
    /// The `id` of a [`Map`] and of a [`Shop`] that have been sent before.
    pub map: u32,
    pub shop: u32,
    /// Whether the prices for teams count.
    pub team_prices: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Team {
    pub bed: bool,
    pub eliminated: bool,
    pub upgrades: Upgrades,
}

/// Levels are 0 without the upgrade.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upgrades {
    pub forge: u8,
    pub sharpness: bool,
    pub protection: u8,
    pub haste: u8,
    pub heal_pool: bool,
    pub dragon_buff: bool,
    /// The next traps in order, by their place in the shop.
    pub traps: [Option<usize>; 3],
}

/// Somebody or something that moves, as every client is shown it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Figure {
    pub id: u64,
    /// The number in packets, to hit it.
    pub entity: i32,
    pub kind: Kind,
    /// Nobody is told whose a fireball is.
    pub team: Option<usize>,
    pub feet: Point,
    pub yaw: f32,
    pub pitch: f32,
    /// The item in the hand.
    pub held: u16,
    /// As in [`Gear`].
    pub armor: u8,
    pub health: f32,
    pub sneaking: bool,
    pub invisible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Player,
    Mob,
    Arrow,
    Fireball,
    Tnt,
    /// A pearl, an egg or a snowball.
    Thrown,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keeper {
    pub id: u64,
    /// The number in packets, to click at it.
    pub entity: i32,
    pub feet: Point,
}

/// Items of a kind that lie close together.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pile {
    pub item: u16,
    pub at: Point,
    pub count: u32,
}

/// What the bots do in the tick of a frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// The one of the frame.
    pub tick: i64,
    pub bots: Vec<Acts>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Acts {
    pub id: u64,
    /// In milliseconds, there and back. A hit allows for it as for that of a person.
    pub ping: i32,
    /// What its client sends, in order.
    pub packets: Vec<Packet>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Packet {
    pub id: i32,
    /// What comes after the id.
    #[serde(with = "hex")]
    pub body: Vec<u8>,
}

/// Bytes as text, two letters for each.
mod hex {
    use std::borrow::Cow;

    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    const DIGITS: &[u8; 16] = b"0123456789abcdef";

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        let digits = bytes.iter().flat_map(|byte| [byte >> 4, byte & 15]);
        let text: String = digits
            .map(|half| DIGITS[usize::from(half)] as char)
            .collect();
        serializer.serialize_str(&text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = Cow::<str>::deserialize(deserializer)?;
        let digits: Option<Vec<u32>> = text.chars().map(|digit| digit.to_digit(16)).collect();
        let digits = digits.filter(|digits| digits.len() % 2 == 0);
        let digits = digits.ok_or_else(|| D::Error::custom("bytes are two hex digits each"))?;
        let (pairs, _) = digits.as_chunks();
        let bytes = pairs.iter().map(|[high, low]| (high << 4 | low) as u8);
        Ok(bytes.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_the_same_on_the_other_side() {
        let third = 1.0 / 3.0;
        let bot = Bot {
            id: u64::MAX,
            joins: Some(Joins {
                name: "Pebble42".into(),
                level: "pro".into(),
            }),
            round: Some(4_294_967_301),
            team: None,
            life: Life::Waiting,
            health: 0.1,
            bag: Some(vec![Stack {
                slot: 36,
                item: 770,
                count: 1,
                nbt: vec![0, 10, 255],
            }]),
            window_state: -3,
            effects: vec![Effect { id: 1, level: 2 }],
            gear: Gear::default(),
            told: vec![
                Told::Push([third, -0.0, 1e-9]),
                Told::Closed,
                Told::Tilt(third as f32),
                Told::Broke([-1, 64, 9]),
            ],
        };
        let round = Round {
            id: 7,
            begins: None,
            started: Some(40),
            teams: vec![Team::default()],
            figures: Vec::new(),
            keepers: Vec::new(),
            piles: None,
            blocks: vec![([1, 2, 3], 9)],
        };
        let frame = ToBots::Frame(Frame {
            tick: 12,
            bots: vec![bot],
            rounds: vec![round],
        });
        let text = serde_json::to_string(&frame).unwrap();
        assert!(text.starts_with(r#"{"frame":{"tick":12,"#), "{text}");
        assert!(text.contains(r#""nbt":"000aff""#), "{text}");
        assert_eq!(serde_json::from_str::<ToBots>(&text).unwrap(), frame);

        let answer = r#"{"answer":{"tick":12,"bots":[{"id":1,"ping":100,"packets":[{"id":20,"body":"0aFF"}]}]}}"#;
        let FromBots::Answer(answer) = serde_json::from_str(answer).unwrap();
        assert_eq!(answer.bots[0].packets[0].body, [10, 255]);
        let wrong = r#"{"id":20,"body":"0aF"}"#;
        assert!(serde_json::from_str::<Packet>(wrong).is_err());
    }

    #[test]
    fn sections_are_packed_into_runs() {
        let blocks: Vec<u16> = (0..4096)
            .map(|at| if at < 4000 { 0 } else { at / 32 })
            .collect();
        let section = Section::pack([0, 4, -1], blocks.iter().copied());
        assert_eq!(section.runs[..4], [0, 4000, 125, 32]);
        assert!(section.blocks().eq(blocks));
    }
}
