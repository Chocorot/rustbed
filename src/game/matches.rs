//! The life of a match: created, waiting, countdown, playing, results, removed.
//!
//! A match is one entity that holds its `Match` and its world, so the entity
//! that a player's `EntityLayerId` names is the match the player is in.

use std::collections::HashSet;
use std::sync::Arc;

use valence::inventory::OpenInventory;
use valence::prelude::*;

use super::bots::Level;
use super::items::Gear;
use super::party::Parties;
use super::player::{self, Life, Player, PlayerQuery};
use super::signals::*;
use super::timer::Timer;
use super::upgrades::Upgrades;
use super::{Development, GameSet, Layers};
use crate::arena::Mode;
use crate::config::{Gameplay, Settings, Shop, TimelineStep};
use crate::map::{Base, Map};

pub type MatchId = Entity;

/// Ticks between sending everyone away and removing the world, so that Valence
/// has taken the clients out of it.
pub const CLOSING_TICKS: i64 = 2;

/// The phases of matches.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MatchSystems;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Waiting,
    Countdown(Timer),
    Playing {
        started: i64,
    },
    Results(Timer),
    /// Empty, and about to be removed.
    Closing(Timer),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    LastTeam,
    AllEliminated,
    TimeUp,
}

#[derive(Default)]
pub struct Team {
    pub bed: bool,
    /// Nobody of the team is left in the match.
    pub eliminated: bool,
    pub upgrades: Upgrades,
}

/// The kept place of a player who left.
pub struct Away {
    pub name: String,
    pub team: usize,
    pub until: Timer,
    /// The entity they were.
    pub old: Entity,
    pub gear: Gear,
}

#[derive(Component)]
pub struct Match {
    pub mode: Mode,
    pub map: Arc<Map>,
    /// What its keepers sell, whatever the file says by now.
    pub shop: Arc<Shop>,
    pub phase: Phase,
    /// The players in the match, in the order in which they joined.
    pub roster: Vec<Entity>,
    /// Ops who watch it without a place in it.
    pub watchers: Vec<Entity>,
    /// Those who may still come back to it.
    pub away: Vec<Away>,
    /// One for each base of the map.
    pub teams: Vec<Team>,
    /// The blocks that players placed, which are the ones they can break.
    pub placed: HashSet<BlockPos>,
    /// The timeline has called time.
    pub time_up: bool,
    /// Started by a host, with however many are here.
    pub forced: bool,
    /// Only one team is in it, so there is nobody to beat and it goes on until
    /// that team is out.
    pub practice: bool,
    /// It changes no statistics and leaves no record.
    pub unranked: bool,
    /// The bots that someone wants to play against. Nobody else can join then.
    pub foes: Option<Foes>,
    /// The blocks that changed, for the bots.
    pub edits: Edits,
}

/// Where the world of a match is or was not as on its map.
#[derive(Clone, Debug, Default)]
pub struct Edits {
    all: HashSet<BlockPos>,
    /// Since the last call of `take`.
    fresh: Vec<BlockPos>,
}

impl Edits {
    fn note(&mut self, pos: BlockPos) {
        self.all.insert(pos);
        self.fresh.push(pos);
    }

    pub fn all(&self) -> Vec<BlockPos> {
        self.all.iter().copied().collect()
    }

    /// What has changed since the last call.
    pub fn take(&mut self) -> Vec<BlockPos> {
        std::mem::take(&mut self.fresh)
    }
}

/// Changes a block in the world of a match, outside of systems.
pub fn change(world: &mut World, id: MatchId, pos: BlockPos, state: BlockState) {
    let mut matches = world.query::<(&mut Match, &mut ChunkLayer)>();
    if let Ok((mut game, mut layer)) = matches.get_mut(world, id) {
        game.set_block(&mut layer, pos, state);
    }
}

/// A wish for bots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Foes {
    /// `None` for some of each.
    pub level: Option<Level>,
    pub count: usize,
    /// Whoever wants them only watches, and they play against each other.
    pub watched: bool,
}

impl Match {
    pub fn new(mode: Mode, map: Arc<Map>, shop: Arc<Shop>) -> Self {
        Self {
            mode,
            shop,
            teams: map.bases.iter().map(|_| Team::default()).collect(),
            map,
            phase: Phase::Waiting,
            roster: Vec::new(),
            watchers: Vec::new(),
            away: Vec::new(),
            placed: HashSet::new(),
            time_up: false,
            forced: false,
            practice: false,
            unranked: false,
            foes: None,
            edits: Edits::default(),
        }
    }

    /// Changes a block of its world. Everything has to go through this, as the bots only
    /// know of what does. `None` if there is no world at that place.
    pub fn set_block(
        &mut self,
        layer: &mut ChunkLayer,
        pos: BlockPos,
        state: BlockState,
    ) -> Option<BlockState> {
        let old = layer.set_block(pos, state)?.state;
        if old != state {
            self.edits.note(pos);
        }
        Some(old)
    }

    /// All who see and hear what happens in it.
    pub fn audience(&self) -> impl Iterator<Item = Entity> + '_ {
        self.roster.iter().chain(&self.watchers).copied()
    }

    pub fn playing(&self) -> bool {
        matches!(self.phase, Phase::Playing { .. })
    }

    /// Whether players can still join.
    pub fn open(&self) -> bool {
        self.waiting() && self.foes.is_none() && self.roster.len() < self.mode.capacity()
    }

    /// Whether it has not started yet.
    pub fn waiting(&self) -> bool {
        matches!(self.phase, Phase::Waiting | Phase::Countdown(_))
    }

    /// Whether a place in it is kept for someone who left.
    pub fn keeps(&self, name: &str) -> bool {
        self.away.iter().any(|away| away.name == name)
    }

    /// Skips the waiting, for as few as one player.
    pub fn force_start(&mut self, tick: i64) -> bool {
        let waiting = matches!(self.phase, Phase::Waiting | Phase::Countdown(_));
        let can = waiting && !self.roster.is_empty();
        if can {
            self.forced = true;
            self.phase = Phase::Countdown(Timer::after(tick, 0));
        }
        can
    }

    pub fn base(&self, team: usize) -> &Base {
        &self.map.bases[team]
    }
}

/// Removed together with the match. Entities in the match's world need not
/// have this.
pub use rustgate_sdk::worlds::Scoped as MatchScoped;

/// The maps that matches are played on.
#[derive(Resource)]
pub struct Maps(pub Vec<Arc<Map>>);

impl Maps {
    /// The maps that are enabled for a mode.
    pub fn fitting<'a>(
        &'a self,
        settings: &'a Settings,
        mode: Mode,
    ) -> impl Iterator<Item = &'a Arc<Map>> {
        self.0
            .iter()
            .filter(move |map| map.modes.contains(&mode))
            .filter(|map| settings.maps.is_empty() || settings.maps.contains(&map.name))
    }

    /// The named map, or the first one, among those enabled for the mode.
    pub fn find(&self, settings: &Settings, mode: Mode, name: Option<&str>) -> Option<Arc<Map>> {
        self.fitting(settings, mode)
            .find(|map| name.is_none_or(|name| map.name == name))
            .cloned()
    }
}

/// Creates an empty match right away. The queue makes its own.
#[cfg(test)]
pub fn create(world: &mut World, mode: Mode) -> MatchId {
    let settings = world.resource::<Settings>();
    let map = world.resource::<Maps>().find(settings, mode, None);
    let map = map.expect("a map for the mode");
    let layer = map.layer(
        world.resource::<DimensionTypeRegistry>(),
        world.resource::<BiomeRegistry>(),
        world.resource::<Server>(),
    );
    let shop = world.resource::<crate::config::Store>().0.clone();
    let id = world.spawn((Match::new(mode, map, shop), layer)).id();
    world.send_event(MatchCreated { id, mode });
    id
}

/// Drops players who left, switched or disconnected from the rosters.
fn prune(
    server: Res<Server>,
    mut matches: Query<(Entity, &mut Match), Without<Despawned>>,
    players: Query<&Player, Without<Despawned>>,
    mut left: EventWriter<PlayerLeft>,
) {
    for (id, mut game) in &mut matches {
        let here = |player: &Entity, watching: bool| {
            players
                .get(*player)
                .is_ok_and(|player| player.match_id == Some(id) && player.watching() == watching)
        };
        if !game.watchers.iter().all(|player| here(player, true)) {
            game.watchers.retain(|player| here(player, true));
        }
        let stays = |player: &Entity| here(player, false);
        if game.roster.iter().all(stays) {
            continue;
        }
        let gone: Vec<_> = game.roster.iter().copied().filter(|p| !stays(p)).collect();
        game.roster.retain(stays);
        left.send_batch(gone.into_iter().map(|player| PlayerLeft { id, player }));
        // Nobody waits here any more, so the world can go.
        let waiting = matches!(game.phase, Phase::Waiting | Phase::Countdown(_));
        if waiting && game.roster.is_empty() {
            game.phase = Phase::Closing(Timer::after(server.current_tick(), CLOSING_TICKS));
        }
    }
}

/// The players needed to start a match of a mode.
fn required(settings: &Settings, development: Development, mode: Mode) -> usize {
    if development.0 {
        2
    } else {
        let mut words = mode.words();
        let listed = words.find_map(|word| settings.minimum_players.get(word).copied());
        listed.map_or(mode.capacity(), |count| count.clamp(1, mode.capacity()))
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct CountdownEvents<'w> {
    started: EventWriter<'w, CountdownStarted>,
    cancelled: EventWriter<'w, CountdownCancelled>,
    tick: EventWriter<'w, CountdownTick>,
    match_started: EventWriter<'w, MatchStarted>,
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn countdown(
    server: Res<Server>,
    settings: Res<Settings>,
    gameplay: Res<Gameplay>,
    development: Res<Development>,
    parties: Parties,
    mut matches: Query<(Entity, &mut Match, &mut ChunkLayer), Without<Despawned>>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
    mut events: CountdownEvents,
) {
    let tick = server.current_tick();
    for (id, mut game, mut chunks) in &mut matches {
        let needed = if game.forced {
            1
        } else {
            required(&settings, *development, game.mode)
        };
        // A party that is one team waits for somebody to play against.
        let places = || parties.teams(&game.roster, game.teams.len(), game.mode.team_size());
        let enough =
            game.roster.len() >= needed && (needed == 1 || places().iter().any(|&team| team != 0));
        match game.phase {
            // With bots it starts once they are there, see `bots`.
            Phase::Waiting if enough && game.foes.is_none() => {
                let seconds = i64::from(settings.countdown_seconds);
                game.phase = Phase::Countdown(Timer::after(tick, seconds * 20));
                events.started.send(CountdownStarted { id, seconds });
            }
            Phase::Countdown(_) if !enough => {
                game.phase = Phase::Waiting;
                game.forced = false;
                events.cancelled.send(CountdownCancelled { id });
            }
            Phase::Countdown(timer) if !timer.done(tick) => {
                let left = timer.left(tick);
                if left <= 100 && left % 20 == 0 {
                    let seconds = left / 20;
                    events.tick.send(CountdownTick { id, seconds });
                }
            }
            Phase::Countdown(_) => {
                start(
                    &mut game,
                    &mut chunks,
                    &mut players,
                    &gameplay,
                    tick,
                    &parties,
                );
                let mode = game.mode;
                events.match_started.send(MatchStarted { id, mode });
            }
            _ => {}
        }
    }
}

/// Assigns teams, clears away the waiting area and sends everyone to their base.
fn start(
    game: &mut Match,
    chunks: &mut ChunkLayer,
    players: &mut Query<PlayerQuery, Without<Despawned>>,
    gameplay: &Gameplay,
    tick: i64,
    parties: &Parties,
) {
    let map = game.map.clone();
    // The bots know by themselves that this is gone.
    for pos in map.waiting_area.positions() {
        if map.blocks.get(pos) != BlockState::AIR {
            chunks.set_block(pos, BlockState::AIR);
        }
    }
    for team in &mut game.teams {
        team.eliminated = true;
    }
    let places = parties.teams(&game.roster, game.teams.len(), game.mode.team_size());
    for (&entity, team) in game.roster.iter().zip(places) {
        let Ok(mut entry) = players.get_mut(entity) else {
            continue;
        };
        game.teams[team].bed = true;
        game.teams[team].eliminated = false;
        entry.player.team = Some(team);
        // A player who has only just changed world is placed on the next tick.
        if matches!(entry.player.life, Life::Joining(_)) {
            entry.player.life = Life::Spawning(Timer::after(tick, 1));
        } else {
            player::spawn(&mut entry, &map.bases[team], gameplay, tick);
        }
    }
    for base in &map.bases {
        for pos in base.bed_blocks() {
            if !game.teams[base.index].bed {
                game.set_block(chunks, pos, BlockState::AIR);
            }
        }
    }
    game.practice = game.teams.iter().filter(|team| !team.eliminated).count() == 1;
    game.unranked |= game.practice;
    game.phase = Phase::Playing { started: tick };
}

/// Ends a match once at most one team is left, or time is up.
fn judge(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut matches: Query<(Entity, &mut Match), Without<Despawned>>,
    mut players: Query<(Entity, &Player, &mut GameMode), Without<Despawned>>,
    mut eliminated: EventWriter<TeamEliminated>,
    mut ended: EventWriter<MatchEnded>,
) {
    let tick = server.current_tick();
    for (id, mut game) in &mut matches {
        if !game.playing() {
            continue;
        }
        let mut alive = vec![false; game.teams.len()];
        // A seat is kept while its time runs and its bed stands.
        let beds: Vec<_> = game.teams.iter().map(|team| team.bed).collect();
        game.away
            .retain(|away| beds[away.team] && !away.until.done(tick));
        for away in &game.away {
            alive[away.team] = true;
        }
        for &entity in &game.roster {
            if let Ok((_, player, _)) = players.get(entity) {
                let in_play = !matches!(player.life, Life::Eliminated);
                if let Some(team) = player.team.filter(|_| in_play) {
                    alive[team] = true;
                }
            }
        }
        for (team, state) in game.teams.iter_mut().enumerate() {
            if !alive[team] && !state.eliminated {
                state.eliminated = true;
                eliminated.send(TeamEliminated { id, team });
            }
        }
        let mut remaining = (0..alive.len()).filter(|&team| alive[team]);
        let (winner, reason) = match (remaining.next(), remaining.next()) {
            (None, _) => (None, EndReason::AllEliminated),
            (Some(team), None) if !game.practice => (Some(team), EndReason::LastTeam),
            _ if game.time_up => (None, EndReason::TimeUp),
            _ => continue,
        };
        let mut members = Vec::new();
        for &entity in &game.roster {
            if let Ok((_, player, mut mode)) = players.get_mut(entity) {
                // Those out already keep their menu of things to do next.
                if player.life != Life::Eliminated {
                    *mode = GameMode::Spectator;
                }
                commands.entity(entity).remove::<OpenInventory>();
                members.extend(player.team.map(|team| (entity, team)));
            }
        }
        game.away.clear();
        game.phase = Phase::Results(Timer::after(tick, gameplay.rounds.results_ticks));
        ended.send(MatchEnded {
            id,
            mode: game.mode,
            winner,
            reason,
            players: members,
        });
    }
}

/// Sends everyone back to the lobby when the results have been up long enough.
fn finish(
    mut commands: Commands,
    server: Res<Server>,
    layers: Res<Layers>,
    mut matches: Query<&mut Match, Without<Despawned>>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
) {
    let tick = server.current_tick();
    for mut game in &mut matches {
        let mut leaving = Vec::new();
        match game.phase {
            Phase::Results(timer) if timer.done(tick) => {
                leaving = std::mem::take(&mut game.roster);
                game.phase = Phase::Closing(Timer::after(tick, CLOSING_TICKS));
            }
            // However it came to close, nobody may still watch it.
            Phase::Closing(_) => {}
            _ => continue,
        }
        if !game.watchers.is_empty() {
            leaving.append(&mut game.watchers);
        }
        for entity in leaving {
            if let Ok(mut entry) = players.get_mut(entity) {
                player::return_to_lobby(&mut commands, entity, &mut entry, layers.lobby, tick);
            }
        }
    }
}

/// What may be in a world besides players, and is not already on its way out.
type NotPlayers = (Without<Client>, Without<Despawned>);

/// Removes a closed match with everything in its world. Valence panics on an
/// entity that vanishes from a world without being `Despawned`.
fn remove(
    mut commands: Commands,
    server: Res<Server>,
    matches: Query<(Entity, &Match), Without<Despawned>>,
    contents: Query<(Entity, &EntityLayerId), NotPlayers>,
    scoped: Query<(Entity, &MatchScoped), Without<Despawned>>,
) {
    let tick = server.current_tick();
    for (id, game) in &matches {
        let Phase::Closing(timer) = game.phase else {
            continue;
        };
        if !timer.done(tick) {
            continue;
        }
        let inside = contents.iter().filter(|(_, layer)| layer.0 == id);
        let owned = scoped.iter().filter(|(_, owner)| owner.0 == id);
        for entity in inside
            .map(|(entity, _)| entity)
            .chain(owned.map(|(entity, _)| entity))
        {
            commands.entity(entity).insert(Despawned);
        }
        commands.entity(id).insert(Despawned);
    }
}

fn mark_time_up(
    mut reached: EventReader<TimelineReached>,
    mut matches: Query<&mut Match, Without<Despawned>>,
) {
    for event in reached.read() {
        if event.step == TimelineStep::TimeUp {
            if let Ok(mut game) = matches.get_mut(event.id) {
                game.time_up = true;
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    let maps = crate::arena::maps().into_iter().map(Arc::new).collect();
    app.insert_resource(Maps(maps)).add_systems(
        Update,
        (mark_time_up, prune, countdown, judge, finish, remove)
            .chain()
            .in_set(MatchSystems)
            .in_set(GameSet::Lifecycle)
            // Players arrive and respawn before a match is judged.
            .after(player::LifeSystems),
    );
}

#[cfg(test)]
mod tests;
