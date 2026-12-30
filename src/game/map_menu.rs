//! Choosing a map: the menu at a lobby guide, and the leave item in the waiting
//! area.

use std::collections::HashSet;

use valence::interact_block::InteractBlockEvent;
use valence::interact_item::InteractItemEvent;
use valence::inventory::{ClickSlotEvent, DropItemStackEvent, InventoryKind, OpenInventory};
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;

use super::commands::{CommandInvoked, Reply, Sender};
use super::matches::{Foes, Maps, Match};
use super::player::{self, Life, Player, PlayerQuery, PlayerQueryItem};
use super::queue::{JoinQueue, PlayBots};
use super::stats::{BotChoice, Profile};
use super::{items, shop, GameSet, Layers};
use crate::arena::Mode;
use crate::bot::card::Level;
use crate::bot::play;
use crate::config::Settings;

const LEAVE: &str = "leave";
const LEAVE_SLOT: u16 = 44;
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
    /// Whom to play against, if not people.
    Bots,
    /// Choosing the map for that.
    BotMaps,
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
    /// The level of the bots, by name, or some of each.
    Level(Option<Level>),
    Count(usize),
    /// Any map for the match against bots.
    AnyMap,
    StartBots,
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
            games.any(|game| game.mode == mode && game.open() && game.map.name == ***name)
        });
        let any = || names.get(rand::random::<usize>() % names.len().max(1));
        waiting.or_else(any).map(|name| (*name).clone())
    }

    /// What is in a menu now.
    fn of(&self, menu: &MapMenu) -> Shown {
        match menu.purpose {
            Purpose::Guide => self.guide(menu),
            Purpose::Select | Purpose::BotMaps => self.list(menu),
            Purpose::Bots => self.bots(menu),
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
                    &format!("§aPlay Online ({mode})"),
                    &lines(&[
                        "§7Join a game against other",
                        "§7players, on any map.",
                        "",
                        "§eClick to play!",
                    ]),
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
        if play::possible(&self.settings, menu.mode) {
            let text = lines(&[
                "§7Your own game against",
                "§7computer players: §aNoob§7,",
                "§6Pro §7or §cYouTuber§7.",
                "",
                "§eClick to choose!",
            ]);
            let head = ItemStack::new(ItemKind::IronSword, 1, None);
            let name = format!("§aPlay with Bots ({mode})");
            let icon = named(head, &name, &text);
            shown.push((13, Choice::Open(Purpose::Bots), icon));
        }
        let found = self.players.get(menu.player);
        if found.is_ok_and(|(name, ..)| self.matches.iter().any(|game| game.keeps(&name.0))) {
            let pearl = ItemStack::new(ItemKind::EnderPearl, 1, None);
            let text = lines(&["§7Your match still goes on.", "", "§eClick to rejoin!"]);
            shown.push((35, Choice::Rejoin, named(pearl, "§aRejoin", &text)));
        }
        shown
    }

    /// What a player chose the last time.
    fn choice(&self, player: Entity) -> BotChoice {
        let profile = self.players.get(player).ok().and_then(|found| found.2);
        profile
            .map(|profile| profile.bots.clone())
            .unwrap_or_default()
    }

    fn bots(&self, menu: &MapMenu) -> Shown {
        let choice = self.choice(menu.player);
        let level = Level::find(&choice.level);
        let mark = |chosen: bool, name: &str, text: &[&str]| {
            let mut lines: Vec<_> = text.iter().map(|line| format!("§7{line}")).collect();
            lines.push(String::new());
            lines.push(
                if chosen {
                    "§aChosen"
                } else {
                    "§eClick to choose!"
                }
                .into(),
            );
            (
                format!("{}{name}", if chosen { "§a✔ " } else { "§7" }),
                lines,
            )
        };
        let mut shown = Vec::new();
        let levels = [
            (
                Some(Level::Noob),
                ItemKind::WoodenSword,
                &["Knows no tricks, but is not stupid."][..],
            ),
            (
                Some(Level::Pro),
                ItemKind::IronSword,
                &["Bridges fast, rushes, and", "W-taps most of the time."],
            ),
            (
                Some(Level::YouTuber),
                ItemKind::DiamondSword,
                &["Knows all there is to know."],
            ),
            (None, ItemKind::NetherStar, &["Some of each."]),
        ];
        for (slot, (value, icon, text)) in (10..).zip(levels) {
            let name = value.map_or("Mixed", Level::name);
            let (name, lines) = mark(value == level, name, text);
            let icon = named(ItemStack::new(icon, 1, None), &name, &lines);
            shown.push((slot, Choice::Level(value), icon));
        }
        for (slot, count) in (14..).zip(play::counts(menu.mode)) {
            let name = format!("{count} {}", if count == 1 { "bot" } else { "bots" });
            let (name, lines) = mark(choice.count == count, &name, &[]);
            let icon = ItemStack::new(ItemKind::PlayerHead, count as i8, None);
            shown.push((slot, Choice::Count(count), named(icon, &name, &lines)));
        }
        let map = choice.map.as_ref();
        let map = map.and_then(|name| self.maps.find(&self.settings, menu.mode, Some(name)));
        let map = map.map_or_else(|| "Any".to_owned(), |map| map.title.clone());
        let sign = ItemStack::new(ItemKind::OakSign, 1, None);
        let lines = [String::new(), "§eClick to change!".into()];
        let icon = named(sign, &format!("§aMap: §f{map}"), &lines);
        shown.push((29, Choice::Open(Purpose::BotMaps), icon));
        let start = ItemStack::new(ItemKind::EmeraldBlock, 1, None);
        let lines = [
            "§7Only your party comes along.".into(),
            "§7It does not count for statistics.".into(),
        ];
        shown.push((31, Choice::StartBots, named(start, "§a§lStart", &lines)));
        shown.push((33, Choice::Open(Purpose::Guide), shop::back_button()));
        shown
    }

    fn list(&self, menu: &MapMenu) -> Shown {
        let found = self.players.get(menu.player).ok();
        let profile = found.and_then(|found| found.2);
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
            let games = self
                .matches
                .iter()
                .filter(|game| game.mode == menu.mode && game.map.name == map.name && game.open());
            let (games, waiting) = games.fold((0, 0), |(games, waiting), game| {
                (games + 1, waiting + game.roster.len())
            });
            lines.push(format!("§7Open Games: §a{games}"));
            lines.push(format!("§7Players Waiting: §a{waiting}"));
            let played = profile.and_then(|profile| profile.maps_played.get(&map.name));
            lines.push(format!("§7Times Played: §a{}", played.unwrap_or(&0)));
            lines.push(String::new());
            lines.push("§eClick to play!".into());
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
        let for_bots = menu.purpose == Purpose::BotMaps;
        let icon = shop::button(ItemKind::Compass, "Random Map", "green");
        let any = if for_bots {
            Choice::AnyMap
        } else {
            Choice::Play
        };
        shown.push((RANDOM_SLOT, any, icon));
        if !for_bots {
            let icon = shop::button(ItemKind::Diamond, "Random Favorite", "green");
            shown.push((FAVORITE_SLOT, Choice::AnyFavorite, icon));
        }
        let back = Choice::Open(if for_bots {
            Purpose::Bots
        } else {
            Purpose::Guide
        });
        shown.push((LAST_SLOT, back, shop::back_button()));
        shown
    }
}

fn named(mut stack: ItemStack, name: &str, lore: &[String]) -> ItemStack {
    shop::describe(&mut stack, name, "white", lore);
    stack
}

/// The item that a player waits with.
pub fn waiting_kit(entry: &mut PlayerQueryItem) {
    let leave = items::tagged(ItemKind::RedBed, 1, LEAVE);
    let leave = named(
        leave,
        "§cReturn to Lobby",
        &["§7Right-click to leave.".into()],
    );
    entry.inventory.set_slot(LEAVE_SLOT, leave);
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
            Purpose::Select | Purpose::BotMaps => {
                (InventoryKind::Generic9x6, format!("Bed Wars {mode}: Maps"))
            }
            Purpose::Bots => (InventoryKind::Generic9x4, format!("Bots: Bed Wars {mode}")),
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

/// Leaves the waiting area with the item for it.
fn use_items(
    mut commands: Commands,
    server: Res<Server>,
    layers: Res<Layers>,
    mut used: EventReader<InteractItemEvent>,
    mut clicked: EventReader<InteractBlockEvent>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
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
        if items::tag(held) == Some(LEAVE) {
            let tick = server.current_tick();
            player::return_to_lobby(&mut commands, player, &mut entry, layers.lobby, tick);
        }
    }
}

/// The ways to change what a click is about.
#[derive(bevy_ecs::system::SystemParam)]
struct Answers<'w> {
    queue: EventWriter<'w, JoinQueue>,
    bots: EventWriter<'w, PlayBots>,
    menus: EventWriter<'w, ChooseMap>,
    commands: EventWriter<'w, CommandInvoked>,
    replies: EventWriter<'w, Reply>,
}

/// A click in a map menu.
fn pick(
    mut commands: Commands,
    mut clicks: EventReader<ClickSlotEvent>,
    open_menus: Query<&OpenInventory, (With<Player>, Without<Despawned>)>,
    mut menus: Query<&mut MapMenu>,
    mut set: ParamSet<(Contents, Query<&mut Profile>)>,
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
        let mut change = |to: &dyn Fn(&mut BotChoice)| {
            if let Ok(mut profile) = set.p1().get_mut(player) {
                to(&mut profile.bots);
            }
        };
        let bots = ChooseMap {
            player,
            mode,
            purpose: Purpose::Bots,
        };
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
            Choice::Level(level) => {
                change(&|bots| bots.level = level.map_or("", Level::name).to_owned());
                continue;
            }
            Choice::Count(count) => {
                change(&|bots| bots.count = count);
                continue;
            }
            Choice::AnyMap => {
                change(&|bots| bots.map = None);
                answers.menus.send(bots);
            }
            Choice::Map(name) if menu.purpose == Purpose::BotMaps => {
                change(&|bots| bots.map = Some(name.clone()));
                answers.menus.send(bots);
            }
            Choice::StartBots => {
                let choice = set.p0().choice(player);
                let map = choice.map.filter(|name| {
                    let contents = set.p0();
                    contents
                        .maps
                        .find(&contents.settings, mode, Some(name))
                        .is_some()
                });
                answers.bots.send(PlayBots {
                    join: join(map),
                    foes: Foes {
                        level: Level::find(&choice.level),
                        count: choice.count,
                        watched: false,
                    },
                });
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

/// Puts the waiting item back where it was: it cannot be moved or thrown away.
fn keep_items(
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
        if entry.player.life == Life::Waiting {
            items::clear(&mut entry);
            waiting_kit(&mut entry);
        }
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
        .add_systems(Update, (keep_items, tidy, draw).in_set(GameSet::Present));
}

#[cfg(test)]
mod tests;
