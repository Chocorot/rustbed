//! Choosing a map: the menus at a lobby guide, and the items in the waiting area.
//! How they look is in `menus.toml`.

use std::collections::HashSet;

use valence::interact_block::InteractBlockEvent;
use valence::interact_item::InteractItemEvent;
use valence::inventory::{ClickSlotEvent, DropItemStackEvent, OpenInventory};
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;

use super::bots::{self, Level};
use super::commands::{CommandInvoked, ConsoleCommand, Reply, Sender};
use super::matches::{Foes, Maps, Match};
use super::player::{self, Life, Player, PlayerQuery, PlayerQueryItem};
use super::queue::{JoinQueue, PlayBots};
use super::stats::{BotChoice, Profile};
use super::{items, menu, shop, GameSet, Layers};
use crate::arena::Mode;
use crate::config::{Does, Menu, Menus, Settings};
use crate::template::Template;

/// Opens a map menu for a player.
#[derive(Event, Clone, Debug)]
pub struct ChooseMap {
    pub player: Entity,
    pub mode: Mode,
    pub purpose: Purpose,
    /// The menus that led to it, for the way back.
    pub trail: Vec<Purpose>,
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

impl Purpose {
    fn menu(self, menus: &Menus) -> &Menu {
        match self {
            Self::Guide => &menus.play,
            Self::Select | Self::BotMaps => &menus.maps,
            Self::Bots => &menus.bots,
        }
    }
}

/// An open map menu. The entity also holds its `Inventory`.
#[derive(Component)]
pub struct MapMenu {
    pub player: Entity,
    pub mode: Mode,
    pub purpose: Purpose,
    trail: Vec<Purpose>,
    page: usize,
    /// The names of the maps, in the order in which they were first shown. A
    /// new favorite moves nothing while the menu is open.
    order: Vec<String>,
}

/// What a slot of a menu does.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Nothing,
    /// Joins any map of the mode.
    Play,
    Map(String),
    AnyFavorite,
    Open(Purpose),
    /// To the menu before this one.
    Back,
    Page(usize),
    Rejoin,
    Close,
    /// The level of the bots, by name, or some of each.
    Level(Option<Level>),
    Count(usize),
    /// Any map for the match against bots.
    AnyMap,
    StartBots,
    Command(Template),
}

/// All that a menu shows.
#[derive(bevy_ecs::system::SystemParam)]
struct Contents<'w, 's> {
    menus: Res<'w, Menus>,
    crew: Res<'w, bots::Crew>,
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

    /// What a player chose the last time.
    fn choice(&self, player: Entity) -> BotChoice {
        let profile = self.players.get(player).ok().and_then(|found| found.2);
        profile
            .map(|profile| profile.bots.clone())
            .unwrap_or_default()
    }

    /// What an item does in a menu now, and whether that is what the player
    /// chose. `None` if there is nothing for it to do.
    fn does(&self, menu: &MapMenu, does: &Does, pages: usize) -> Option<(Choice, bool)> {
        let for_bots = menu.purpose == Purpose::BotMaps;
        let choice = match does {
            Does::Nothing | Does::Leave => Choice::Nothing,
            Does::Play => Choice::Play,
            Does::Maps if menu.purpose == Purpose::Bots => Choice::Open(Purpose::BotMaps),
            Does::Maps => Choice::Open(Purpose::Select),
            Does::Bots => bots::possible(&self.settings, *self.crew, menu.mode)
                .then_some(Choice::Open(Purpose::Bots))?,
            Does::Rejoin => {
                let (name, ..) = self.players.get(menu.player).ok()?;
                let mut games = self.matches.iter();
                games
                    .any(|game| game.keeps(&name.0))
                    .then_some(Choice::Rejoin)?
            }
            Does::Back => (!menu.trail.is_empty()).then_some(Choice::Back)?,
            Does::Close => Choice::Close,
            Does::Random if for_bots => Choice::AnyMap,
            Does::Random => Choice::Play,
            Does::Favorite => (!for_bots).then_some(Choice::AnyFavorite)?,
            Does::Previous => Choice::Page(menu.page.checked_sub(1)?),
            Does::Next => (menu.page + 1 < pages).then_some(Choice::Page(menu.page + 1))?,
            Does::Level(level) => {
                let chosen = Level::find(&self.choice(menu.player).level) == *level;
                return Some((Choice::Level(*level), chosen));
            }
            Does::Count(count) => {
                let most = bots::most(menu.mode);
                // A number that is not less than the most is the same as it.
                let count = count.map_or(Some(most), |count| (count < most).then_some(count))?;
                let chosen = self.choice(menu.player).count.min(most) == count;
                return Some((Choice::Count(count), chosen));
            }
            Does::Start => Choice::StartBots,
            Does::Command(line) => Choice::Command(line.clone()),
            // `of` places the maps. The rest is of other menus.
            Does::Map | Does::Player | Does::Teleporter | Does::Speed | Does::Again => return None,
        };
        Some((choice, false))
    }

    /// A value for the texts of a menu, but for those of a map on the list.
    fn value(&self, menu: &MapMenu, name: &str, count: Option<usize>, pages: usize) -> String {
        match name {
            "mode" => menu.mode.name().to_owned(),
            "players" => {
                let games = self.matches.iter().filter(|game| game.mode == menu.mode);
                let games = games.filter(|game| game.foes.is_none());
                games
                    .map(|game| game.roster.len())
                    .sum::<usize>()
                    .to_string()
            }
            "page" => (menu.page + 1).to_string(),
            "pages" => pages.to_string(),
            "bots" => match count.unwrap_or_else(|| self.choice(menu.player).count) {
                1 => "1 bot".to_owned(),
                count => format!("{count} bots"),
            },
            "map" if menu.purpose == Purpose::Bots => {
                let map = self.choice(menu.player).map;
                let find = |name| self.maps.find(&self.settings, menu.mode, Some(name));
                let map = map.as_deref().and_then(find);
                map.map_or_else(|| "Any".to_owned(), |map| map.title.clone())
            }
            _ => String::new(),
        }
    }

    /// What is in a menu now.
    fn of(&self, menu: &MapMenu) -> Shown {
        let spec = menu.purpose.menu(&self.menus);
        let find = |name: &String| self.maps.find(&self.settings, menu.mode, Some(name));
        let maps: Vec<_> = menu.order.iter().filter_map(find).collect();
        let on_page = spec.many(&Does::Map).count().max(1);
        let pages = maps.len().div_ceil(on_page).max(1);
        let mut shown = Shown::new();
        let page = maps.iter().skip(menu.page * on_page);
        for (map, (slot, item)) in page.zip(spec.many(&Does::Map)) {
            let games = self
                .matches
                .iter()
                .filter(|game| game.mode == menu.mode && game.map.name == map.name && game.open());
            let (games, waiting) = games.fold((0, 0), |(games, waiting), game| {
                (games + 1, waiting + game.roster.len())
            });
            let profile = self.players.get(menu.player).ok().and_then(|found| found.2);
            let played = profile.and_then(|profile| profile.maps_played.get(&map.name));
            // Map names come from strangers. `Map::title` has no color codes.
            let value = |name: &str| match name {
                "map" => map.title.clone(),
                "author" => map.author.clone(),
                "games" => games.to_string(),
                "waiting" => waiting.to_string(),
                "played" => played.unwrap_or(&0).to_string(),
                name => self.value(menu, name, None, pages),
            };
            let favorite = self.favorites(menu.player).contains(&map.name);
            let stack = menu::stack(item, favorite, &value);
            shown.push((slot, Choice::Map(map.name.clone()), stack));
        }
        for item in &spec.items {
            let Some((choice, chosen)) = self.does(menu, &item.does, pages) else {
                continue;
            };
            let count = match choice {
                Choice::Count(count) => Some(count),
                _ => None,
            };
            let value = |name: &str| self.value(menu, name, count, pages);
            let stack = menu::stack(item, chosen, &value);
            for &slot in &item.slots {
                if shown.iter().all(|(taken, ..)| *taken != slot) {
                    shown.push((slot, choice.clone(), stack.clone()));
                }
            }
        }
        shown
    }
}

/// The items that a player waits with.
pub fn waiting_kit(entry: &mut PlayerQueryItem, menus: &Menus) {
    for item in &menus.waiting.items {
        let stack = menu::stack(item, false, &|_| String::new());
        for slot in &item.slots {
            entry.inventory.set_slot(menu::HOTBAR + slot, stack.clone());
        }
    }
}

/// Keeps what the open menus show up to date.
fn draw(contents: Contents, mut menus: Query<(&mut MapMenu, &mut Inventory), Without<Despawned>>) {
    for (mut menu, mut window) in &mut menus {
        if menu.order.is_empty() {
            menu.order = contents.sorted(&menu);
        }
        let shown = contents.of(&menu).into_iter();
        let shown = shown.map(|(slot, _, stack)| (slot, stack));
        menu::fill(menu.purpose.menu(&contents.menus), &mut window, shown);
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
    menus: Res<Menus>,
    mut wanted: EventReader<ChooseMap>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
) {
    for request in wanted.read() {
        let Ok(mut entry) = players.get_mut(request.player) else {
            continue;
        };
        let spec = request.purpose.menu(&menus);
        // The mode is the only value of a title.
        let title = spec.title.fill(|_| request.mode.name().to_owned());
        let inventory = menu::window(spec, title, u16::MAX);
        let menu = MapMenu {
            player: request.player,
            mode: request.mode,
            purpose: request.purpose,
            trail: request.trail.clone(),
            page: 0,
            order: Vec::new(),
        };
        let menu = commands.spawn((inventory, menu)).id();
        shop::open(&mut commands, request.player, &mut entry, menu);
    }
}

/// The items of the waiting area, of which one leaves it.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn use_items(
    mut commands: Commands,
    menus: Res<Menus>,
    names: Query<&Username>,
    mut typed: EventWriter<ConsoleCommand>,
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
        let held = entry.held.slot() - menu::HOTBAR;
        let mut items = menus.waiting.items.iter();
        match items
            .find(|item| item.slots.contains(&held))
            .map(|item| &item.does)
        {
            Some(Does::Leave) => {
                let tick = server.current_tick();
                player::return_to_lobby(&mut commands, player, &mut entry, layers.lobby, tick);
            }
            Some(Does::Command(line)) => {
                typed.send(ConsoleCommand {
                    sender: Sender::Player(player),
                    text: line.fill(|_| names.get(player).map_or("", |name| &name.0).to_owned()),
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
    bots: EventWriter<'w, PlayBots>,
    menus: EventWriter<'w, ChooseMap>,
    commands: EventWriter<'w, CommandInvoked>,
    typed: EventWriter<'w, ConsoleCommand>,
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
        let back = || {
            let mut trail = menu.trail.clone();
            ChooseMap {
                player,
                mode,
                purpose: trail.pop().unwrap_or(Purpose::Bots),
                trail,
            }
        };
        match choice {
            Choice::Nothing => continue,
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
                answers.menus.send(back());
            }
            Choice::Map(name) if menu.purpose == Purpose::BotMaps => {
                change(&|bots| bots.map = Some(name.clone()));
                answers.menus.send(back());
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
                let mut trail = menu.trail.clone();
                trail.push(menu.purpose);
                answers.menus.send(ChooseMap {
                    player,
                    mode,
                    purpose,
                    trail,
                });
            }
            Choice::Back => drop(answers.menus.send(back())),
            Choice::Command(line) => {
                let contents = set.p0();
                let name = contents.players.get(player).map(|found| found.0 .0.clone());
                answers.typed.send(ConsoleCommand {
                    sender: Sender::Player(player),
                    text: line.fill(|_| name.clone().unwrap_or_default()),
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
    menus: Res<Menus>,
    mut clicks: EventReader<ClickSlotEvent>,
    mut drops: EventReader<DropItemStackEvent>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
) {
    // Also in a menu, whose window holds the player's own slots.
    let clicked = clicks.read().map(|e| e.client);
    let dropped = drops.read().map(|e| e.client);
    let mut touched: HashSet<_> = clicked.chain(dropped).collect();
    if menus.is_changed() {
        touched.extend(players.iter().map(|entry| entry.entity));
    }
    for player in touched {
        let Ok(mut entry) = players.get_mut(player) else {
            continue;
        };
        if entry.player.life == Life::Waiting {
            items::clear(&mut entry);
            waiting_kit(&mut entry, &menus);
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
