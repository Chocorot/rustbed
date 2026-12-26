//! Makes a `Map` out of the blocks and markers of a world, and says what is
//! missing or doubtful.

use std::collections::{HashSet, VecDeque};

use valence::prelude::*;

use super::check::{at, Findings, HIGHEST, LOWEST};
use super::markers::{self, Kind, Marker};
use super::meta::{self, Meta};
use super::places::Places;
use super::source::Source;
use crate::arena::{self, Mode, TeamColor};
use crate::map::{Base, Bed, Blocks, Chunks, GeneratorSite, Map, Region, Zone};

/// How far from its spawn a base's bed and chests may be.
const BASE_REACH: i64 = 32;
/// Bases whose spawns are this far apart cannot see each other.
const TOO_FAR: f64 = 200.0;
/// The most blocks a waiting platform may have.
const MAX_PLATFORM: usize = 20_000;

fn distance(a: BlockPos, b: BlockPos) -> i64 {
    let (x, y, z) = (
        i64::from(a.x - b.x),
        i64::from(a.y - b.y),
        i64::from(a.z - b.z),
    );
    x * x + y * y + z * z
}

/// The base that a place belongs to, among those within reach.
fn nearest(spawns: &[(TeamColor, BlockPos, f32)], pos: BlockPos) -> Option<usize> {
    (0..spawns.len())
        .map(|base| (distance(spawns[base].1, pos), base))
        .filter(|(distance, _)| *distance <= BASE_REACH * BASE_REACH)
        .min()
        .map(|(_, base)| base)
}

/// The teams with a spawn, in the order of the colors.
fn spawns(markers: &[Marker], findings: &mut Findings) -> Vec<(TeamColor, BlockPos, f32)> {
    let mut spawns: Vec<(TeamColor, BlockPos, f32)> = Vec::new();
    for marker in markers.iter().filter(|m| m.kind == Kind::Spawn) {
        let Some(color) = markers::team(&marker.detail) else {
            findings.warn(format!(
                "[spawn] at {} has no team color on its second line",
                at(marker.pos)
            ));
            continue;
        };
        match spawns.iter().find(|spawn| spawn.0 == color) {
            Some(first) => findings.warn(format!(
                "two [spawn] signs for {}: at {} and {}; the first is used",
                color.name(),
                at(first.1),
                at(marker.pos)
            )),
            None => spawns.push((color, marker.pos, marker.yaw)),
        }
    }
    spawns.sort_by_key(|spawn| spawn.0 as usize);
    spawns
}

/// The shop or upgrades keeper of each base.
fn keepers(
    kind: Kind,
    word: &str,
    spawns: &[(TeamColor, BlockPos, f32)],
    markers: &[Marker],
    blocks: &Blocks,
    findings: &mut Findings,
) -> Vec<(BlockPos, f32)> {
    let mut found = vec![None; spawns.len()];
    for marker in markers.iter().filter(|m| m.kind == kind) {
        // The team on the sign, or else the closest base.
        let base = match markers::team(&marker.detail) {
            Some(color) => spawns.iter().position(|spawn| spawn.0 == color),
            None => nearest(spawns, marker.pos),
        };
        match base {
            Some(base) if found[base].is_none() => {
                findings.stands(blocks, marker.pos, &format!("the {word} sign"), false);
                found[base] = Some((marker.pos, marker.yaw));
            }
            _ => findings.warn(format!(
                "the {word} sign at {} belongs to no base, or to one that has one",
                at(marker.pos)
            )),
        }
    }
    found
        .into_iter()
        .zip(spawns)
        .map(|(keeper, spawn)| {
            keeper.unwrap_or_else(|| {
                findings.error(format!("{} has no {word} sign", spawn.0.name()));
                (spawn.1, spawn.2)
            })
        })
        .collect()
}

/// Beds, chests and ender chests, each with the base it is closest to.
fn furniture(
    spawns: &[(TeamColor, BlockPos, f32)],
    blocks: &Blocks,
) -> [Vec<Vec<(BlockPos, BlockState)>>; 3] {
    let mut found: [Vec<Vec<_>>; 3] = std::array::from_fn(|_| vec![Vec::new(); spawns.len()]);
    for (pos, state) in blocks.iter() {
        let kind = state.to_kind();
        let which = if crate::game::blocks::is_bed(state) {
            if state.get(PropName::Part) != Some(PropValue::Foot) {
                continue;
            }
            0
        } else if matches!(kind, BlockKind::Chest | BlockKind::TrappedChest) {
            1
        } else if kind == BlockKind::EnderChest {
            2
        } else {
            continue;
        };
        if let Some(base) = nearest(spawns, pos) {
            found[which][base].push((pos, state));
        }
    }
    for kind in &mut found {
        for (base, list) in kind.iter_mut().enumerate() {
            list.sort_by_key(|&(pos, _)| (distance(spawns[base].1, pos), pos.x, pos.y, pos.z));
        }
    }
    found
}

fn bed_of((foot, state): (BlockPos, BlockState), blocks: &Blocks) -> Option<Bed> {
    let facing = state.get(PropName::Facing)?;
    let side = match facing {
        PropValue::North => Direction::North,
        PropValue::South => Direction::South,
        PropValue::West => Direction::West,
        _ => Direction::East,
    };
    let head = foot.get_in_direction(side);
    crate::game::blocks::is_bed(blocks.get(head)).then_some(Bed { foot, head, facing })
}

/// Says why a base has no bed: there may be one that another base has taken.
fn missing_bed(
    base: usize,
    spawns: &[(TeamColor, BlockPos, f32)],
    beds: &[Vec<(BlockPos, BlockState)>],
    findings: &mut Findings,
) {
    let (color, spawn, _) = spawns[base];
    let shared = beds
        .iter()
        .enumerate()
        .flat_map(|(owner, list)| list.iter().map(move |bed| (owner, bed.0)))
        .filter(|(_, pos)| distance(*pos, spawn) <= BASE_REACH * BASE_REACH)
        .min_by_key(|(_, pos)| distance(*pos, spawn));
    match shared {
        Some((owner, pos)) => findings.error(format!(
            "{} and {} share the bed at {}: each base needs its own",
            spawns[owner].0.name(),
            color.name(),
            at(pos)
        )),
        None => findings.error(format!(
            "{} has no bed within {BASE_REACH} blocks of its spawn at {}",
            color.name(),
            at(spawn)
        )),
    }
}

fn bases(markers: &[Marker], blocks: &Blocks, findings: &mut Findings) -> Vec<Base> {
    let spawns = spawns(markers, findings);
    if !(2..=8).contains(&spawns.len()) {
        findings.error(format!(
            "a map needs 2 to 8 teams, each with a [spawn] sign; this one has {}",
            spawns.len()
        ));
    }
    let shops = keepers(Kind::Shop, "[shop]", &spawns, markers, blocks, findings);
    let upgrades = keepers(
        Kind::Upgrades,
        "[upgrades]",
        &spawns,
        markers,
        blocks,
        findings,
    );
    let mut forges = vec![Vec::new(); spawns.len()];
    for marker in markers.iter().filter(|m| m.kind == Kind::Generator) {
        let base = match markers::team(&marker.detail) {
            Some(color) => spawns.iter().position(|spawn| spawn.0 == color),
            None => continue,
        };
        match base {
            Some(base) => forges[base].push(marker.pos),
            None => findings.warn(format!(
                "[generator] at {} is for a team without a [spawn]",
                at(marker.pos)
            )),
        }
    }
    let [beds, chests, ender_chests] = furniture(&spawns, blocks);
    let mut bases = Vec::new();
    for (index, &(color, pos, yaw)) in spawns.iter().enumerate() {
        findings.stands(blocks, pos, &format!("{}'s [spawn]", color.name()), true);
        if forges[index].is_empty() {
            findings.error(format!("{} has no [generator] sign", color.name()));
        }
        let bed = beds[index].first().and_then(|&bed| bed_of(bed, blocks));
        if bed.is_none() {
            missing_bed(index, &spawns, &beds, findings);
        } else if beds[index].len() > 1 {
            findings.warn(format!(
                "{} has {} beds near it: the closest to its spawn is used",
                color.name(),
                beds[index].len()
            ));
        }
        let chest = |list: &[Vec<(BlockPos, BlockState)>], what: &str, findings: &mut Findings| {
            list[index].first().map_or_else(
                || {
                    findings.warn(format!("{} has no {what} near its spawn", color.name()));
                    pos
                },
                |chest| chest.0,
            )
        };
        let forge = forges[index].first().copied().unwrap_or(pos);
        bases.push(Base {
            index,
            color,
            spawn: arena::feet(pos).into(),
            yaw,
            bed: bed.unwrap_or(Bed {
                foot: pos,
                head: pos,
                facing: PropValue::North,
            }),
            shop: shops[index].0,
            shop_yaw: shops[index].1,
            upgrades: upgrades[index].0,
            upgrades_yaw: upgrades[index].1,
            forge,
            extra_forges: forges[index].iter().skip(1).copied().collect(),
            team_chest: chest(&chests, "chest", findings),
            ender_chest: chest(&ender_chests, "ender chest", findings),
        });
    }
    bases
}

/// The diamond and emerald generators.
fn sites(markers: &[Marker], blocks: &Blocks, findings: &mut Findings) -> Vec<GeneratorSite> {
    let mut sites = Vec::new();
    for marker in markers.iter().filter(|m| m.kind == Kind::Generator) {
        let item = match marker.detail.trim().to_ascii_lowercase().as_str() {
            "diamond" | "diamonds" => ItemKind::Diamond,
            "emerald" | "emeralds" => ItemKind::Emerald,
            detail => {
                if markers::team(detail).is_none() {
                    findings.warn(format!(
                        "[generator] at {} needs a team, diamond or emerald on its second line",
                        at(marker.pos)
                    ));
                }
                continue;
            }
        };
        findings.stands(blocks, marker.pos, "a [generator]", false);
        sites.push(GeneratorSite {
            pos: marker.pos,
            item,
        });
    }
    for (item, word) in [
        (ItemKind::Diamond, "diamond"),
        (ItemKind::Emerald, "emerald"),
    ] {
        if sites.iter().all(|site| site.item != item) {
            findings.warn(format!("there is no {word} generator"));
        }
    }
    sites
}

fn bounds(positions: impl Iterator<Item = BlockPos>) -> Option<Region> {
    positions.fold(None, |region, pos| {
        let Region { min, max } = region.unwrap_or(Region { min: pos, max: pos });
        Some(Region {
            min: BlockPos::new(min.x.min(pos.x), min.y.min(pos.y), min.z.min(pos.z)),
            max: BlockPos::new(max.x.max(pos.x), max.y.max(pos.y), max.z.max(pos.z)),
        })
    })
}

/// The blocks that hang together with the one under the waiting sign: the
/// platform that disappears at the start. `None` if it is part of the map.
fn platform(blocks: &Blocks, sign: BlockPos) -> Option<HashSet<BlockPos>> {
    let start = (0..=4)
        .map(|down| BlockPos::new(sign.x, sign.y - down, sign.z))
        .find(|&pos| !blocks.get(pos).is_air())?;
    let mut found = HashSet::from([start]);
    let mut open = VecDeque::from([start]);
    while let Some(pos) = open.pop_front() {
        for (dx, dy, dz) in neighbours() {
            let next = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
            if !blocks.get(next).is_air() && found.insert(next) {
                // A platform that reaches far down stands on the map.
                if next.y < sign.y - 24 || found.len() > MAX_PLATFORM {
                    return None;
                }
                open.push_back(next);
            }
        }
    }
    Some(found)
}

fn neighbours() -> impl Iterator<Item = (i32, i32, i32)> {
    let steps = -1..=1;
    steps
        .clone()
        .flat_map(move |x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| (x, y, z))))
}

struct Waiting {
    spawn: [f64; 3],
    area: Region,
    /// The platform's blocks, which are not part of the arena.
    blocks: HashSet<BlockPos>,
}

/// The platform that the map brings, or a plain one above it.
fn waiting(markers: &[Marker], blocks: &mut Blocks, findings: &mut Findings) -> Waiting {
    if let Some(sign) = markers.iter().find(|m| m.kind == Kind::Waiting) {
        let spawn = arena::feet(sign.pos).into();
        let found = platform(blocks, sign.pos);
        if found.is_none() {
            findings.warn(format!(
                "the platform under [waiting] at {} is joined to the map, or missing: it \
                 will not disappear at the start",
                at(sign.pos)
            ));
        }
        let found = found.unwrap_or_default();
        let empty = Region {
            min: BlockPos::new(0, -1000, 0),
            max: BlockPos::new(-1, -1000, -1),
        };
        findings.stands(blocks, sign.pos, "the [waiting] sign", true);
        return Waiting {
            spawn,
            area: bounds(found.iter().copied()).unwrap_or(empty),
            blocks: found,
        };
    }
    findings.warn("there is no [waiting] sign: a plain platform is used");
    let whole = bounds(blocks.iter().map(|(pos, _)| pos));
    let (x, z, top) = whole.map_or((0, 0, 80), |whole| {
        let middle = |a: i32, b: i32| (a + b) / 2;
        (
            middle(whole.min.x, whole.max.x),
            middle(whole.min.z, whole.max.z),
            whole.max.y,
        )
    });
    let floor = (top + 20).min(HIGHEST - 4);
    let mut built = HashSet::new();
    for dx in -6..=6_i32 {
        for dz in -6..=6_i32 {
            let rim = dx.abs() == 6 || dz.abs() == 6;
            for (up, state) in [
                (0, Some(BlockState::SMOOTH_STONE)),
                (1, rim.then_some(BlockState::STONE_BRICKS)),
            ] {
                if let Some(state) = state {
                    let pos = BlockPos::new(x + dx, floor + up, z + dz);
                    blocks.set(pos, state);
                    built.insert(pos);
                }
            }
        }
    }
    Waiting {
        spawn: [f64::from(x) + 0.5, f64::from(floor + 1), f64::from(z) + 0.5],
        area: bounds(built.iter().copied()).expect("just built"),
        blocks: built,
    }
}

/// The box that players can build in, from the two corner signs or from the
/// blocks of the arena.
fn build_box(
    markers: &[Marker],
    blocks: &Blocks,
    platform: &HashSet<BlockPos>,
    bases: &[Base],
    findings: &mut Findings,
) -> Region {
    let corners: Vec<_> = markers
        .iter()
        .filter(|m| m.kind == Kind::Corner)
        .map(|m| m.pos)
        .collect();
    let spawn_y = |pick: fn(i32, i32) -> i32| {
        let heights = bases.iter().map(|base| base.spawn[1] as i32);
        heights.reduce(pick).unwrap_or(65)
    };
    let low = (spawn_y(i32::min) - 8).max(LOWEST);
    let high = (spawn_y(i32::max) + 24).min(HIGHEST);
    if let [a, b] = corners[..] {
        let mut region = bounds([a, b].into_iter()).expect("two corners");
        // Corners placed on the ground say nothing about heights.
        if region.max.y - region.min.y < 8 {
            (region.min.y, region.max.y) = (low, high);
        }
        region.min.y = region.min.y.max(LOWEST);
        region.max.y = region.max.y.min(HIGHEST);
        return region;
    }
    if !corners.is_empty() {
        findings.warn(format!(
            "there are {} [corner] signs: the build box needs exactly two",
            corners.len()
        ));
    } else {
        findings.warn("there are no [corner] signs: the build box is taken from the blocks");
    }
    let arena = blocks.iter().map(|(pos, _)| pos);
    let around = bounds(arena.filter(|pos| !platform.contains(pos)));
    let mut region = around.unwrap_or(Region {
        min: BlockPos::new(-32, 0, -32),
        max: BlockPos::new(32, 0, 32),
    });
    region.min = BlockPos::new(region.min.x - 4, low, region.min.z - 4);
    region.max = BlockPos::new(region.max.x + 4, high, region.max.z + 4);
    region
}

/// What older versions wrote into each `map.toml`: all modes that there were for
/// its number of bases, so it keeps no mode away.
const ALL_OF_OLD: [&[&str]; 3] = [
    &["bedwars_eight_one", "bedwars_eight_two"],
    &["bedwars_four_three", "bedwars_four_four"],
    &["bedwars_two_four"],
];

/// The modes of a map: those of its `map.toml`, if they suit the number of
/// bases, or else every mode that does.
fn modes(meta: &Meta, teams: usize, findings: &mut Findings) -> Vec<Mode> {
    let fitting = Mode::all().iter().copied();
    let fitting = fitting.filter(|mode| mode.team_count() == teams);
    let mut modes = Vec::new();
    let listed = meta.modes.as_slice();
    let listed = if ALL_OF_OLD.iter().any(|old| listed == *old) {
        &[]
    } else {
        listed
    };
    for text in listed {
        match Mode::find(text) {
            Some(mode) if mode.team_count() == teams => modes.push(mode),
            Some(mode) => findings.warn(format!(
                "map.toml lists {}, which needs {} bases, not {teams}",
                mode.name(),
                mode.team_count()
            )),
            None => findings.warn("map.toml lists a mode that does not exist"),
        }
    }
    modes.dedup();
    if modes.is_empty() {
        modes = fitting.collect();
    }
    modes
}

/// Checks that are about the whole arena rather than one marker.
fn check_shape(map: &Map, platform: &HashSet<BlockPos>, findings: &mut Findings) {
    let mut low = 0;
    let mut high = 0;
    let mut example = None;
    for (pos, _) in map.blocks.iter() {
        if pos.y < LOWEST || pos.y > HIGHEST {
            example = Some(pos);
            *(if pos.y < LOWEST { &mut low } else { &mut high }) += 1;
        }
    }
    if let Some(pos) = example {
        findings.warn(format!(
            "{low} blocks are below height {LOWEST} and {high} above {HIGHEST}, such as at \
             {}: 1.8 players do not see them",
            at(pos)
        ));
    }
    for base in &map.bases {
        let name = base.name();
        for (what, pos) in [
            ("spawn", BlockPos::from(DVec3::from(base.spawn))),
            ("bed", base.bed.foot),
            ("generator", base.forge),
        ] {
            if !map.build.contains(pos) {
                findings.warn(format!(
                    "{name}'s {what} at {} is outside the build box",
                    at(pos)
                ));
            }
        }
    }
    for site in &map.generators {
        if !map.build.contains(site.pos) {
            findings.warn(format!(
                "the generator at {} is outside the build box",
                at(site.pos)
            ));
        }
    }
    for (index, base) in map.bases.iter().enumerate() {
        for other in &map.bases[index + 1..] {
            let apart = DVec3::from(base.spawn).distance(DVec3::from(other.spawn));
            if apart > TOO_FAR {
                findings.warn(format!(
                    "{} and {} are {apart:.0} blocks apart, more than {TOO_FAR}",
                    base.name(),
                    other.name()
                ));
            }
        }
    }
    let heights = map.bases.iter().map(|base| base.spawn[1] as i32);
    let spread = heights.clone().max().unwrap_or(0) - heights.min().unwrap_or(0);
    if spread > 6 {
        findings.warn(format!("the bases differ by {spread} blocks in height"));
    }
    if platform.iter().any(|&pos| map.build.contains(pos)) {
        findings.warn("the waiting platform is inside the build box: put it higher");
    }
    let (min, max) = map.chunk_bounds();
    let width = (max[0] - min[0]).max(max[1] - min[1]) - 1;
    if width > i32::from(arena::MAX_VIEW) {
        findings.warn(format!(
            "the map is {} blocks wide: players see only {} blocks far",
            width * 16,
            i32::from(arena::MAX_VIEW) * 16
        ));
    }
}

/// Makes a map out of what was read. `None` if it cannot be played.
pub fn build(
    name: &str,
    mut source: Source,
    markers: &[Marker],
    meta: &Meta,
    findings: &mut Findings,
) -> Option<Map> {
    let bases = bases(markers, &source.blocks, findings);
    if bases.is_empty() {
        return None;
    }
    let generators = sites(markers, &source.blocks, findings);
    let waiting = waiting(markers, &mut source.blocks, findings);
    let build = build_box(markers, &source.blocks, &waiting.blocks, &bases, findings);
    let center = markers.iter().find(|m| m.kind == Kind::Center);
    if center.is_none() {
        findings.warn("there is no [center] sign, where spectators are put");
    }
    let spectator_spawn = center.map_or_else(
        || {
            let count = bases.len() as f64;
            let sum: DVec3 = bases.iter().map(|base| DVec3::from(base.spawn)).sum();
            (sum / count + DVec3::Y * 16.0).into()
        },
        |m| arena::feet(m.pos).into(),
    );
    for key in meta.other.keys() {
        findings.warn(format!("map.toml: there is no setting called {key}"));
    }
    let keep = meta.protection(findings);
    let mut zones = Vec::new();
    let mut zone = |at, radius| zones.push(Zone { at, radius });
    for base in &bases {
        zone(BlockPos::from(DVec3::from(base.spawn)), keep.spawn);
        zone(base.shop, keep.shop);
        zone(base.upgrades, keep.shop);
        for forge in base.forges() {
            zone(forge, keep.generator);
        }
    }
    for site in &generators {
        let diamond = site.item == ItemKind::Diamond;
        zone(site.pos, if diamond { keep.diamond } else { keep.emerald });
    }
    let lowest = bases.iter().map(|base| base.spawn[1]).fold(255.0, f64::min);
    let title: String = if meta.name.trim().is_empty() {
        meta::title(name)
    } else {
        meta.name.trim().into()
    };
    let map = Map {
        name: name.into(),
        title: clean(&title, 32),
        author: clean(&meta.author, 80),
        modes: modes(meta, bases.len(), findings),
        bases,
        generators,
        waiting_spawn: waiting.spawn,
        waiting_area: waiting.area,
        spectator_spawn,
        build,
        void_height: lowest - 24.0,
        zones,
        bed_free: keep.bed_free,
        rates: meta.rates(findings),
        places: Places::default(),
        blocks: source.blocks,
        block_entities: source.entities,
        chunks: Chunks::default(),
    };
    check_shape(&map, &waiting.blocks, findings);
    findings.playable().then_some(map)
}

/// A name from a stranger, fit to be shown: short, and without the characters
/// that change colors.
fn clean(text: &str, most: usize) -> String {
    let shown = text.chars().filter(|c| !c.is_control() && *c != '§');
    shown.take(most).collect()
}
