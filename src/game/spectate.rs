//! Those who are dead or out: they fly over the match unseen, and those who are
//! out for good have items to watch others, fly faster, play again or leave. Ops
//! can watch any match so, with `/spectate`.
//!
//! Their entities move to a layer of their own, which only they can see, so no
//! living client can see, hit or bump into them.

use valence::abilities::{FlyingSpeed, PlayerAbilitiesFlags};
use valence::event_loop::PacketEvent;
use valence::inventory::{ClickSlotEvent, DropItemStackEvent, InventoryKind, OpenInventory};
use valence::nbt::{compound, Value};
use valence::prelude::*;
use valence::protocol::packets::play::PlayerInteractItemC2s;

use super::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply, Sender,
};
use super::matches::{Match, MatchId, MatchScoped};
use super::player::{self, Life, Player, PlayerQuery};
use super::queue::JoinQueue;
use super::reconnect::{Departures, Leaver};
use super::{items, map_menu, shop, GameSet, Layers};
use crate::config::{Gameplay, Say, Texts};

const TELEPORTER: (u16, ItemKind, &str, &str) = (36, ItemKind::Compass, "teleporter", "Teleporter");
const SPEED: (u16, ItemKind, &str, &str) = (40, ItemKind::Comparator, "speed", "Flying speed");
const AGAIN: (u16, ItemKind, &str, &str) = (43, ItemKind::Paper, "again", "Play again");
const LEAVE: (u16, ItemKind, &str, &str) = (44, ItemKind::RedBed, "leave", "Return to lobby");
const SPEEDS: u8 = 5;

/// The layer of a match that holds its spectators.
#[derive(Component)]
pub struct Ghosts(pub Entity);

/// The items of a player who is out for good, or who only watches.
fn kit(player: &Player) -> &'static [(u16, ItemKind, &'static str, &'static str)] {
    if player.team.is_some() {
        &[TELEPORTER, SPEED, AGAIN, LEAVE]
    } else {
        &[TELEPORTER, SPEED, LEAVE]
    }
}

/// Whom a player who comes to watch wants to see first.
#[derive(Component)]
struct Wanted(Entity);

/// A player who is out for good, or who only watches.
#[derive(Component, Default)]
pub struct Spectator {
    speed: u8,
    /// The teleport menu, and whom each of its slots names.
    menu: Option<(Entity, Vec<Entity>)>,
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

fn item((_, kind, tag, name): (u16, ItemKind, &str, &str), count: i8) -> ItemStack {
    let mut stack = items::tagged(kind, count, tag);
    let name = format!(r#"{{"text":"{name}","italic":false}}"#);
    if let Some(nbt) = &mut stack.nbt {
        nbt.insert("display", Value::Compound(compound!("Name" => name)));
    }
    stack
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
    mut drops: EventReader<DropItemStackEvent>,
    mut players: Query<Equipped, Without<Despawned>>,
) {
    let dropped: Vec<_> = drops.read().map(|event| event.client).collect();
    for (entity, player, mut inventory, mut abilities, mut speed, spectator) in &mut players {
        let out = player.life == Life::Eliminated;
        match spectator {
            None if out => {
                for &own in kit(player) {
                    inventory.set_slot(own.0, item(own, 1));
                }
                commands.entity(entity).insert(Spectator::default());
            }
            // The game mode switches flying off a tick after it changes.
            Some(_) if out && !abilities.allow_flying() => {
                abilities.set_allow_flying(true);
                abilities.set_flying(true);
                abilities.set_invulnerable(true);
            }
            Some(spectator) if !out => {
                if let Some((menu, _)) = spectator.menu {
                    commands.entity(menu).insert(Despawned);
                }
                speed.0 = gameplay.speeds.spectator_flying;
                commands.entity(entity).remove::<Spectator>();
            }
            _ => {}
        }
        // They cannot throw their items away.
        if out && dropped.contains(&entity) {
            for &own in kit(player) {
                let set = spectator.map_or(0, |spectator| spectator.speed);
                let count = if own == SPEED { set as i8 + 1 } else { 1 };
                inventory.set_slot(own.0, item(own, count));
            }
        }
    }
}

/// Those who are not spectators.
type Others = (Without<Despawned>, Without<Spectator>);

/// The players a spectator can go to, as a menu of their heads.
fn menu(game: &Match, players: &Query<(&Player, &Username), Others>) -> (Inventory, Vec<Entity>) {
    let mut inventory = Inventory::with_title(InventoryKind::Generic9x2, "Teleporter");
    inventory.readonly = true;
    let alive = game.roster.iter().filter_map(|&entity| {
        let (player, name) = players.get(entity).ok()?;
        player.alive().map(|_| (entity, name.0.clone()))
    });
    let mut targets = Vec::new();
    for (slot, (entity, name)) in alive.take(18).enumerate() {
        let title = format!(r#"{{"text":"{name}","italic":false}}"#);
        let nbt = compound!(
            "SkullOwner" => name,
            "display" => compound!("Name" => title),
        );
        let head = ItemStack::new(ItemKind::PlayerHead, 1, Some(nbt));
        inventory.set_slot(slot as u16, head);
        targets.push(entity);
    }
    (inventory, targets)
}

#[derive(bevy_ecs::system::SystemParam)]
struct Ways<'w, 's> {
    layers: Res<'w, Layers>,
    gameplay: Res<'w, Gameplay>,
    matches: Query<'w, 's, &'static Match>,
    names: Query<'w, 's, (&'static Player, &'static Username), Others>,
    queue: EventWriter<'w, JoinQueue>,
}

/// A right click with one of the items.
fn use_items(
    mut commands: Commands,
    server: Res<Server>,
    mut ways: Ways,
    mut packets: EventReader<PacketEvent>,
    mut players: Query<(PlayerQuery, &mut Spectator, &mut FlyingSpeed), Without<Despawned>>,
) {
    for event in packets.read() {
        if event.decode::<PlayerInteractItemC2s>().is_none() {
            continue;
        }
        let Ok((mut entry, mut spectator, mut flying)) = players.get_mut(event.client) else {
            continue;
        };
        if entry.player.life != Life::Eliminated {
            continue;
        }
        let Some(id) = entry.player.match_id else {
            continue;
        };
        let held = entry.inventory.slot(entry.held.slot());
        let entity = event.client;
        match items::tag(held) {
            Some("teleporter") => {
                let Ok(game) = ways.matches.get(id) else {
                    continue;
                };
                if let Some((old, _)) = spectator.menu.take() {
                    commands.entity(old).insert(Despawned);
                }
                let (inventory, targets) = menu(game, &ways.names);
                let menu = commands.spawn((inventory, MatchScoped(id))).id();
                spectator.menu = Some((menu, targets));
                shop::open(&mut commands, entity, &mut entry, menu);
            }
            Some("speed") => {
                spectator.speed = (spectator.speed + 1) % SPEEDS;
                let speeds = &ways.gameplay.speeds;
                flying.0 = speeds.spectator_flying
                    + speeds.spectator_flying_step * f32::from(spectator.speed);
                // The count of the item shows the setting.
                let slot = entry.held.slot();
                let count = spectator.speed as i8 + 1;
                entry.inventory.set_slot(slot, item(SPEED, count));
            }
            Some(choice @ ("again" | "leave")) => {
                let again = choice == "again";
                let mode = ways.matches.get(id).map(|game| game.mode);
                let tick = server.current_tick();
                let lobby = ways.layers.lobby;
                player::return_to_lobby(&mut commands, entity, &mut entry, lobby, tick);
                if let Some(mode) = mode.ok().filter(|_| again) {
                    ways.queue.send(JoinQueue {
                        player: entity,
                        mode,
                        map: None,
                    });
                }
            }
            _ => {}
        }
    }
}

/// A click on a head takes the spectator to its owner.
fn choose(
    mut commands: Commands,
    mut clicks: EventReader<ClickSlotEvent>,
    mut spectators: Query<(PlayerQuery, &Spectator, &OpenInventory), Without<Despawned>>,
    targets: Query<(&Player, &Position), Others>,
) {
    for click in clicks.read() {
        let Ok((mut entry, spectator, open)) = spectators.get_mut(click.client) else {
            continue;
        };
        let Some((menu, names)) = &spectator.menu else {
            continue;
        };
        let chosen = map_menu::clicked(click)
            .filter(|_| open.entity == *menu)
            .and_then(|slot| names.get(slot));
        let Some(Ok((target, position))) = chosen.map(|&entity| targets.get(entity)) else {
            continue;
        };
        let same = target
            .alive()
            .is_some_and(|seat| entry.player.match_id == Some(seat.id));
        if same {
            player::teleport(&mut entry, (position.0 + DVec3::Y).to_array());
            commands.entity(click.client).remove::<OpenInventory>();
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
    mut watchers: Query<(PlayerQuery, &Wanted), Without<Despawned>>,
    targets: Query<(&Player, &Position), Without<Wanted>>,
) {
    for (mut entry, wanted) in &mut watchers {
        if matches!(entry.player.life, Life::ComingToWatch(_)) {
            continue;
        }
        commands.entity(entry.entity).remove::<Wanted>();
        let Ok((target, position)) = targets.get(wanted.0) else {
            continue;
        };
        let here = target.alive().map(|seat| seat.id) == entry.player.match_id;
        if here && entry.player.life == Life::Eliminated {
            player::teleport(&mut entry, (position.0 + DVec3::Y).to_array());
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
