//! Choosing a map: the menu at a lobby guide, and the vote and the leave item
//! in the waiting area.
//!
//! A match's world is its map from the start, so that players can wait in it.
//! When a vote picks another map, five seconds before the start, the match is
//! made anew and everyone is moved over, the same way as on joining.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use valence::interact_block::InteractBlockEvent;
use valence::interact_item::InteractItemEvent;
use valence::inventory::{ClickSlotEvent, DropItemStackEvent, InventoryKind, OpenInventory};
use valence::nbt::{compound, List};
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;

use super::commands::Reply;
use super::matches::{self, Maps, Match, MatchId, Phase};
use super::player::{self, Life, Player, PlayerQuery, PlayerQueryItem};
use super::queue::JoinQueue;
use super::signals::MatchCreated;
use super::timer::Timer;
use super::{items, shop, GameSet, Layers};
use crate::arena::Mode;
use crate::config::Settings;
use crate::map::Map;

const LEAVE: &str = "leave";
const VOTE: &str = "vote";
const LEAVE_SLOT: u16 = 44;
const VOTE_SLOT: u16 = 40;
/// Ticks before the start at which the vote is counted.
const DECIDE: i64 = 100;
/// The most maps that fit into one menu.
const ENTRIES: usize = 54;

/// A player asks a guide for a mode.
#[derive(Event, Clone, Copy, Debug)]
pub struct ChooseMap {
    pub player: Entity,
    pub mode: Mode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Joining a queue, from the lobby.
    Join,
    /// A vote for the map of the match one waits in.
    Vote,
}

/// An open map menu. The entity also holds its `Inventory`.
#[derive(Component)]
pub struct MapMenu {
    pub mode: Mode,
    pub purpose: Purpose,
    /// What each slot stands for: a map's name, or any map.
    pub entries: Vec<Option<String>>,
}

fn named(mut stack: ItemStack, name: &str, lore: &[String]) -> ItemStack {
    // Map names come from strangers, so they are never pasted into JSON.
    let json = |text: &str| serde_json::json!({ "text": text, "italic": false }).to_string();
    let lore = lore.iter().map(|line| json(line)).collect();
    let display = compound! { "Name" => json(name), "Lore" => List::String(lore) };
    let nbt = stack.nbt.get_or_insert_with(Default::default);
    nbt.insert("display", display);
    stack
}

/// The items that a player waits with.
pub fn waiting_kit(entry: &mut PlayerQueryItem, game: &Match, maps: &Maps, settings: &Settings) {
    let leave = items::tagged(ItemKind::RedBed, 1, LEAVE);
    let leave = named(leave, "Leave", &["Right-click to go back".into()]);
    entry.inventory.set_slot(LEAVE_SLOT, leave);
    if !game.locked && maps.fitting(settings, game.mode).count() > 1 {
        let vote = items::tagged(ItemKind::Paper, 1, VOTE);
        let vote = named(vote, "Map Vote", &["Right-click to vote".into()]);
        entry.inventory.set_slot(VOTE_SLOT, vote);
    }
}

fn count(number: usize, what: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {what}{plural}")
}

/// Shows a player the maps of a mode, with a number for each.
fn open(
    commands: &mut Commands,
    player: Entity,
    entry: &mut PlayerQueryItem,
    menu: MapMenu,
    lines: Vec<(ItemKind, String, String)>,
) {
    let kind = match lines.len() {
        0..=9 => InventoryKind::Generic9x1,
        10..=27 => InventoryKind::Generic9x3,
        _ => InventoryKind::Generic9x6,
    };
    let title = match menu.purpose {
        Purpose::Join => format!("{}: choose a map", menu.mode.name()),
        Purpose::Vote => "Vote for a map".into(),
    };
    let mut inventory = Inventory::with_title(kind, title);
    inventory.readonly = true;
    for (slot, (icon, name, lore)) in lines.into_iter().enumerate() {
        let stack = named(ItemStack::new(icon, 1, None), &name, &[lore]);
        inventory.set_slot(slot as u16, stack);
    }
    let menu = commands.spawn((inventory, menu)).id();
    shop::open(commands, player, entry, menu);
}

/// The slot of a menu that a player chose, with either button.
pub(super) fn clicked(event: &ClickSlotEvent) -> Option<usize> {
    let chosen = event.window_id != 0
        && matches!(event.mode, ClickMode::Click | ClickMode::ShiftClick)
        && matches!(event.button, 0 | 1);
    usize::try_from(event.slot_id).ok().filter(|_| chosen)
}

/// The guide: joins at once if there is only one map, or else asks.
fn choose(
    mut commands: Commands,
    maps: Res<Maps>,
    settings: Res<Settings>,
    matches: Query<&Match, Without<Despawned>>,
    mut wanted: EventReader<ChooseMap>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
    mut queue: EventWriter<JoinQueue>,
) {
    for &ChooseMap { player, mode } in wanted.read() {
        let Ok(mut entry) = players.get_mut(player) else {
            continue;
        };
        let fitting: Vec<_> = maps.fitting(&settings, mode).take(ENTRIES - 1).collect();
        if fitting.len() < 2 {
            queue.send(JoinQueue {
                player,
                mode,
                map: None,
            });
            continue;
        }
        let waiting = |name: Option<&str>| {
            let open = matches
                .iter()
                .filter(|game| game.mode == mode && game.open());
            let here = open.filter(|game| name.is_none_or(|name| game.map.name == name));
            count(here.map(|game| game.roster.len()).sum(), "player") + " waiting"
        };
        let mut lines = vec![(ItemKind::Compass, "Random map".into(), waiting(None))];
        lines.extend(fitting.iter().map(|map| {
            let lore = waiting(Some(&map.name));
            (ItemKind::Paper, map.title.clone(), lore)
        }));
        let names = fitting.iter().map(|map| Some(map.name.clone()));
        let menu = MapMenu {
            mode,
            purpose: Purpose::Join,
            entries: std::iter::once(None).chain(names).collect(),
        };
        open(&mut commands, player, &mut entry, menu, lines);
    }
}

/// What a player does with the items of the waiting area.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn use_items(
    mut commands: Commands,
    server: Res<Server>,
    layers: Res<Layers>,
    maps: Res<Maps>,
    settings: Res<Settings>,
    matches: Query<&Match, Without<Despawned>>,
    mut used: EventReader<InteractItemEvent>,
    mut clicked: EventReader<InteractBlockEvent>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
    mut replies: EventWriter<Reply>,
) {
    // A click on a block reports both, so each player counts once.
    let clicked = clicked
        .read()
        .filter(|event| event.hand == Hand::Main)
        .map(|event| event.client);
    let used = used
        .read()
        .filter(|event| event.hand == Hand::Main)
        .map(|event| event.client);
    let users: HashSet<_> = used.chain(clicked).collect();
    for player in users {
        let Ok(mut entry) = players.get_mut(player) else {
            continue;
        };
        if entry.player.life != Life::Waiting {
            continue;
        }
        let held = entry.inventory.slot(entry.held.slot());
        match items::tag(held) {
            Some(LEAVE) => {
                let tick = server.current_tick();
                player::return_to_lobby(&mut commands, player, &mut entry, layers.lobby, tick);
                replies.send(Reply::to_player(player, "Returned to the Bed Wars lobby."));
            }
            Some(VOTE) => {
                let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
                let Some(game) = game.filter(|game| !game.locked && !game.decided) else {
                    replies.send(Reply::to_player(player, "The map is already chosen."));
                    continue;
                };
                let fitting: Vec<_> = maps.fitting(&settings, game.mode).take(ENTRIES).collect();
                let lines = fitting
                    .iter()
                    .map(|map| {
                        let votes = game.votes.values().filter(|v| **v == map.name).count();
                        (ItemKind::Paper, map.title.clone(), count(votes, "vote"))
                    })
                    .collect();
                let menu = MapMenu {
                    mode: game.mode,
                    purpose: Purpose::Vote,
                    entries: fitting.iter().map(|map| Some(map.name.clone())).collect(),
                };
                open(&mut commands, player, &mut entry, menu, lines);
            }
            _ => {}
        }
    }
}

/// A click in a map menu.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn pick(
    mut commands: Commands,
    maps: Res<Maps>,
    settings: Res<Settings>,
    mut clicks: EventReader<ClickSlotEvent>,
    open_menus: Query<&OpenInventory, (With<Player>, Without<Despawned>)>,
    menus: Query<&MapMenu>,
    players: Query<&Player>,
    mut matches: Query<&mut Match, Without<Despawned>>,
    mut queue: EventWriter<JoinQueue>,
    mut replies: EventWriter<Reply>,
) {
    for event in clicks.read() {
        let menu = open_menus
            .get(event.client)
            .ok()
            .and_then(|open| menus.get(open.entity).ok());
        let Some(menu) = menu else {
            continue;
        };
        let Some(entry) = clicked(event).and_then(|slot| menu.entries.get(slot)) else {
            continue;
        };
        let player = event.client;
        commands.entity(player).remove::<OpenInventory>();
        match (menu.purpose, entry) {
            (Purpose::Join, map) => {
                queue.send(JoinQueue {
                    player,
                    mode: menu.mode,
                    map: map.clone(),
                });
            }
            (Purpose::Vote, Some(name)) => {
                let waiting = players.get(player).ok().filter(|p| p.life == Life::Waiting);
                let id = waiting.and_then(|p| p.match_id);
                let Some(mut game) = id.and_then(|id| matches.get_mut(id).ok()) else {
                    continue;
                };
                let found = maps.find(&settings, game.mode, Some(name));
                let Some(map) = found.filter(|_| !game.locked && !game.decided) else {
                    continue;
                };
                game.votes.insert(player, map.name.clone());
                let text = format!("You voted for {}.", map.title);
                replies.send(Reply::to_player(player, text));
            }
            (Purpose::Vote, None) => {}
        }
    }
}

/// Puts the waiting items back where they were: they cannot be moved or thrown
/// away.
fn keep_items(
    maps: Res<Maps>,
    settings: Res<Settings>,
    matches: Query<&Match, Without<Despawned>>,
    mut clicks: EventReader<ClickSlotEvent>,
    mut drops: EventReader<DropItemStackEvent>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
) {
    // Also in a menu, whose window holds the player's own slots.
    let clicked = clicks.read().map(|e| e.client);
    let dropped = drops.read().map(|e| e.client);
    let touched: HashSet<_> = clicked.chain(dropped).collect();
    for player in touched {
        let Ok(mut entry) = players.get_mut(player) else {
            continue;
        };
        let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
        if let Some(game) = game.filter(|_| entry.player.life == Life::Waiting) {
            items::clear(&mut entry);
            waiting_kit(&mut entry, game, &maps, &settings);
        }
    }
}

/// The map with the most votes. A tie goes to the current one.
fn winner(game: &Match, maps: &Maps, settings: &Settings) -> Option<Arc<Map>> {
    let mut votes: HashMap<&str, usize> = HashMap::new();
    for (player, name) in &game.votes {
        if game.roster.contains(player) {
            *votes.entry(name).or_insert(0) += 1;
        }
    }
    let most = *votes.values().max()?;
    if votes.get(game.map.name.as_str()) == Some(&most) {
        return None;
    }
    let mut fitting = maps.fitting(settings, game.mode);
    fitting
        .find(|map| votes.get(map.name.as_str()) == Some(&most))
        .cloned()
}

/// Counts the votes shortly before the start, and moves the match to the map
/// that won.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn decide(
    mut commands: Commands,
    server: Res<Server>,
    maps: Res<Maps>,
    settings: Res<Settings>,
    dimensions: Res<DimensionTypeRegistry>,
    biomes: Res<BiomeRegistry>,
    mut matches: Query<(Entity, &mut Match), Without<Despawned>>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
    mut created: EventWriter<MatchCreated>,
    mut replies: EventWriter<Reply>,
) {
    let tick = server.current_tick();
    for (_, mut game) in &mut matches {
        let Phase::Countdown(timer) = game.phase else {
            // A cancelled countdown opens the vote again.
            if game.phase == Phase::Waiting && game.decided {
                game.decided = false;
            }
            continue;
        };
        if game.decided || timer.left(tick) > DECIDE {
            continue;
        }
        game.decided = true;
        let Some(map) = winner(&game, &maps, &settings) else {
            continue;
        };
        let id: MatchId = commands.spawn_empty().id();
        let mut next = Match::new(game.mode, map);
        next.phase = game.phase;
        next.decided = true;
        next.forced = game.forced;
        next.roster = std::mem::take(&mut game.roster);
        for &player in &next.roster {
            if let Ok(mut entry) = players.get_mut(player) {
                commands.entity(player).remove::<OpenInventory>();
                player::enter_match(&mut entry, id, tick);
                let text = format!("The vote is in: {}.", next.map.title);
                replies.send(Reply::to_player(player, text));
            }
        }
        game.phase = Phase::Closing(Timer::after(tick, matches::CLOSING_TICKS));
        created.send(MatchCreated {
            id,
            mode: next.mode,
        });
        let layer = next.map.layer(&dimensions, &biomes, &server);
        commands.entity(id).insert((next, layer));
    }
}

/// Removes the menus that nobody has open any more.
fn tidy(
    mut commands: Commands,
    menus: Query<Entity, (With<MapMenu>, Without<Despawned>)>,
    open: Query<&OpenInventory, Without<Despawned>>,
) {
    for menu in &menus {
        if open.iter().all(|open| open.entity != menu) {
            commands.entity(menu).despawn();
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<ChooseMap>()
        .add_systems(
            Update,
            (use_items, pick, choose)
                .chain()
                .in_set(GameSet::Act)
                // What is chosen is queued in the same tick.
                .before(super::queue::QueueSystems),
        )
        .add_systems(
            Update,
            (
                decide
                    .in_set(GameSet::Lifecycle)
                    .before(matches::MatchSystems),
                (keep_items, tidy).in_set(GameSet::Present),
            ),
        );
}

#[cfg(test)]
mod tests;
