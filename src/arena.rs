use valence::entity::{entity, villager::VillagerEntityBundle};
use valence::prelude::*;

pub const FLOOR: i32 = 64;
pub const VOID_HEIGHT: f64 = 45.0;
pub const LOBBY: [f64; 3] = [0.5, 65.0, 4.5];
/// How far from the middle players can build.
const REACH: i32 = 73;
/// Clients draw a chunk only once they have all eight chunks around it, and from
/// 1.18 on they do not draw players in other chunks either. So there is an empty
/// chunk around everything that players can reach.
const ARENA_CHUNKS: i32 = REACH / 16 + 2;
/// The view distance that shows an arena from one end to the other.
pub const MAX_VIEW: i8 = 2 * ARENA_CHUNKS as i8;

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

    pub fn bases(self) -> impl Iterator<Item = Base> {
        let offsets = [
            (0, -60),
            (43, -43),
            (60, 0),
            (43, 43),
            (0, 60),
            (-43, 43),
            (-60, 0),
            (-43, -43),
        ];
        offsets
            .into_iter()
            .step_by(8 / self.team_count())
            .enumerate()
            .map(|(index, (x, z))| Base { index, x, z })
    }

    pub fn base(self, team: usize) -> Base {
        self.bases().nth(team).expect("team belongs to this mode")
    }
}

#[derive(Clone, Copy)]
pub struct Base {
    pub index: usize,
    x: i32,
    z: i32,
}

impl Base {
    pub fn name(self) -> &'static str {
        [
            "Red", "Blue", "Green", "Yellow", "Aqua", "White", "Pink", "Gray",
        ][self.index]
    }

    pub fn wool(self) -> (ItemKind, BlockState) {
        [
            (ItemKind::RedWool, BlockState::RED_WOOL),
            (ItemKind::BlueWool, BlockState::BLUE_WOOL),
            (ItemKind::LimeWool, BlockState::LIME_WOOL),
            (ItemKind::YellowWool, BlockState::YELLOW_WOOL),
            (ItemKind::CyanWool, BlockState::CYAN_WOOL),
            (ItemKind::WhiteWool, BlockState::WHITE_WOOL),
            (ItemKind::PinkWool, BlockState::PINK_WOOL),
            (ItemKind::GrayWool, BlockState::GRAY_WOOL),
        ][self.index]
    }

    pub fn spawn(self) -> [f64; 3] {
        [
            f64::from(self.x) + 0.5,
            f64::from(FLOOR + 1),
            f64::from(self.z) + 0.5,
        ]
    }

    pub fn shop(self, upgrades: bool) -> BlockPos {
        BlockPos::new(
            self.x + if upgrades { 4 } else { -4 },
            FLOOR + 1,
            self.z + 2,
        )
    }

    pub fn forge(self) -> BlockPos {
        BlockPos::new(self.x, FLOOR + 1, self.z - 3)
    }

    pub fn bed(self) -> [BlockPos; 2] {
        [
            BlockPos::new(self.x + 3, FLOOR + 1, self.z - 3),
            BlockPos::new(self.x + 3, FLOOR + 1, self.z - 4),
        ]
    }

    pub fn restore_bed(self, layer: &mut ChunkLayer) {
        let [foot, head] = self.bed();
        let state = BlockState::RED_BED.set(PropName::Facing, PropValue::North);
        layer.set_block(foot, state.set(PropName::Part, PropValue::Foot));
        layer.set_block(head, state.set(PropName::Part, PropValue::Head));
    }
}

#[derive(Clone, Copy, Component)]
pub enum Npc {
    Queue(Mode),
    Shop { team: usize, upgrades: bool },
}

#[derive(Resource)]
pub struct Layers {
    pub lobby: Entity,
    pub arenas: [Entity; 5],
}

pub fn setup(
    mut commands: Commands,
    server: Res<Server>,
    dimensions: Res<DimensionTypeRegistry>,
    biomes: Res<BiomeRegistry>,
) {
    let new_layer = |radius: i32| {
        let mut layer = LayerBundle::new(ident!("overworld"), &dimensions, &biomes, &server);
        for x in -radius..radius {
            for z in -radius..radius {
                layer.chunk.insert_chunk([x, z], UnloadedChunk::new());
            }
        }
        layer
    };
    let mut lobby = new_layer(2);
    island(&mut lobby.chunk, 0, 0, 13, BlockState::STONE_BRICKS);
    let lobby = commands.spawn(lobby).id();
    for mode in Mode::ALL {
        npc(
            &mut commands,
            lobby,
            BlockPos::new((mode.index() as i32 - 2) * 4, FLOOR + 1, 0),
            mode.name(),
            Npc::Queue(mode),
        );
    }
    let arenas = Mode::ALL.map(|mode| {
        let mut layer = new_layer(ARENA_CHUNKS);
        island(&mut layer.chunk, 0, 0, 13, BlockState::STONE_BRICKS);
        for (pos, item, _, _) in neutral_generators(mode) {
            let (radius, surface) = if item == ItemKind::Diamond {
                (5, BlockState::STONE_BRICKS)
            } else {
                (0, BlockState::EMERALD_BLOCK)
            };
            if radius > 0 {
                island(&mut layer.chunk, pos.x, pos.z, radius, surface);
            }
            layer.chunk.set_block(
                [pos.x, FLOOR, pos.z],
                if item == ItemKind::Diamond {
                    BlockState::DIAMOND_BLOCK
                } else {
                    surface
                },
            );
        }
        for base in mode.bases() {
            island(
                &mut layer.chunk,
                base.x,
                base.z,
                8,
                BlockState::SMOOTH_STONE,
            );
            for x in -5..=5 {
                layer
                    .chunk
                    .set_block([base.x + x, FLOOR, base.z + 5], base.wool().1);
            }
            let forge = base.forge();
            layer
                .chunk
                .set_block([forge.x, FLOOR, forge.z], BlockState::GOLD_BLOCK);
            base.restore_bed(&mut layer.chunk);
        }
        let layer = commands.spawn(layer).id();
        for base in mode.bases() {
            for (upgrades, name) in [(false, "Item Shop"), (true, "Team Upgrades")] {
                npc(
                    &mut commands,
                    layer,
                    base.shop(upgrades),
                    name,
                    Npc::Shop {
                        team: base.index,
                        upgrades,
                    },
                );
            }
        }
        layer
    });
    commands.insert_resource(Layers { lobby, arenas });
}

pub fn neutral_generators(mode: Mode) -> impl Iterator<Item = (BlockPos, ItemKind, i64, i8)> {
    let diamond_sites = match mode.team_count() {
        8 => [(22, -48), (48, 22), (-22, 48), (-48, -22)],
        4 => [(28, -28), (28, 28), (-28, 28), (-28, -28)],
        _ => [(22, -30), (-22, -30), (22, 30), (-22, 30)],
    };
    diamond_sites
        .into_iter()
        .map(|(x, z)| (BlockPos::new(x, FLOOR + 1, z), ItemKind::Diamond, 600, 8))
        .chain(
            [(-5, 0), (5, 0)]
                .into_iter()
                .map(|(x, z)| (BlockPos::new(x, FLOOR + 1, z), ItemKind::Emerald, 1_200, 4)),
        )
}

fn npc(commands: &mut Commands, layer: Entity, pos: BlockPos, name: &str, npc: Npc) {
    commands.spawn((
        VillagerEntityBundle {
            position: Position::new(feet(pos)),
            layer: EntityLayerId(layer),
            entity_custom_name: entity::CustomName(Some(name.to_owned().into_text())),
            entity_name_visible: entity::NameVisible(true),
            entity_silent: entity::Silent(true),
            ..Default::default()
        },
        npc,
    ));
}

fn island(layer: &mut ChunkLayer, x: i32, z: i32, radius: i32, surface: BlockState) {
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            if dx.abs() + dz.abs() <= radius + radius / 2 {
                layer.set_block([x + dx, FLOOR, z + dz], surface);
                layer.set_block([x + dx, FLOOR - 1, z + dz], BlockState::COBBLESTONE);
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

pub fn buildable(pos: BlockPos) -> bool {
    pos.x.abs() <= REACH && pos.z.abs() <= REACH && (58..=82).contains(&pos.y)
}
