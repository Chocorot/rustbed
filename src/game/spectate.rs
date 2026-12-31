//! Those who are dead or out: they fly over the match unseen, and those who are
//! out for good have items to watch others, fly faster, play again or leave. Ops
//! can watch any match so, with `/spectate`.
//!
//! Their entities move to a layer of their own, which only they can see, so no
//! living client can see, hit or bump into them.

use valence::abilities::{FlyingSpeed, PlayerAbilitiesFlags};
use valence::event_loop::PacketEvent;
use valence::inventory::{ClickSlotEvent, DropItemStackEvent, OpenInventory};
use valence::prelude::*;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::{
    HandSwingC2s, PlayerActionC2s, PlayerInteractBlockC2s, PlayerInteractEntityC2s,
    PlayerInteractItemC2s,
};

use super::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, ConsoleCommand, Permission, Reply, Sender,
};
use super::matches::{Match, MatchId, MatchScoped};
use super::physics::{self, Solids};
use super::player::{self, Life, Player, PlayerQuery, PlayerQueryItem};
use super::queue::JoinQueue;
use super::reconnect::{Departures, Leaver};
use super::ui::{Priority, ShowActionBar};
use super::{format, items, map_menu, menu, shop, GameSet, Layers};
use crate::config::{Does, Gameplay, Menus, Say, Spectating, Texts};
use crate::template::Template;

const SPEEDS: u8 = 5;
/// How often the menu of the living is drawn again, in ticks.
const MENU_TICKS: i64 = 10;
/// Swings with fewer ticks between them are one press that is held.
const HELD_TICKS: i64 = 4;
/// A swing this soon after a right click or a drop belongs to that.
const OTHER_TICKS: i64 = 2;

/// The layer of a match that holds its spectators.
#[derive(Component)]
pub struct Ghosts(pub Entity);

/// Whom a player who comes to watch wants to see first.
#[derive(Component)]
struct Wanted(Entity);

/// A player who is out for good, or who only watches.
#[derive(Component)]
pub struct Spectator {
    speed: u8,
    menu: Option<Teleporter>,
    /// The team and player that they last went to.
    last: Option<(usize, Entity)>,
    /// The tick of the last use of an item, of the last click on a player or
    /// drop, and of the last swing.
    used: i64,
    other: i64,
    swung: i64,
}

impl Default for Spectator {
    fn default() -> Self {
        let long_ago = i64::MIN / 2;
        Self {
            speed: 0,
            menu: None,
            last: None,
            used: long_ago,
            other: long_ago,
            swung: long_ago,
        }
    }
}

/// The open menu of the living.
struct Teleporter {
    window: Entity,
    /// Everyone who was alive when it opened, so that nobody changes places.
    targets: Vec<Entity>,
    page: usize,
}

fn add_layers(mut commands: Commands, server: Res<Server>, matches: Query<Entity, Added<Match>>) {
    for id in &matches {
        let layer = commands
            .spawn((EntityLayer::new(&server), MatchScoped(id)))
            .id();
        commands.entity(id).insert(Ghosts(layer));
    }
}

/// Moves players in and out of the spectator layer as they die and come back.
fn hide(
    matches: Query<&Ghosts, With<Match>>,
    mut players: Query<
        (
            &Player,
            &VisibleChunkLayer,
            &mut EntityLayerId,
            &mut VisibleEntityLayers,
        ),
        Without<Despawned>,
    >,
) {
    for (player, chunks, mut layer, mut visible) in &mut players {
        let Some(ghosts) = player.match_id.and_then(|id| matches.get(id).ok()) else {
            continue;
        };
        match player.life {
            Life::Respawning(_) | Life::Eliminated | Life::ComingToWatch(_) => {
                if layer.0 != ghosts.0 {
                    layer.0 = ghosts.0;
                    visible.0.insert(ghosts.0);
                }
            }
            Life::Alive if layer.0 != chunks.0 => {
                layer.0 = chunks.0;
                visible.0.remove(&ghosts.0);
            }
            _ => {}
        }
    }
}

/// Gives a spectator the items of the hotbar.
fn hand_out(inventory: &mut Inventory, menus: &Menus, player: &Player, speed: u8) {
    for item in &menus.spectator.items {
        // Who never played has nothing to play again.
        if item.does == Does::Again && player.team.is_none() {
            continue;
        }
        let mut stack = menu::stack(item, false, &|_| (speed + 1).to_string());
        if item.does == Does::Speed {
            // The number on it shows the setting too.
            stack = stack.with_count(speed as i8 + 1);
        }
        for slot in &item.slots {
            inventory.set_slot(menu::HOTBAR + slot, stack.clone());
        }
    }
}

type Equipped<'a> = (
    Entity,
    &'a Player,
    &'a mut Inventory,
    &'a mut PlayerAbilitiesFlags,
    &'a mut FlyingSpeed,
    Option<&'a Spectator>,
);

/// Hands out the items of those who are out, keeps them in the air, and takes
/// it all back when they leave.
fn equip(
    mut commands: Commands,
    gameplay: Res<Gameplay>,
    menus: Res<Menus>,
    mut drops: EventReader<DropItemStackEvent>,
    mut players: Query<Equipped, Without<Despawned>>,
) {
    let dropped: Vec<_> = drops.read().map(|event| event.client).collect();
    for (entity, player, mut inventory, mut abilities, mut speed, spectator) in &mut players {
        let out = player.life == Life::Eliminated;
        match spectator {
            None if out => {
                hand_out(&mut inventory, &menus, player, 0);
                commands.entity(entity).insert(Spectator::default());
            }
            // The game mode switches flying off a tick after it changes.
            Some(_) if out && !abilities.allow_flying() => {
                abilities.set_allow_flying(true);
                abilities.set_flying(true);
                abilities.set_invulnerable(true);
            }
            Some(spectator) if !out => {
                if let Some(menu) = &spectator.menu {
                    commands.entity(menu.window).insert(Despawned);
                }
                speed.0 = gameplay.speeds.spectator_flying;
                commands.entity(entity).remove::<Spectator>();
            }
            _ => {}
        }
        // They cannot throw their items away.
        if let Some(spectator) = spectator.filter(|_| out) {
            if menus.is_changed() {
                for slot in 0..9 {
                    inventory.set_slot(menu::HOTBAR + slot, ItemStack::EMPTY);
                }
            }
            if menus.is_changed() || dropped.contains(&entity) {
                hand_out(&mut inventory, &menus, player, spectator.speed);
            }
        }
    }
}

type Alive = (Without<Despawned>, Without<Spectator>, Without<Wanted>);
type Living = (
    &'static Player,
    &'static Username,
    &'static Position,
    &'static Look,
);

/// Whom spectators can go to, and all that the menu says about them.
#[derive(bevy_ecs::system::SystemParam)]
struct Targets<'w, 's> {
    gameplay: Res<'w, Gameplay>,
    texts: Res<'w, Texts>,
    menus: Res<'w, Menus>,
    matches: Query<'w, 's, (&'static Match, &'static ChunkLayer)>,
    living: Query<'w, 's, Living, Alive>,
    bars: EventWriter<'w, ShowActionBar>,
}

impl Targets<'_, '_> {
    /// The living of a match, team by team.
    fn of(&self, id: MatchId) -> Vec<(usize, Entity)> {
        let Ok((game, _)) = self.matches.get(id) else {
            return Vec::new();
        };
        let mut all: Vec<_> = game
            .roster
            .iter()
            .filter_map(|&entity| {
                let (player, ..) = self.living.get(entity).ok()?;
                Some((player.alive()?.team, entity))
            })
            .collect();
        all.sort_unstable();
        all
    }

    /// Takes a spectator behind a player of the same match, looking at them.
    fn visit(&mut self, entry: &mut PlayerQueryItem, target: Entity) -> Option<(usize, Entity)> {
        let id = entry.player.match_id?;
        let (player, name, position, look) = self.living.get(target).ok()?;
        let seat = player.alive().filter(|seat| seat.id == id)?;
        let (game, layer) = self.matches.get(id).ok()?;
        let place = beside(layer, position.0, look.yaw, &self.gameplay.spectating);
        let way = position.0 + DVec3::Y * 1.2 - physics::eye(place, false);
        if way.length() > 0.5 {
            entry.look.yaw = (-way.x).atan2(way.z).to_degrees() as f32;
            entry.look.pitch = -(way.y / way.length()).asin().to_degrees() as f32;
        }
        player::teleport(entry, place.to_array());
        let color = game.base(seat.team).color;
        self.bars.send(ShowActionBar {
            player: entry.entity,
            priority: Priority::Target,
            text: self.texts.say(
                Say::HotbarWatching,
                &[
                    ("color", &format::color(color)),
                    ("team", &color.name()),
                    ("player", &name.0),
                    ("health", &hearts(player.health)),
                ],
            ),
            ticks: 40,
        });
        Some((seat.team, target))
    }

    /// Fills the menu of the living. Who is not alive now leaves a gap. Returns
    /// what its slots do.
    fn draw(
        &self,
        id: MatchId,
        from: DVec3,
        menu: &Teleporter,
    ) -> Vec<(u16, Picked, Option<ItemStack>)> {
        let Ok((game, _)) = self.matches.get(id) else {
            return Vec::new();
        };
        let spec = &self.menus.teleporter;
        let on_page = spec.many(&Does::Player).count().max(1);
        let pages = menu.targets.len().div_ceil(on_page).max(1);
        let common = |name: &str| match name {
            "mode" => game.mode.name().to_owned(),
            "page" => (menu.page + 1).to_string(),
            "pages" => pages.to_string(),
            _ => String::new(),
        };
        let mut shown = Vec::new();
        let page = menu.targets.iter().skip(menu.page * on_page);
        for (&target, (slot, item)) in page.zip(spec.many(&Does::Player)) {
            let living = self.living.get(target).ok();
            let living = living.and_then(|found| Some((found.0.alive()?, found)));
            let Some((seat, (player, name, position, _))) =
                living.filter(|(seat, _)| seat.id == id)
            else {
                shown.push((slot, Picked::Nothing, None));
                continue;
            };
            let color = game.base(seat.team).color;
            let value = |value: &str| match value {
                "color" => format::color(color),
                "team" => color.name().to_owned(),
                "player" => name.0.clone(),
                "health" => hearts(player.health),
                "most" => hearts(self.gameplay.combat.health),
                "bed" if game.teams[seat.team].bed => self.texts.say(Say::SideTeamBed, &[]),
                "bed" => self.texts.say(Say::SideTeamOut, &[]),
                "distance" => format!("{:.0}", position.0.distance(from)),
                other => common(other),
            };
            let mut stack = menu::stack(item, false, &value);
            if let Some(nbt) = stack
                .nbt
                .as_mut()
                .filter(|_| stack.item == ItemKind::PlayerHead)
            {
                nbt.insert("SkullOwner", name.0.clone());
            }
            shown.push((slot, Picked::Player(target), Some(stack)));
        }
        for item in &spec.items {
            let does = match &item.does {
                Does::Nothing => Picked::Nothing,
                Does::Previous if menu.page > 0 => Picked::Page(menu.page - 1),
                Does::Next if menu.page + 1 < pages => Picked::Page(menu.page + 1),
                Does::Close => Picked::Close,
                Does::Command(line) => Picked::Command(line.clone()),
                _ => continue,
            };
            let stack = menu::stack(item, false, &common);
            for &slot in &item.slots {
                if shown.iter().all(|(taken, ..)| *taken != slot) {
                    shown.push((slot, does.clone(), Some(stack.clone())));
                }
            }
        }
        shown
    }

    fn fill(&self, window: &mut Inventory, id: MatchId, from: DVec3, menu: &Teleporter) {
        let shown = self.draw(id, from, menu).into_iter();
        let shown = shown.filter_map(|(slot, _, stack)| Some((slot, stack?)));
        menu::fill(&self.menus.teleporter, window, shown);
    }
}

/// What a click in the menu of the living does.
#[derive(Clone, Debug)]
enum Picked {
    Nothing,
    Player(Entity),
    Page(usize),
    Close,
    Command(Template),
}

/// Health as a whole number that is 0 only for the dead.
fn hearts(health: f32) -> String {
    format!("{:.0}", health.ceil())
}

/// A free place near a player to watch them from: behind them if there is room,
/// or else on another side.
fn beside(world: &impl Solids, feet: DVec3, yaw: f32, wanted: &Spectating) -> DVec3 {
    let body = physics::body(feet, false);
    let sides = [180.0, 90.0, 270.0, 0.0].map(|turn: f32| {
        let angle = f64::from(yaw + turn).to_radians();
        let way = DVec3::new(-angle.sin(), 0.0, angle.cos()) * wanted.behind;
        physics::collide(world, body, way + DVec3::Y * wanted.above).offset
    });
    let room = |offset: &DVec3| offset.with_y(0.0).length();
    let enough = |offset: &&DVec3| room(offset) >= wanted.behind * 0.6;
    let best = sides.iter().find(enough);
    let most = || sides.iter().max_by(|a, b| room(a).total_cmp(&room(b)));
    feet + best.or_else(most).copied().unwrap_or_default()
}

#[derive(bevy_ecs::system::SystemParam)]
struct Ways<'w, 's> {
    layers: Res<'w, Layers>,
    names: Query<'w, 's, &'static Username>,
    queue: EventWriter<'w, JoinQueue>,
    typed: EventWriter<'w, ConsoleCommand>,
}

/// What a player did with the item in the hand.
#[derive(PartialEq)]
enum Press {
    Left,
    Right,
    Other,
}

/// Tells what a packet is. Clients swing the arm for a left click on anything,
/// but also for some right clicks and for a drop.
fn press(event: &PacketEvent) -> Option<Press> {
    if event.decode::<HandSwingC2s>().is_some() {
        return Some(Press::Left);
    }
    if event.decode::<PlayerInteractItemC2s>().is_some()
        || event.decode::<PlayerInteractBlockC2s>().is_some()
    {
        return Some(Press::Right);
    }
    if let Some(on) = event.decode::<PlayerInteractEntityC2s>() {
        return (on.interact != EntityInteraction::Attack).then_some(Press::Other);
    }
    let action = event.decode::<PlayerActionC2s>()?.action;
    let digs = matches!(
        action,
        PlayerAction::StartDestroyBlock
            | PlayerAction::AbortDestroyBlock
            | PlayerAction::StopDestroyBlock
    );
    (!digs).then_some(Press::Other)
}

/// A click with one of the items.
fn use_items(
    mut commands: Commands,
    server: Res<Server>,
    mut ways: Ways,
    mut targets: Targets,
    mut packets: EventReader<PacketEvent>,
    mut players: Query<(PlayerQuery, &mut Spectator, &mut FlyingSpeed), Without<Despawned>>,
) {
    let tick = server.current_tick();
    for event in packets.read() {
        let Ok((mut entry, mut spectator, mut flying)) = players.get_mut(event.client) else {
            continue;
        };
        let Some(press) = press(event) else {
            continue;
        };
        let left = press == Press::Left;
        let done = match press {
            Press::Left => {
                let held = tick - spectator.swung < HELD_TICKS;
                spectator.swung = tick;
                held || tick - spectator.used.max(spectator.other) <= OTHER_TICKS
            }
            // A click on a block may report the block and the item.
            Press::Right => std::mem::replace(&mut spectator.used, tick) == tick,
            // A click on a player goes on to use the item.
            Press::Other => {
                spectator.other = tick;
                true
            }
        };
        if done || entry.player.life != Life::Eliminated {
            continue;
        }
        let Some(id) = entry.player.match_id else {
            continue;
        };
        let held = entry.held.slot() - menu::HOTBAR;
        let mut items = targets.menus.spectator.items.iter();
        let item = items.find(|item| item.slots.contains(&held));
        let Some(does) = item.map(|item| item.does.clone()) else {
            continue;
        };
        let entity = event.client;
        match does {
            Does::Teleporter if left => {
                let all = targets.of(id);
                let next = all.iter().find(|one| Some(**one) > spectator.last);
                if let Some(&(_, next)) = next.or(all.first()) {
                    spectator.last = targets.visit(&mut entry, next).or(spectator.last);
                }
            }
            _ if left => {}
            Does::Teleporter => {
                if let Some(old) = spectator.menu.take() {
                    commands.entity(old.window).insert(Despawned);
                }
                let mut menu = Teleporter {
                    window: Entity::PLACEHOLDER,
                    targets: targets.of(id).into_iter().map(|(_, one)| one).collect(),
                    page: 0,
                };
                let from = entry.position.0;
                let shown = targets.draw(id, from, &menu);
                let last = shown.iter().map(|(slot, ..)| *slot).max().unwrap_or(0);
                let spec = &targets.menus.teleporter;
                let mode = targets.matches.get(id).map(|(game, _)| game.mode.name());
                let title = spec.title.fill(|_| mode.unwrap_or_default().to_owned());
                let mut window = menu::window(spec, title, last);
                targets.fill(&mut window, id, from, &menu);
                menu.window = commands.spawn((window, MatchScoped(id))).id();
                shop::open(&mut commands, entity, &mut entry, menu.window);
                spectator.menu = Some(menu);
            }
            Does::Speed => {
                spectator.speed = (spectator.speed + 1) % SPEEDS;
                let speeds = &targets.gameplay.speeds;
                flying.0 = speeds.spectator_flying
                    + speeds.spectator_flying_step * f32::from(spectator.speed);
                let speed = spectator.speed;
                hand_out(&mut entry.inventory, &targets.menus, &entry.player, speed);
            }
            Does::Again | Does::Leave => {
                let mode = targets.matches.get(id).map(|(game, _)| game.mode);
                let lobby = ways.layers.lobby;
                player::return_to_lobby(&mut commands, entity, &mut entry, lobby, tick);
                if let Some(mode) = mode.ok().filter(|_| does == Does::Again) {
                    ways.queue.send(JoinQueue {
                        player: entity,
                        mode,
                        map: None,
                    });
                }
            }
            Does::Command(line) => ways.run(entity, &line),
            _ => {}
        }
    }
}

impl Ways<'_, '_> {
    /// Runs a command of an item as the player who used it.
    fn run(&mut self, player: Entity, line: &Template) {
        let name = self.names.get(player).map_or("", |name| &name.0);
        let text = line.fill(|_| name.to_owned());
        self.typed.send(ConsoleCommand {
            sender: Sender::Player(player),
            text,
        });
    }
}

/// A click in the menu of the living, which also stays up to date.
fn choose(
    mut commands: Commands,
    server: Res<Server>,
    mut clicks: EventReader<ClickSlotEvent>,
    mut ways: Ways,
    mut targets: Targets,
    mut spectators: Query<(PlayerQuery, &mut Spectator, &OpenInventory), Without<Despawned>>,
    mut windows: Query<&mut Inventory, Without<Player>>,
) {
    let mut turned = None;
    for click in clicks.read() {
        let Ok((mut entry, mut spectator, open)) = spectators.get_mut(click.client) else {
            continue;
        };
        let Some(menu) = spectator.menu.as_mut() else {
            continue;
        };
        let slot = map_menu::clicked(click).filter(|_| open.entity == menu.window);
        let (Some(slot), Some(id)) = (slot, entry.player.match_id) else {
            continue;
        };
        let shown = targets.draw(id, entry.position.0, menu);
        let picked = shown.into_iter().find(|(at, ..)| usize::from(*at) == slot);
        match picked.map(|(_, does, _)| does) {
            None | Some(Picked::Nothing) => continue,
            Some(Picked::Page(page)) => {
                menu.page = page;
                turned = Some(click.client);
                continue;
            }
            Some(Picked::Player(target)) => {
                let went = targets.visit(&mut entry, target);
                if went.is_none() {
                    continue;
                }
                spectator.last = went;
            }
            Some(Picked::Close) => {}
            Some(Picked::Command(line)) => ways.run(click.client, &line),
        }
        commands.entity(click.client).remove::<OpenInventory>();
    }
    let due = server.current_tick() % MENU_TICKS == 0;
    for (entry, spectator, open) in &spectators {
        let (Some(menu), Some(id)) = (&spectator.menu, entry.player.match_id) else {
            continue;
        };
        if open.entity != menu.window || !(due || turned == Some(entry.entity)) {
            continue;
        }
        if let Ok(mut window) = windows.get_mut(menu.window) {
            targets.fill(&mut window, id, entry.position.0, menu);
        }
    }
}

type Watching = (PlayerQuery, &'static Username, Option<&'static items::Gear>);

/// The match that a command means: that of the player it names, the sender's own,
/// or the running one with the most players.
fn meant(
    named: Option<&String>,
    own: Option<MatchId>,
    players: &Query<Watching, Without<Despawned>>,
    departures: &Departures,
) -> Result<(MatchId, Option<Entity>), String> {
    let playing = |id| {
        let found = departures.matches.get(id);
        found.is_ok_and(|(_, game)| game.playing())
    };
    if let Some(name) = named {
        let mut all = players.iter();
        let (target, found, _) = all
            .find(|(_, own, _)| own.0.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("{name} is not online."))?;
        let id = target.player.match_id.filter(|id| playing(*id));
        let id = id.ok_or_else(|| format!("{} is not in a running match.", found.0))?;
        return Ok((id, Some(target.entity)));
    }
    let busiest = || {
        let running = departures.matches.iter().filter(|(_, game)| game.playing());
        let most = running.max_by_key(|(_, game)| game.roster.len());
        most.map(|(id, _)| id)
    };
    let id = own.filter(|id| playing(*id)).or_else(busiest);
    let id = id.ok_or("No match is running. /watchbots pro starts one of bots only.")?;
    Ok((id, None))
}

/// `/spectate [player]`: an op watches a match, also the one they play in.
fn watch(
    mut commands: Commands,
    server: Res<Server>,
    texts: Res<Texts>,
    mut invoked: EventReader<CommandInvoked>,
    mut players: Query<Watching, Without<Despawned>>,
    mut departures: Departures,
    mut replies: EventWriter<Reply>,
) {
    let tick = server.current_tick();
    for command in invoked.read().filter(|c| c.name == "spectate") {
        let Some(entity) = command.sender.player() else {
            replies.send(Reply::error(Sender::Console, "Only a player can watch."));
            continue;
        };
        let Ok((asker, ..)) = players.get(entity) else {
            continue;
        };
        let own = asker.player.match_id;
        let over_it = asker.player.life == Life::Eliminated || asker.player.watching();
        let found = meant(command.args.first(), own, &players, &departures);
        let (id, target) = match found {
            Ok((_, Some(target))) if target == entity && over_it => {
                replies.send(Reply::error(command.sender, "That is you."));
                continue;
            }
            Ok(found) => found,
            Err(text) => {
                replies.send(Reply::error(command.sender, text));
                continue;
            }
        };
        let target = target.filter(|target| *target != entity);
        if let Some(target) = target {
            commands.entity(entity).insert(Wanted(target));
        }
        if own == Some(id) && over_it {
            if target.is_none() {
                let text = "You already watch this match. /lobby leaves it.";
                replies.send(Reply::error(command.sender, text));
            }
            continue;
        }

        let Ok((mut entry, name, gear)) = players.get_mut(entity) else {
            continue;
        };
        let leaver = Leaver {
            entity,
            name: &name.0,
            player: &entry.player,
            position: entry.position.0,
            inventory: &entry.inventory,
            cursor: &entry.cursor.0,
            gear: gear.copied().unwrap_or_default(),
            // Who has seen the others from above does not play on against them.
            returns: own != Some(id),
        };
        if let Some(ticks) = departures.leave(&leaver, tick) {
            let text = texts.say(Say::MsgRejoin, &[("seconds", &(ticks / 20))]);
            replies.send(Reply::to_player(entity, text));
        }
        player::watch(&mut commands, entity, &mut entry, id, tick);
        let Ok((_, mut game)) = departures.matches.get_mut(id) else {
            continue;
        };
        game.watchers.push(entity);
        // The last bot plays on alone, or there would be nothing to watch.
        if own == Some(id) && game.foes.is_some() {
            let left = game.roster.iter().filter_map(|&other| {
                let player = players.get(other).ok()?.0.player;
                player.team.filter(|_| player.life != Life::Eliminated)
            });
            let left: std::collections::HashSet<_> = left.collect();
            game.practice |= left.len() == 1;
        }
        let text = format!("You watch {}. /lobby leaves.", game.map.title);
        replies.send(Reply::to_player(entity, text));
    }
}

/// Brings who has just come to watch to the player they asked for.
fn approach(
    mut commands: Commands,
    mut targets: Targets,
    mut watchers: Query<(PlayerQuery, &Wanted, Option<&mut Spectator>), Without<Despawned>>,
) {
    for (mut entry, wanted, spectator) in &mut watchers {
        if matches!(entry.player.life, Life::ComingToWatch(_)) {
            continue;
        }
        commands.entity(entry.entity).remove::<Wanted>();
        if entry.player.life == Life::Eliminated {
            let went = targets.visit(&mut entry, wanted.0);
            if let Some(mut spectator) = spectator {
                spectator.last = went;
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    let spectate = CommandSpec::new("spectate", Permission::Admin, Args::MaybePlayer);
    app.add_command(spectate.aliases(&[("spec", "")]))
        .add_systems(
            Update,
            // After `/lobby`, which leaves the match in the same way.
            watch.in_set(GameSet::Act).after(player::leave_command),
        )
        .add_systems(Update, add_layers.in_set(GameSet::Present))
        .add_systems(Update, (use_items, choose).chain().in_set(GameSet::Act))
        .add_systems(
            Update,
            (equip, hide, approach)
                .chain()
                .in_set(GameSet::Lifecycle)
                .after(player::LifeSystems),
        );
}

#[cfg(test)]
mod tests;
