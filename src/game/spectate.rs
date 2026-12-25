//! Those who are dead or out: they fly over the match unseen, and those who are
//! out for good have items to watch others, fly faster, play again or leave.
//!
//! Their entities move to a layer of their own, which only they can see, so no
//! living client can see, hit or bump into them.

use valence::abilities::{FlyingSpeed, PlayerAbilitiesFlags};
use valence::event_loop::PacketEvent;
use valence::inventory::{ClickSlotEvent, DropItemStackEvent, InventoryKind, OpenInventory};
use valence::nbt::{compound, Value};
use valence::prelude::*;
use valence::protocol::packets::play::PlayerInteractItemC2s;

use super::matches::{Match, MatchScoped};
use super::player::{self, Life, Player, PlayerQuery};
use super::queue::JoinQueue;
use super::{items, map_menu, shop, GameSet, Layers};
use crate::config::Gameplay;

const TELEPORTER: (u16, ItemKind, &str, &str) = (36, ItemKind::Compass, "teleporter", "Teleporter");
const SPEED: (u16, ItemKind, &str, &str) = (40, ItemKind::Comparator, "speed", "Flying speed");
const AGAIN: (u16, ItemKind, &str, &str) = (43, ItemKind::Paper, "again", "Play again");
const LEAVE: (u16, ItemKind, &str, &str) = (44, ItemKind::RedBed, "leave", "Return to lobby");
const SPEEDS: u8 = 5;

/// The layer of a match that holds its spectators.
#[derive(Component)]
pub struct Ghosts(pub Entity);

/// A player who is out for good.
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
            Life::Respawning(_) | Life::Eliminated if player.team.is_some() => {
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
        let out = player.life == Life::Eliminated && player.team.is_some();
        match spectator {
            None if out => {
                for kit in [TELEPORTER, SPEED, AGAIN, LEAVE] {
                    inventory.set_slot(kit.0, item(kit, 1));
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
            for kit in [TELEPORTER, SPEED, AGAIN, LEAVE] {
                let set = spectator.map_or(0, |spectator| spectator.speed);
                let count = if kit == SPEED { set as i8 + 1 } else { 1 };
                inventory.set_slot(kit.0, item(kit, count));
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

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, add_layers.in_set(GameSet::Present))
        .add_systems(Update, (use_items, choose).chain().in_set(GameSet::Act))
        .add_systems(
            Update,
            (equip, hide)
                .chain()
                .in_set(GameSet::Lifecycle)
                .after(player::LifeSystems),
        );
}

#[cfg(test)]
mod tests;
