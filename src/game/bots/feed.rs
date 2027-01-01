//! What the bots are told and what they answer. Rustbed does not know how a bot thinks:
//! that is in a program of its own, which connects to the service [`SERVICE`]. For
//! training and in tests the same happens inside one process. See `docs/feed.md`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::Duration;

use rustbed_feed::{self as feed, FromBots, ToBots, PILES, SERVICE};
use rustgate_sdk::service::{News, Service};
use rustgate_sdk::Start;
use valence::client::SpawnClientsSet;
use valence::entity::{entity, item, EntityId};
use valence::inventory::{ClientInventoryState, HeldItem};
use valence::keepalive::Ping;
use valence::prelude::*;
use valence::protocol::status_effects::StatusEffect;

use super::line::Line;
use super::{plain, Bot};
use crate::config::{Gameplay, Prices, Shop};
use crate::game::drops::{Drop, Loose};
use crate::game::effects::Effects;
use crate::game::items::Gear;
use crate::game::matches::{Match, MatchId, Phase};
use crate::game::mobs::Mob;
use crate::game::npc::Npc;
use crate::game::physics::cell;
use crate::game::player::{Life, Player};
use crate::game::projectiles::Flight;
use crate::game::GameSet;
use crate::map::Map;

/// The effects that a bot needs to know of, of those that it has.
const FELT: [StatusEffect; 7] = [
    StatusEffect::Speed,
    StatusEffect::Slowness,
    StatusEffect::JumpBoost,
    StatusEffect::Haste,
    StatusEffect::MiningFatigue,
    StatusEffect::Blindness,
    StatusEffect::Invisibility,
];
/// A program that says nothing for so many ticks is stuck.
const SILENCE: i64 = 200;
/// How often the log may say that answers come late, in ticks.
const REMINDER: i64 = 20 * 60;

/// Who plays the bots.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Crew {
    /// Nobody, so there are none.
    #[default]
    Nobody,
    /// A part of this program: in training and in tests.
    Inside,
    /// The program that has this number as a guest of the service.
    Guest(u64),
}

impl Crew {
    pub fn is_here(self) -> bool {
        self != Self::Nobody
    }
}

/// What the bots are told for the coming tick.
#[derive(Resource, Default)]
pub struct Now(pub feed::Frame);

/// What they answered and has not been carried out.
#[derive(Resource, Default)]
pub struct Answers(pub Vec<feed::Answer>);

/// The service for the program of the bots.
#[derive(Resource)]
struct Door(Service<FromBots, ToBots>);

/// What the crew has been told of already.
#[derive(Resource, Default)]
struct Known {
    bots: HashSet<Entity>,
    rounds: HashSet<MatchId>,
    /// By the number that the feed has for them.
    maps: Vec<Weak<Map>>,
    shops: Vec<Weak<Shop>>,
    /// What has to go out before the next frame.
    news: Vec<ToBots>,
}

/// How well the program keeps up.
#[derive(Resource, Default)]
struct Pace {
    heard: i64,
    late: u32,
    reminded: i64,
    /// How long the game waits for it. Only in tests.
    patience: Option<Duration>,
}

/// The tick that is coming or going on.
#[derive(Resource, Default)]
struct Tick(i64);

/// When the bots of this program think: between these, in `PreUpdate`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FeedSet {
    Tell,
    Obey,
}

/// Offers the service to other extensions.
pub fn offer(app: &mut App, start: &mut Start) -> Result<(), String> {
    app.insert_resource(Door(start.offer(SERVICE)?));
    Ok(())
}

/// For tests: the game waits so long for the answers to a tick. So it goes the same way on
/// a slow computer.
pub fn be_patient(app: &mut App, patience: Duration) {
    app.world_mut().resource_mut::<Pace>().patience = Some(patience);
}

fn inside(crew: Res<Crew>) -> bool {
    *crew == Crew::Inside
}

/// The number of something that is shared, and whether it is new.
fn number<T>(known: &mut Vec<Weak<T>>, one: &Arc<T>) -> (u32, bool) {
    let same = |old: &Weak<T>| std::ptr::eq(old.as_ptr(), Arc::as_ptr(one));
    let old = known.iter().position(same);
    let index = old.unwrap_or_else(|| {
        known.push(Arc::downgrade(one));
        known.len() - 1
    });
    (index as u32, old.is_none())
}

/// Lets the program of the bots in, and hears what it says.
fn attend(
    server: Res<Server>,
    door: Option<Res<Door>>,
    gameplay: Res<Gameplay>,
    mut crew: ResMut<Crew>,
    mut known: ResMut<Known>,
    mut pace: ResMut<Pace>,
    mut answers: ResMut<Answers>,
) {
    let Some(door) = door else { return };
    let tick = server.current_tick();
    let mut complete = known.bots.is_empty();
    loop {
        let news = match pace.patience {
            Some(patience) if !complete => door.0.wait(patience),
            _ => door.0.poll(),
        };
        let Some(news) = news else { break };
        match news {
            News::Came { guest, id } if !crew.is_here() => {
                tracing::info!("`{id}` plays the bots.");
                *crew = Crew::Guest(guest);
                *known = Known::default();
                *pace = Pace {
                    heard: tick,
                    patience: pace.patience,
                    ..Pace::default()
                };
                answers.0.clear();
                tell_rules(&door, guest, &gameplay);
            }
            News::Came { guest, id } => {
                tracing::warn!("`{id}` cannot play the bots, as another program does already.");
                door.0.dismiss(guest);
            }
            News::Said {
                guest,
                message: FromBots::Answer(answer),
            } if *crew == Crew::Guest(guest) => {
                pace.heard = tick;
                pace.late += u32::from(answer.tick < tick);
                complete |= answer.tick >= tick;
                answers.0.push(answer);
            }
            News::Left { guest } if *crew == Crew::Guest(guest) => {
                tracing::warn!("The program of the bots has gone.");
                *crew = Crew::Nobody;
            }
            News::Said { .. } | News::Left { .. } => {}
        }
    }
    let Crew::Guest(guest) = *crew else { return };
    if gameplay.is_changed() {
        tell_rules(&door, guest, &gameplay);
    }
    if known.bots.is_empty() {
        // It has nothing to answer.
        pace.heard = tick;
    } else if tick - pace.heard > SILENCE {
        tracing::warn!("The program of the bots does not answer.");
        door.0.dismiss(guest);
        *crew = Crew::Nobody;
    }
    if tick - pace.reminded > REMINDER {
        if i64::from(pace.late) > REMINDER / 20 {
            let late = pace.late;
            tracing::warn!("{late} answers of the bots came late in the last minute.");
        }
        (pace.reminded, pace.late) = (tick, 0);
    }
}

fn tell_rules(door: &Door, guest: u64, gameplay: &Gameplay) {
    match serde_json::to_value(gameplay) {
        Ok(rules) => door.0.tell(guest, &ToBots::Rules(rules)),
        Err(error) => tracing::error!("The rules cannot be told: {error}."),
    }
}

fn look_at_clock(server: Res<Server>, mut tick: ResMut<Tick>) {
    tick.0 = server.current_tick();
}

/// At the end of a tick the bots are told about the next one.
fn look_ahead(mut tick: ResMut<Tick>) {
    tick.0 += 1;
}

type Robot<'a> = (
    Entity,
    &'a Bot,
    &'a Line,
    &'a Username,
    &'a Player,
    Ref<'a, Inventory>,
    &'a ClientInventoryState,
    Option<&'a Gear>,
    Option<&'a Effects>,
);

type ShownPlayer<'a> = (
    Entity,
    &'a EntityId,
    &'a Player,
    &'a Position,
    &'a Look,
    &'a Inventory,
    &'a HeldItem,
    &'a entity::Flags,
    Option<&'a Gear>,
    Option<&'a Effects>,
);

type ShownMob<'a> = (
    Entity,
    &'a EntityId,
    &'a Mob,
    &'a Position,
    &'a Look,
    &'a EntityLayerId,
);

type ShownKeeper<'a> = (Entity, &'a EntityId, &'a Position, &'a EntityLayerId);

/// Everything that there is to see.
#[derive(bevy_ecs::system::SystemParam)]
struct Sights<'w, 's> {
    players: Query<'w, 's, ShownPlayer<'static>, Without<Despawned>>,
    mobs: Query<'w, 's, ShownMob<'static>, Without<Despawned>>,
    flights: Query<'w, 's, (Entity, &'static EntityId, &'static Flight), Without<Despawned>>,
    keepers: Query<'w, 's, ShownKeeper<'static>, (With<Npc>, Without<Despawned>)>,
    drops: Query<'w, 's, (&'static Drop, &'static Loose, &'static item::Stack), Without<Despawned>>,
}

fn life(life: Life) -> feed::Life {
    match life {
        Life::Lobby
        | Life::Arriving(_)
        | Life::Joining(_)
        | Life::Spawning(_)
        | Life::ComingToWatch(_) => feed::Life::Away,
        Life::Waiting => feed::Life::Waiting,
        Life::Alive => feed::Life::Alive,
        Life::Respawning(_) => feed::Life::Dead,
        Life::Eliminated => feed::Life::Out,
    }
}

/// Puts together what the bots are told.
fn gather(
    tick: Res<Tick>,
    crew: Res<Crew>,
    mut now: ResMut<Now>,
    mut known: ResMut<Known>,
    bots: Query<Robot, Without<Despawned>>,
    mut matches: Query<(Entity, &mut Match, &ChunkLayer), Without<Despawned>>,
    sights: Sights,
) {
    let (known, frame) = (&mut *known, &mut now.0);
    frame.tick = tick.0;
    frame.bots.clear();
    frame.rounds.clear();
    for (entity, bot, line, name, player, inventory, state, gear, effects) in &bots {
        let new = known.bots.insert(entity);
        let level = |effect| effects.map_or(0, |effects| effects.level(effect));
        let felt = FELT.map(|effect| feed::Effect {
            id: effect.to_raw() as u8,
            level: level(effect),
        });
        frame.bots.push(feed::Bot {
            id: entity.to_bits(),
            joins: new.then(|| feed::Joins {
                name: name.0.clone(),
                level: bot.level.name().to_ascii_lowercase(),
            }),
            round: player.match_id.map(Entity::to_bits),
            team: player.seat().map(|seat| seat.team),
            life: life(player.life),
            health: player.health,
            bag: (new || inventory.is_changed()).then(|| plain::bag(&inventory)),
            window_state: state.state_id().0,
            effects: felt.into_iter().filter(|felt| felt.level > 0).collect(),
            gear: gear.copied().unwrap_or_default().into(),
            told: line.listen(),
        });
    }
    known.bots.retain(|bot| bots.contains(*bot));
    let here: HashSet<_> = frame.bots.iter().filter_map(|bot| bot.round).collect();
    let mut places = HashMap::new();
    for (id, mut game, layer) in &mut matches {
        // Nobody else has to look at the match again because of this.
        let game = game.bypass_change_detection();
        let fresh = game.edits.take();
        if !here.contains(&id.to_bits()) {
            continue;
        }
        places.insert(id, frame.rounds.len());
        let new = known.rounds.insert(id);
        frame.rounds.push(round(id, game, layer, new, fresh, known));
        if *crew == Crew::Inside {
            // It has the maps and the shops already.
            known.news.clear();
        }
    }
    known.rounds.retain(|id| places.contains_key(id));
    if !places.is_empty() {
        show(frame, &places, &sights);
    }
}

/// A match as everyone in it knows it, but for who moves there.
fn round(
    id: MatchId,
    game: &Match,
    layer: &ChunkLayer,
    new: bool,
    fresh: Vec<BlockPos>,
    known: &mut Known,
) -> feed::Round {
    let begins = new.then(|| {
        let (map, unknown) = number(&mut known.maps, &game.map);
        if unknown {
            let map = plain::map(&game.map, map);
            known.news.push(ToBots::Map(Box::new(map)));
        }
        let (shop, unknown) = number(&mut known.shops, &game.shop);
        if unknown {
            match serde_json::to_value(&*game.shop) {
                Ok(goods) => known.news.push(ToBots::Shop(feed::Shop {
                    id: shop,
                    shop: goods,
                })),
                Err(error) => tracing::error!("The shop cannot be told: {error}."),
            }
        }
        feed::Begins {
            map,
            shop,
            team_prices: game.mode.prices() == Prices::TeamPrice,
        }
    });
    let blocks = if new { game.edits.all() } else { fresh };
    let blocks = blocks.into_iter().filter_map(|pos| {
        let state = layer.block(pos)?.state;
        Some((plain::cell(pos), state.to_raw()))
    });
    feed::Round {
        id: id.to_bits(),
        begins,
        started: match game.phase {
            Phase::Playing { started } => Some(started),
            _ => None,
        },
        teams: game
            .teams
            .iter()
            .map(|team| feed::Team {
                bed: team.bed,
                eliminated: team.eliminated,
                upgrades: team.upgrades.into(),
            })
            .collect(),
        figures: Vec::new(),
        keepers: Vec::new(),
        piles: None,
        blocks: blocks.collect(),
    }
}

/// Who and what is in the matches with bots, by their places in the frame.
fn show(frame: &mut feed::Frame, places: &HashMap<MatchId, usize>, sights: &Sights) {
    let rounds = &mut frame.rounds;
    for (entity, number, player, position, look, inventory, held, flags, gear, effects) in
        &sights.players
    {
        let seat = player.alive();
        let Some((seat, at)) = seat.and_then(|seat| Some((seat, places.get(&seat.id)?))) else {
            continue;
        };
        let level = |effect| effects.map_or(0, |effects| effects.level(effect));
        rounds[*at].figures.push(feed::Figure {
            id: entity.to_bits(),
            entity: number.get(),
            kind: feed::Kind::Player,
            team: Some(seat.team),
            feet: position.0.to_array(),
            yaw: look.yaw,
            pitch: look.pitch,
            held: inventory.slot(held.slot()).item.to_raw(),
            armor: gear.map_or(0, |gear| gear.armor as u8),
            health: player.health,
            sneaking: flags.sneaking(),
            invisible: level(StatusEffect::Invisibility) > 0,
        });
    }
    let plain = |entity: Entity, number: &EntityId, kind, feet: DVec3| feed::Figure {
        id: entity.to_bits(),
        entity: number.get(),
        kind,
        team: None,
        feet: feet.to_array(),
        yaw: 0.0,
        pitch: 0.0,
        held: ItemKind::Air.to_raw(),
        armor: 0,
        health: 0.0,
        sneaking: false,
        invisible: false,
    };
    for (entity, number, mob, position, look, layer) in &sights.mobs {
        if let Some(at) = places.get(&layer.0) {
            let figure = plain(entity, number, feed::Kind::Mob, position.0);
            rounds[*at].figures.push(feed::Figure {
                team: Some(mob.team),
                yaw: look.yaw,
                health: mob.health,
                ..figure
            });
        }
    }
    for (entity, number, flight) in &sights.flights {
        let at = places.get(&flight.id).filter(|_| flight.stuck.is_none());
        let Some(at) = at else { continue };
        let kind = match flight.item {
            ItemKind::Arrow => feed::Kind::Arrow,
            ItemKind::FireCharge => feed::Kind::Fireball,
            ItemKind::Tnt => feed::Kind::Tnt,
            _ => feed::Kind::Thrown,
        };
        let figure = plain(entity, number, kind, flight.position);
        rounds[*at].figures.push(figure);
    }
    for (entity, number, position, layer) in &sights.keepers {
        if let Some(at) = places.get(&layer.0) {
            rounds[*at].keepers.push(feed::Keeper {
                id: entity.to_bits(),
                entity: number.get(),
                feet: position.0.to_array(),
            });
        }
    }
    if frame.tick % PILES != 0 {
        return;
    }
    for round in &mut *rounds {
        round.piles = Some(Vec::new());
    }
    let mut piles: HashMap<(MatchId, ItemKind, BlockPos), usize> = HashMap::new();
    for (drop, loose, stack) in &sights.drops {
        let Some(at) = places.get(&drop.id) else {
            continue;
        };
        let all = rounds[*at].piles.get_or_insert_with(Vec::new);
        let pos = cell(loose.position / 2.0);
        let index = *piles
            .entry((drop.id, stack.0.item, pos))
            .or_insert_with(|| {
                all.push(feed::Pile {
                    item: stack.0.item.to_raw(),
                    at: loose.position.to_array(),
                    count: 0,
                });
                all.len() - 1
            });
        all[index].count += stack.0.count.max(0) as u32;
    }
}

/// Sends the frame to the program of the bots.
fn tell(door: Option<Res<Door>>, crew: Res<Crew>, mut known: ResMut<Known>, mut now: ResMut<Now>) {
    let (Some(door), Crew::Guest(guest)) = (door, *crew) else {
        return;
    };
    let frame = std::mem::take(&mut now.0);
    for news in known.news.drain(..) {
        door.0.tell(guest, &news);
    }
    door.0.tell(guest, &ToBots::Frame(frame));
}

/// Passes on what the bots do, as if it came from their clients.
fn obey(mut answers: ResMut<Answers>, lines: Query<&Line>) {
    for answer in answers.0.drain(..) {
        for acts in answer.bots {
            // One that has gone does nothing any more.
            let bot = Entity::try_from_bits(acts.id).ok();
            if let Some(line) = bot.and_then(|bot| lines.get(bot).ok()) {
                line.send(acts.packets, acts.ping);
            }
        }
    }
}

/// A hit allows for the ping of a bot as for that of a person. Valence measures it too,
/// without knowing how long a bot holds its packets back.
fn keep_ping(mut bots: Query<(&Line, &mut Ping)>) {
    for (line, mut ping) in &mut bots {
        ping.0 = line.ping();
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Crew>()
        .init_resource::<Now>()
        .init_resource::<Answers>()
        .init_resource::<Known>()
        .init_resource::<Pace>()
        .init_resource::<Tick>()
        .configure_sets(
            PreUpdate,
            (FeedSet::Tell, FeedSet::Obey)
                .chain()
                .after(SpawnClientsSet),
        )
        .add_systems(First, look_at_clock)
        .add_systems(
            PreUpdate,
            (
                gather.run_if(inside).in_set(FeedSet::Tell),
                (attend, obey).chain().in_set(FeedSet::Obey),
            ),
        )
        .add_systems(Update, keep_ping.before(GameSet::Input))
        .add_systems(Last, (look_ahead, gather, tell).chain().run_if(not(inside)));
}

#[cfg(test)]
mod tests;
