//! The modes and teams, and the plain maps that are generated in code. The
//! server plays the maps in `maps/`; these remain for tests and as a last
//! resort.

use valence::prelude::*;

use crate::map::{Base, Bed, Blocks, Chunks, GeneratorSite, Map, Region, Zone};
use crate::maps::places::{BoardPlace, NpcPlace, Places, Shows, Spot, LIFT};
use crate::maps::Lobby;

pub const FLOOR: i32 = 64;
pub const VOID_HEIGHT: f64 = 45.0;
pub const LOBBY: [f64; 3] = [0.5, 65.0, 4.5];
/// The height of the platform that queued players wait on.
const WAITING_FLOOR: i32 = 100;
const WAITING_RADIUS: i32 = 6;
/// How far from the middle players can build on a generated map.
const REACH: i32 = 73;
/// The most chunks that a client is sent in each direction. A map no wider than
/// this is seen from one end to the other; `map check` reports wider ones.
pub const MAX_VIEW: i8 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Solo,
    Doubles,
    Threes,
    Fours,
    FourVsFour,
}

impl Mode {
    pub const ALL: [Self; 5] = [
        Self::Solo,
        Self::Doubles,
        Self::Threes,
        Self::Fours,
        Self::FourVsFour,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Solo => "Solo",
            Self::Doubles => "Doubles",
            Self::Threes => "3v3v3v3",
            Self::Fours => "4v4v4v4",
            Self::FourVsFour => "4v4",
        }
    }

    pub fn command(self) -> &'static str {
        match self {
            Self::Solo => "bedwars_eight_one",
            Self::Doubles => "bedwars_eight_two",
            Self::Threes => "bedwars_four_three",
            Self::Fours => "bedwars_four_four",
            Self::FourVsFour => "bedwars_two_four",
        }
    }

    /// What players type for a mode.
    pub fn short(self) -> &'static str {
        match self {
            Self::Solo => "solo",
            Self::Doubles => "doubles",
            Self::Threes => "3s",
            Self::Fours => "4s",
            Self::FourVsFour => "4v4",
        }
    }

    /// Every word for a mode: the short ones, and those of Hypixel.
    pub fn words() -> Vec<&'static str> {
        let short = Self::ALL.iter().map(|mode| mode.short());
        short
            .chain(Self::ALL.iter().map(|mode| mode.command()))
            .collect()
    }

    /// A mode by one of its words, or by the name that players see.
    pub fn find(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::ALL.into_iter().find(|mode| {
            let words = [mode.short(), mode.command(), mode.name()];
            words.iter().any(|word| word.eq_ignore_ascii_case(text))
        })
    }

    pub fn team_size(self) -> usize {
        match self {
            Self::Solo => 1,
            Self::Doubles => 2,
            Self::Threes => 3,
            Self::Fours | Self::FourVsFour => 4,
        }
    }

    pub fn team_count(self) -> usize {
        match self {
            Self::Solo | Self::Doubles => 8,
            Self::Threes | Self::Fours => 4,
            Self::FourVsFour => 2,
        }
    }

    pub fn capacity(self) -> usize {
        self.team_count() * self.team_size()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamColor {
    Red,
    Blue,
    Green,
    Yellow,
    Aqua,
    White,
    Pink,
    Gray,
}

impl TeamColor {
    pub const ALL: [Self; 8] = [
        Self::Red,
        Self::Blue,
        Self::Green,
        Self::Yellow,
        Self::Aqua,
        Self::White,
        Self::Pink,
        Self::Gray,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Blue => "Blue",
            Self::Green => "Green",
            Self::Yellow => "Yellow",
            Self::Aqua => "Aqua",
            Self::White => "White",
            Self::Pink => "Pink",
            Self::Gray => "Gray",
        }
    }

    pub fn wool(self) -> (ItemKind, BlockState) {
        match self {
            Self::Red => (ItemKind::RedWool, BlockState::RED_WOOL),
            Self::Blue => (ItemKind::BlueWool, BlockState::BLUE_WOOL),
            Self::Green => (ItemKind::LimeWool, BlockState::LIME_WOOL),
            Self::Yellow => (ItemKind::YellowWool, BlockState::YELLOW_WOOL),
            Self::Aqua => (ItemKind::CyanWool, BlockState::CYAN_WOOL),
            Self::White => (ItemKind::WhiteWool, BlockState::WHITE_WOOL),
            Self::Pink => (ItemKind::PinkWool, BlockState::PINK_WOOL),
            Self::Gray => (ItemKind::GrayWool, BlockState::GRAY_WOOL),
        }
    }
}

/// The maps that are built in: one for each number of teams.
pub fn maps() -> Vec<Map> {
    vec![
        generate(
            "eight",
            &[Mode::Solo, Mode::Doubles],
            &[(22, -48), (48, 22), (-22, 48), (-48, -22)],
        ),
        generate(
            "four",
            &[Mode::Threes, Mode::Fours],
            &[(28, -28), (28, 28), (-28, 28), (-28, -28)],
        ),
        generate(
            "two",
            &[Mode::FourVsFour],
            &[(22, -30), (-22, -30), (22, 30), (-22, 30)],
        ),
    ]
}

fn generate(name: &str, modes: &[Mode], diamonds: &[(i32, i32)]) -> Map {
    const ISLANDS: [(i32, i32); 8] = [
        (0, -60),
        (43, -43),
        (60, 0),
        (43, 43),
        (0, 60),
        (-43, 43),
        (-60, 0),
        (-43, -43),
    ];
    let mut blocks = Blocks::default();
    island(&mut blocks, 0, 0, 13, BlockState::STONE_BRICKS);
    let mut generators = Vec::new();
    for &(x, z) in diamonds {
        island(&mut blocks, x, z, 5, BlockState::STONE_BRICKS);
        blocks.set([x, FLOOR, z], BlockState::DIAMOND_BLOCK);
        generators.push(GeneratorSite {
            pos: BlockPos::new(x, FLOOR + 1, z),
            item: ItemKind::Diamond,
        });
    }
    for x in [-5, 5] {
        blocks.set([x, FLOOR, 0], BlockState::EMERALD_BLOCK);
        generators.push(GeneratorSite {
            pos: BlockPos::new(x, FLOOR + 1, 0),
            item: ItemKind::Emerald,
        });
    }

    let teams = modes[0].team_count();
    let mut zones = Vec::new();
    let bases: Vec<_> = ISLANDS
        .into_iter()
        .step_by(ISLANDS.len() / teams)
        .zip(TeamColor::ALL)
        .enumerate()
        .map(|(index, ((x, z), color))| {
            let base = base(index, color, x, z);
            island(&mut blocks, x, z, 8, BlockState::SMOOTH_STONE);
            for dx in -5..=5 {
                blocks.set([x + dx, FLOOR, z + 5], color.wool().1);
            }
            blocks.set([x, FLOOR, z - 3], BlockState::GOLD_BLOCK);
            let bed = BlockState::RED_BED.set(PropName::Facing, base.bed.facing);
            blocks.set(base.bed.foot, bed.set(PropName::Part, PropValue::Foot));
            blocks.set(base.bed.head, bed.set(PropName::Part, PropValue::Head));
            let spawn = BlockPos::from(DVec3::from(base.spawn));
            for site in [base.shop, base.upgrades, base.forge, spawn] {
                zones.push(Zone {
                    at: site,
                    radius: 0,
                });
            }
            base
        })
        .collect();

    Map {
        name: name.into(),
        title: name.into(),
        author: String::new(),
        modes: modes.to_vec(),
        bases,
        generators,
        waiting_spawn: [0.5, f64::from(WAITING_FLOOR + 1), 0.5],
        waiting_area: waiting_platform(&mut blocks),
        spectator_spawn: [0.5, f64::from(FLOOR + 16), 0.5],
        build: Region {
            min: BlockPos::new(-REACH, 58, -REACH),
            max: BlockPos::new(REACH, 82, REACH),
        },
        void_height: VOID_HEIGHT,
        zones,
        bed_free: 0,
        rates: Default::default(),
        places: Default::default(),
        blocks,
        block_entities: Default::default(),
        chunks: Chunks::default(),
    }
}

fn base(index: usize, color: TeamColor, x: i32, z: i32) -> Base {
    let at = |dx, dz| BlockPos::new(x + dx, FLOOR + 1, z + dz);
    let spawn = [f64::from(x) + 0.5, f64::from(FLOOR + 1), f64::from(z) + 0.5];
    Base {
        index,
        color,
        spawn,
        // Towards the middle.
        yaw: spawn[0].atan2(-spawn[2]).to_degrees() as f32,
        bed: Bed {
            foot: at(3, -3),
            head: at(3, -4),
            facing: PropValue::North,
        },
        shop: at(-4, 2),
        upgrades: at(4, 2),
        forge: at(0, -3),
        extra_forges: Vec::new(),
        shop_yaw: 0.0,
        upgrades_yaw: 0.0,
        team_chest: at(-3, -2),
        ender_chest: at(-3, -4),
    }
}

/// A floor with a low rim, high above the middle of the arena.
fn waiting_platform(blocks: &mut Blocks) -> Region {
    let range = -WAITING_RADIUS..=WAITING_RADIUS;
    for x in range.clone() {
        for z in range.clone() {
            blocks.set([x, WAITING_FLOOR, z], BlockState::SMOOTH_STONE);
            if x.abs() == WAITING_RADIUS || z.abs() == WAITING_RADIUS {
                blocks.set([x, WAITING_FLOOR + 1, z], BlockState::STONE_BRICKS);
            }
        }
    }
    Region {
        min: BlockPos::new(-WAITING_RADIUS, WAITING_FLOOR, -WAITING_RADIUS),
        max: BlockPos::new(WAITING_RADIUS, WAITING_FLOOR + 1, WAITING_RADIUS),
    }
}

/// The plain lobby, with a guide for each mode in a row.
pub fn lobby() -> Lobby {
    let mut blocks = Blocks::default();
    island(&mut blocks, 0, 0, 13, BlockState::STONE_BRICKS);
    let place = |x, z| feet(BlockPos::new(x, FLOOR + 1, z));
    let guides = Mode::ALL.map(|mode| {
        let at = place((mode.index() as i32 - 2) * 4, -3);
        NpcPlace::guide(mode, at, 0.0)
    });
    let boards = [
        (Shows::Wins, -8, -8),
        (Shows::FinalKills, 0, -8),
        (Shows::Level, 8, -8),
        (Shows::Own, 4, 4),
    ];
    let boards = boards.map(|(shows, x, z)| BoardPlace::new(shows, place(x, z) + DVec3::Y * LIFT));
    Lobby {
        name: "lobby".into(),
        spawn: LOBBY,
        yaw: 0.0,
        void_height: VOID_HEIGHT,
        places: Places {
            spawn: Some(Spot {
                at: LOBBY.into(),
                yaw: 0.0,
            }),
            npcs: guides.to_vec(),
            boards: boards.to_vec(),
            ..Default::default()
        },
        blocks,
        block_entities: Default::default(),
        chunks: Chunks::default(),
    }
}

fn island(blocks: &mut Blocks, x: i32, z: i32, radius: i32, surface: BlockState) {
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            if dx.abs() + dz.abs() <= radius + radius / 2 {
                blocks.set([x + dx, FLOOR, z + dz], surface);
                blocks.set([x + dx, FLOOR - 1, z + dz], BlockState::COBBLESTONE);
            }
        }
    }
}

pub fn center(pos: BlockPos) -> DVec3 {
    feet(pos) + DVec3::Y * 0.5
}

pub fn feet(pos: BlockPos) -> DVec3 {
    DVec3::new(
        f64::from(pos.x) + 0.5,
        f64::from(pos.y),
        f64::from(pos.z) + 0.5,
    )
}
