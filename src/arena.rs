use valence::prelude::*;

pub const FLOOR: i32 = 64;
pub const LOBBY: [f64; 3] = [0.5, 88.0, 0.5];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Team {
    Amber,
    Violet,
}

impl Team {
    pub const ALL: [Self; 2] = [Self::Amber, Self::Violet];

    pub fn name(self) -> &'static str {
        match self {
            Self::Amber => "Amber",
            Self::Violet => "Violet",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Amber => 0,
            Self::Violet => 1,
        }
    }

    fn side(self) -> i32 {
        match self {
            Self::Amber => -1,
            Self::Violet => 1,
        }
    }

    pub fn spawn(self) -> [f64; 3] {
        [f64::from(self.side() * 23) + 0.5, f64::from(FLOOR + 1), 0.5]
    }

    pub fn shop(self) -> BlockPos {
        BlockPos::new(self.side() * 25, FLOOR, 3)
    }

    pub fn wool(self) -> (ItemKind, BlockState) {
        match self {
            Self::Amber => (ItemKind::OrangeWool, BlockState::ORANGE_WOOL),
            Self::Violet => (ItemKind::PurpleWool, BlockState::PURPLE_WOOL),
        }
    }

    pub fn bed(self) -> [BlockPos; 2] {
        [
            BlockPos::new(self.side() * 27, FLOOR + 1, -2),
            BlockPos::new(self.side() * 28, FLOOR + 1, -2),
        ]
    }

    pub fn restore_bed(self, layer: &mut ChunkLayer) {
        let state = match self {
            Self::Amber => BlockState::ORANGE_BED.set(PropName::Facing, PropValue::West),
            Self::Violet => BlockState::PURPLE_BED.set(PropName::Facing, PropValue::East),
        };
        let [foot, head] = self.bed();
        layer.set_block(foot, state.set(PropName::Part, PropValue::Foot));
        layer.set_block(head, state.set(PropName::Part, PropValue::Head));
    }
}

pub fn setup(
    mut commands: Commands,
    server: Res<Server>,
    dimensions: Res<DimensionTypeRegistry>,
    biomes: Res<BiomeRegistry>,
) {
    let mut layer = LayerBundle::new(ident!("overworld"), &dimensions, &biomes, &server);
    for x in -3..=2 {
        for z in -2..=1 {
            layer.chunk.insert_chunk([x, z], UnloadedChunk::new());
        }
    }

    island(&mut layer.chunk, 0, FLOOR, 6, BlockState::PRISMARINE);
    island(&mut layer.chunk, 0, 87, 5, BlockState::POLISHED_ANDESITE);

    for team in Team::ALL {
        let center = team.side() * 24;
        island(&mut layer.chunk, center, FLOOR, 6, BlockState::SMOOTH_STONE);
        for z in -4..=4 {
            layer
                .chunk
                .set_block([center + team.side() * 4, FLOOR, z], team.wool().1);
        }
        layer.chunk.set_block(team.shop(), BlockState::GOLD_BLOCK);
        layer
            .chunk
            .set_block([center, FLOOR, 3], BlockState::SEA_LANTERN);
        team.restore_bed(&mut layer.chunk);
    }
    layer
        .chunk
        .set_block([0, FLOOR, 0], BlockState::SEA_LANTERN);
    commands.spawn(layer);
}

fn island(layer: &mut ChunkLayer, x_center: i32, y: i32, radius: i32, surface: BlockState) {
    for x in -radius..=radius {
        for z in -radius..=radius {
            if x.abs() + z.abs() <= radius + 3 {
                layer.set_block([x_center + x, y, z], surface);
                layer.set_block([x_center + x, y - 1, z], BlockState::POLISHED_DEEPSLATE);
            }
        }
    }
}

pub fn center(pos: BlockPos) -> DVec3 {
    DVec3::new(
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
    )
}

pub fn buildable(pos: BlockPos) -> bool {
    (-40..=40).contains(&pos.x) && (-24..=24).contains(&pos.z) && (60..=77).contains(&pos.y)
}
