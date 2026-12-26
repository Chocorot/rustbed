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
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;

use super::commands::{CommandInvoked, Reply, Sender};
use super::matches::{self, Maps, Match, MatchId, Phase};
use super::player::{self, Life, Player, PlayerQuery, PlayerQueryItem};
use super::queue::JoinQueue;
use super::signals::MatchCreated;
use super::stats::Profile;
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
/// Where the maps of a page are shown: three rows of seven.
const MAP_SLOTS: [u16; 21] = [
    10, 11, 12, 13, 14, 15, 16, 19, 20, 21, 22, 23, 24, 25, 28, 29, 30, 31, 32, 33, 34,
];
/// The row below them.
const BEFORE_SLOT: u16 = 45;
const RANDOM_SLOT: u16 = 47;
const LAST_SLOT: u16 = 49;
const FAVORITE_SLOT: u16 = 51;
const NEXT_SLOT: u16 = 53;

/// Opens a map menu for a player.
#[derive(Event, Clone, Copy, Debug)]
pub struct ChooseMap {
    pub player: Entity,
    pub mode: Mode,
    pub purpose: Purpose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The small menu of a lobby guide.
    Guide,
    /// Choosing a map to join, from the lobby.
    Select,
    /// A vote for the map of the match one waits in.
    Vote,
}

/// An open map menu. The entity also holds its `Inventory`.
#[derive(Component)]
pub struct MapMenu {
    pub player: Entity,
    pub mode: Mode,
    pub purpose: Purpose,
    page: usize,
    /// The names of the maps, in the order in which they were first shown. A
    /// new favorite moves nothing while the menu is open.
    order: Vec<String>,
}

/// What a slot of a menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Joins any map of the mode.
    Play,
    Map(String),
    AnyFavorite,
    /// Opens the maps, or goes back to the small menu.
    Open(Purpose),
    Page(usize),
    Rejoin,
    Close,
}

/// All that a menu shows.
#[derive(bevy_ecs::system::SystemParam)]
struct Contents<'w, 's> {
    maps: Res<'w, Maps>,
    settings: Res<'w, Settings>,
    matches: Query<'w, 's, &'static Match, Without<Despawned>>,
    players: Query<'w, 's, (&'static Username, &'static Player, Option<&'static Profile>)>,
}

type Shown = Vec<(u16, Choice, ItemStack)>;

impl Contents<'_, '_> {
    fn favorites(&self, player: Entity) -> &[String] {
        let profile = self.players.get(player).ok().and_then(|found| found.2);
        profile.map_or(&[], |profile| &profile.favorite_maps)
    }

    /// The maps of a mode, a player's favorites first, then by name.
    fn sorted(&self, menu: &MapMenu) -> Vec<String> {
        let favorites = self.favorites(menu.player);
        let mut maps: Vec<_> = self.maps.fitting(&self.settings, menu.mode).collect();
        maps.sort_by_key(|map| (!favorites.contains(&map.name), map.title.to_lowercase()));
        maps.into_iter().map(|map| map.name.clone()).collect()
    }

    /// One of a player's favorites, rather one that others wait for.
    fn any_favorite(&self, player: Entity, mode: Mode) -> Option<String> {
        let favorites = self.favorites(player);
        let fitting = self.maps.fitting(&self.settings, mode);
        let names: Vec<_> = fitting
            .map(|map| &map.name)
            .filter(|name| favorites.contains(name))
            .collect();
        let waiting = names.iter().find(|name| {
            let mut games = self.matches.iter();
            games.any(|game| {
                game.mode == mode && game.locked && game.open() && game.map.name == ***name
            })
        });
        let any = || names.get(rand::random::<usize>() % names.len().max(1));
        waiting.or_else(any).map(|name| (*name).clone())
    }

    /// What is in a menu now.
    fn of(&self, menu: &MapMenu) -> Shown {
        match menu.purpose {
            Purpose::Guide => self.guide(menu),
            Purpose::Select | Purpose::Vote => self.list(menu),
        }
    }

    fn guide(&self, menu: &MapMenu) -> Shown {
        let mode = menu.mode.name();
        let lines = |lines: &[&str]| {
            lines
                .iter()
                .map(|&line| line.to_owned())
                .collect::<Vec<_>>()
        };
        let mut shown = vec![
            (
                12,
                Choice::Play,
                named(
                    ItemStack::new(ItemKind::RedBed, 1, None),
                    &format!("§aBed Wars ({mode})"),
                    &lines(&["§7Join a game on any map.", "", "§eClick to play!"]),
                ),
            ),
            (
                14,
                Choice::Open(Purpose::Select),
                named(
                    ItemStack::new(ItemKind::OakSign, 1, None),
                    &format!("§aMap Selector ({mode})"),
                    &lines(&["§7Pick the map you want to play.", "", "§eClick to browse!"]),
                ),
            ),
            (
                31,
                Choice::Close,
                shop::button(ItemKind::Barrier, "Close", "red"),
            ),
        ];
        let found = self.players.get(menu.player);
        if found.is_ok_and(|(name, ..)| self.matches.iter().any(|game| game.keeps(&name.0))) {
            let pearl = ItemStack::new(ItemKind::EnderPearl, 1, None);
            let text = lines(&["§7Your match still goes on.", "", "§eClick to rejoin!"]);
            shown.push((35, Choice::Rejoin, named(pearl, "§aRejoin", &text)));
        }
        shown
    }

    fn list(&self, menu: &MapMenu) -> Shown {
        let found = self.players.get(menu.player).ok();
        let profile = found.and_then(|found| found.2);
        let own = found.and_then(|(_, player, _)| self.matches.get(player.match_id?).ok());
        let vote = menu.purpose == Purpose::Vote;
        let find = |name: &String| self.maps.find(&self.settings, menu.mode, Some(name));
        let maps: Vec<_> = menu.order.iter().filter_map(find).collect();
        let mut shown = Vec::new();
        let on_page = maps.iter().skip(menu.page * MAP_SLOTS.len());
        for (map, slot) in on_page.zip(MAP_SLOTS) {
            let favorite = self.favorites(menu.player).contains(&map.name);
            let mut lines = vec![format!("§8{}", menu.mode.name()), String::new()];
            if !map.author.is_empty() {
                lines.push(format!("§7By: §f{}", map.author));
            }
            if vote {
                let votes = own.map_or(0, |game| {
                    game.votes
                        .values()
                        .filter(|name| **name == map.name)
                        .count()
                });
                lines.push(format!("§7Votes: §a{votes}"));
            } else {
                let games = self.matches.iter().filter(|game| {
                    game.mode == menu.mode && game.map.name == map.name && game.open()
                });
                let (games, waiting) = games.fold((0, 0), |(games, waiting), game| {
                    (games + 1, waiting + game.roster.len())
                });
                lines.push(format!("§7Open Games: §a{games}"));
                lines.push(format!("§7Players Waiting: §a{waiting}"));
            }
            let played = profile.and_then(|profile| profile.maps_played.get(&map.name));
            lines.push(format!("§7Times Played: §a{}", played.unwrap_or(&0)));
            lines.push(String::new());
            lines.push(if vote {
                "§eClick to vote!".into()
            } else {
                "§eClick to play!".into()
            });
            lines.push("§eRight-click to toggle favorite!".into());
            let star = if favorite { "§6✯ " } else { "" };
            // Map names come from strangers. `Map::title` has no color codes.
            let name = format!("{star}§a{}", map.title);
            let icon = if favorite {
                ItemKind::FilledMap
            } else {
                ItemKind::Paper
            };
            let icon = named(ItemStack::new(icon, 1, None), &name, &lines);
            shown.push((slot, Choice::Map(map.name.clone()), icon));
        }
        let arrow = |name| shop::button(ItemKind::Arrow, name, "green");
        if menu.page > 0 {
            shown.push((
                BEFORE_SLOT,
                Choice::Page(menu.page - 1),
                arrow("Previous Page"),
            ));
        }
        if maps.len() > (menu.page + 1) * MAP_SLOTS.len() {
            shown.push((NEXT_SLOT, Choice::Page(menu.page + 1), arrow("Next Page")));
        }
        if vote {
            let close = shop::button(ItemKind::Barrier, "Close", "red");
            shown.push((LAST_SLOT, Choice::Close, close));
        } else {
            let icon = shop::button(ItemKind::Compass, "Random Map", "green");
            shown.push((RANDOM_SLOT, Choice::Play, icon));
            let icon = shop::button(ItemKind::Diamond, "Random Favorite", "green");
            shown.push((FAVORITE_SLOT, Choice::AnyFavorite, icon));
            let back = Choice::Open(Purpose::Guide);
            shown.push((LAST_SLOT, back, shop::back_button()));
        }
        shown
    }
}

fn named(mut stack: ItemStack, name: &str, lore: &[String]) -> ItemStack {
    shop::describe(&mut stack, name, "white", lore);
    stack
}

/// The items that a player waits with.
pub fn waiting_kit(entry: &mut PlayerQueryItem, game: &Match, maps: &Maps, settings: &Settings) {
    let leave = items::tagged(ItemKind::RedBed, 1, LEAVE);
    let leave = named(
        leave,
        "§cReturn to Lobby",
        &["§7Right-click to leave.".into()],
    );
    entry.inventory.set_slot(LEAVE_SLOT, leave);
    if !game.locked && maps.fitting(settings, game.mode).count() > 1 {
        let vote = items::tagged(ItemKind::Paper, 1, VOTE);
        let vote = named(vote, "§aMap Vote", &["§7Right-click to vote.".into()]);
        entry.inventory.set_slot(VOTE_SLOT, vote);
    }
}

/// Keeps what the open menus show up to date.
fn draw(contents: Contents, mut menus: Query<(&mut MapMenu, &mut Inventory), Without<Despawned>>) {
    for (mut menu, mut window) in &mut menus {
        if menu.order.is_empty() {
            menu.order = contents.sorted(&menu);
        }
        let mut slots = vec![ItemStack::EMPTY; usize::from(window.slot_count())];
        for (slot, _, stack) in contents.of(&menu) {
            slots[usize::from(slot)] = stack;
        }
        for (slot, stack) in (0..).zip(slots) {
            if *window.slot(slot) != stack {
                window.set_slot(slot, stack);
            }
        }
    }
}

/// The slot of a menu that a player chose, with either button.
pub(super) fn clicked(event: &ClickSlotEvent) -> Option<usize> {
    let chosen = event.window_id != 0
        && matches!(event.mode, ClickMode::Click | ClickMode::ShiftClick)
        && matches!(event.button, 0 | 1);
    usize::try_from(event.slot_id).ok().filter(|_| chosen)
}

/// Opens the menus that were asked for. `draw` fills them in the same tick.
fn choose(
    mut commands: Commands,
    mut wanted: EventReader<ChooseMap>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
) {
    for request in wanted.read() {
        let Ok(mut entry) = players.get_mut(request.player) else {
            continue;
        };
        let mode = request.mode.name();
        let (kind, title) = match request.purpose {
            Purpose::Guide => (InventoryKind::Generic9x4, format!("Play Bed Wars {mode}")),
            Purpose::Select => (InventoryKind::Generic9x6, format!("Bed Wars {mode}: Maps")),
            Purpose::Vote => (InventoryKind::Generic9x6, "Map Vote".to_owned()),
        };
        let mut inventory = Inventory::with_title(kind, title);
        inventory.readonly = true;
        let menu = MapMenu {
            player: request.player,
            mode: request.mode,
            purpose: request.purpose,
            page: 0,
            order: Vec::new(),
        };
        let menu = commands.spawn((inventory, menu)).id();
        shop::open(&mut commands, request.player, &mut entry, menu);
    }
}

/// What a player does with the items of the waiting area.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn use_items(
    mut commands: Commands,
    server: Res<Server>,
    layers: Res<Layers>,
    mut menus: EventWriter<ChooseMap>,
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
            }
            Some(VOTE) => {
                let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
                let Some(game) = game.filter(|game| !game.locked && !game.decided) else {
                    replies.send(Reply::to_player(player, "The map is already chosen."));
                    continue;
                };
                menus.send(ChooseMap {
                    player,
                    mode: game.mode,
                    purpose: Purpose::Vote,
                });
            }
            _ => {}
        }
    }
}

/// The ways to change what a click is about.
#[derive(bevy_ecs::system::SystemParam)]
struct Answers<'w> {
    queue: EventWriter<'w, JoinQueue>,
    menus: EventWriter<'w, ChooseMap>,
    commands: EventWriter<'w, CommandInvoked>,
    replies: EventWriter<'w, Reply>,
}

/// A click in a map menu.
#[allow(clippy::type_complexity)] // A system asks for all that it uses.
fn pick(
    mut commands: Commands,
    mut clicks: EventReader<ClickSlotEvent>,
    open_menus: Query<&OpenInventory, (With<Player>, Without<Despawned>)>,
    mut menus: Query<&mut MapMenu>,
    mut set: ParamSet<(
        Contents,
        Query<&mut Profile>,
        Query<&mut Match, Without<Despawned>>,
    )>,
    mut answers: Answers,
) {
    // Two clicks of one tick may both be on a menu that the first one closed.
    let mut closed = HashSet::new();
    for event in clicks.read() {
        let player = event.client;
        let Some(slot) = clicked(event).filter(|_| !closed.contains(&player)) else {
            continue;
        };
        let open = open_menus.get(player).ok();
        let Some(mut menu) = open.and_then(|open| menus.get_mut(open.entity).ok()) else {
            continue;
        };
        let shown = set.p0().of(&menu);
        let chosen = shown.into_iter().find(|(at, ..)| usize::from(*at) == slot);
        let Some((_, choice, _)) = chosen else {
            continue;
        };
        let mode = menu.mode;
        let join = |map| JoinQueue { player, mode, map };
        match choice {
            Choice::Map(name) if event.button == 1 => {
                if let Ok(mut profile) = set.p1().get_mut(player) {
                    let favorites = &mut profile.favorite_maps;
                    match favorites.iter().position(|map| *map == name) {
                        Some(index) => drop(favorites.remove(index)),
                        None => favorites.push(name),
                    }
                }
                continue;
            }
            Choice::Page(page) => {
                menu.page = page;
                continue;
            }
            Choice::Map(name) if menu.purpose == Purpose::Vote => {
                if let Some(text) = vote(&mut set, player, &name) {
                    answers.replies.send(Reply::to_player(player, text));
                }
            }
            Choice::Map(name) => drop(answers.queue.send(join(Some(name)))),
            Choice::Play => drop(answers.queue.send(join(None))),
            Choice::AnyFavorite => {
                let Some(map) = set.p0().any_favorite(player, mode) else {
                    let text = "You have no favorite maps for this mode.";
                    let reply = Reply::error(Sender::Player(player), text);
                    answers.replies.send(reply);
                    continue;
                };
                answers.queue.send(join(Some(map)));
            }
            Choice::Open(purpose) => {
                answers.menus.send(ChooseMap {
                    player,
                    mode,
                    purpose,
                });
            }
            Choice::Rejoin => {
                answers.commands.send(CommandInvoked {
                    sender: Sender::Player(player),
                    name: "rejoin",
                    args: Vec::new(),
                });
            }
            Choice::Close => {}
        }
        closed.insert(player);
        commands.entity(player).remove::<OpenInventory>();
    }
}

/// Notes a vote, and returns what to tell the player.
#[allow(clippy::type_complexity)]
fn vote(
    set: &mut ParamSet<(
        Contents,
        Query<&mut Profile>,
        Query<&mut Match, Without<Despawned>>,
    )>,
    player: Entity,
    name: &str,
) -> Option<String> {
    let contents = set.p0();
    let (_, voter, _) = contents.players.get(player).ok()?;
    let id = voter.match_id.filter(|_| voter.life == Life::Waiting)?;
    let mode = contents.matches.get(id).ok()?.mode;
    let map = contents.maps.find(&contents.settings, mode, Some(name))?;
    let mut matches = set.p2();
    let mut game = matches.get_mut(id).ok()?;
    if game.locked || game.decided {
        return None;
    }
    game.votes.insert(player, map.name.clone());
    Some(format!("You voted for {}.", map.title))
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
                (keep_items, tidy, draw).in_set(GameSet::Present),
            ),
        );
}

#[cfg(test)]
mod tests;
