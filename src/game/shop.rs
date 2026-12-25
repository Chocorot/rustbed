use valence::entity::item::{self, ItemEntityBundle};
use valence::entity::EntityId;
use valence::event_loop::PacketEvent;
use valence::inventory::{ClickSlotEvent, DropItemStackEvent, InventoryKind};
use valence::nbt::{compound, List};
use valence::protocol::packets::play::click_slot_c2s::ClickMode;
use valence::protocol::packets::play::{ClickSlotC2s, CloseHandledScreenC2s};
use valence::protocol::sound::Sound;

use crate::arena::Npc;

use super::*;

/// Two seconds, so that a thrown item can be left behind.
const PICKUP_DELAY: i64 = 40;
const LIFETIME: i64 = 6_000;

const PRODUCTS: [Product; 9] = [
    Product::new(
        "wool",
        "16 Team Wool",
        ItemKind::WhiteWool,
        16,
        ItemKind::IronIngot,
        4,
    ),
    Product::new(
        "clay",
        "16 Hardened Clay",
        ItemKind::Terracotta,
        16,
        ItemKind::IronIngot,
        12,
    ),
    Product::new(
        "wood",
        "16 Oak Planks",
        ItemKind::OakPlanks,
        16,
        ItemKind::GoldIngot,
        4,
    ),
    Product::new(
        "obsidian",
        "4 Obsidian",
        ItemKind::Obsidian,
        4,
        ItemKind::Emerald,
        4,
    ),
    Product::new(
        "stone_sword",
        "Stone Sword",
        ItemKind::StoneSword,
        1,
        ItemKind::IronIngot,
        10,
    ),
    Product::new(
        "iron_sword",
        "Iron Sword",
        ItemKind::IronSword,
        1,
        ItemKind::GoldIngot,
        7,
    ),
    Product::new(
        "shears",
        "Shears",
        ItemKind::Shears,
        1,
        ItemKind::IronIngot,
        20,
    ),
    Product::new(
        "pickaxe",
        "Wooden Pickaxe",
        ItemKind::WoodenPickaxe,
        1,
        ItemKind::IronIngot,
        10,
    ),
    Product::new(
        "diamond_pickaxe",
        "Diamond Pickaxe",
        ItemKind::DiamondPickaxe,
        1,
        ItemKind::GoldIngot,
        12,
    ),
];

const UPGRADES: [Product; 2] = [
    Product::new(
        "forge",
        "Iron Forge",
        ItemKind::Furnace,
        1,
        ItemKind::Diamond,
        2,
    ),
    Product::new(
        "sharpness",
        "Sharpened Swords",
        ItemKind::IronSword,
        1,
        ItemKind::Diamond,
        4,
    ),
];

struct Product {
    id: &'static str,
    name: &'static str,
    icon: ItemKind,
    count: i8,
    currency: ItemKind,
    price: i8,
}

impl Product {
    const fn new(
        id: &'static str,
        name: &'static str,
        icon: ItemKind,
        count: i8,
        currency: ItemKind,
        price: i8,
    ) -> Self {
        Self {
            id,
            name,
            icon,
            count,
            currency,
            price,
        }
    }

    fn cost(&self) -> String {
        let currency = match self.currency {
            ItemKind::IronIngot => "iron",
            ItemKind::GoldIngot => "gold",
            ItemKind::Diamond => "diamonds",
            _ => "emeralds",
        };
        format!("{} {currency}", self.price)
    }
}

#[derive(Resource)]
pub(super) struct Menus {
    pub items: Entity,
    upgrades: Entity,
}

#[derive(Component)]
pub(super) struct Drop {
    pub mode: Mode,
    /// When a thrown item can be picked up. Generated ones have no delay.
    thrown_until: Option<i64>,
}

pub(super) fn setup(mut commands: Commands) {
    let mut make_menu = |name, products: &[Product]| {
        let mut inventory = Inventory::with_title(InventoryKind::Generic9x1, name);
        inventory.readonly = true;
        for (slot, product) in products.iter().enumerate() {
            let name = format!(r#"{{"text":"{}","italic":false}}"#, product.name);
            let lore = format!(r#"{{"text":"{}","italic":false}}"#, product.cost());
            inventory.set_slot(slot as u16, ItemStack::new(
                product.icon, 1, Some(compound!("display" => compound!("Name" => name, "Lore" => List::String(vec![lore])))),
            ));
        }
        commands.spawn(inventory).id()
    };
    let items = make_menu("Item Shop", &PRODUCTS);
    let upgrades = make_menu("Team Upgrades", &UPGRADES);
    commands.insert_resource(Menus { items, upgrades });
}

pub(super) fn interact(
    mut commands: Commands,
    mut events: EventReader<InteractEntityEvent>,
    npcs: Query<(&Npc, &Position, &EntityLayerId)>,
    menus: Res<Menus>,
    mut matches: ResMut<Matches>,
    mut clients: Query<PlayerQuery, (Without<Despawned>, Without<Npc>)>,
) {
    for event in events.read() {
        if !matches!(event.interact, EntityInteraction::Interact(Hand::Main)) {
            continue;
        }
        let Ok((npc, position, layer)) = npcs.get(event.entity) else {
            continue;
        };
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        if entry.layer.0 != layer.0 || entry.position.0.distance_squared(position.0) > 16.0 {
            continue;
        }
        match *npc {
            Npc::Queue(mode) => commands::queue(&mut matches, event.client, &mut entry, mode),
            Npc::Shop { team, upgrades } => {
                if at_shop(&entry, &matches, upgrades).is_some_and(|seat| seat.team == team) {
                    open(
                        &mut commands,
                        event.client,
                        &mut entry,
                        if upgrades {
                            menus.upgrades
                        } else {
                            menus.items
                        },
                    );
                }
            }
        }
    }
}

pub(super) fn open(
    commands: &mut Commands,
    entity: Entity,
    entry: &mut PlayerQueryItem,
    menu: Entity,
) {
    super::combat::clear_block(entry);
    commands.entity(entity).insert(OpenInventory::new(menu));
}

pub(super) fn click(
    mut events: EventReader<ClickSlotEvent>,
    mut matches: ResMut<Matches>,
    menus: Res<Menus>,
    mut clients: Query<(PlayerQuery, &OpenInventory), Without<Despawned>>,
) {
    for event in events.read() {
        if event.window_id == 0
            || !matches!(event.mode, ClickMode::Click | ClickMode::ShiftClick)
            || event.button != 0
        {
            continue;
        }
        let Ok((mut entry, open)) = clients.get_mut(event.client) else {
            continue;
        };
        let products: &[Product] = if open.entity == menus.items {
            &PRODUCTS
        } else if open.entity == menus.upgrades {
            &UPGRADES
        } else {
            continue;
        };
        if let Some(product) = products.get(event.slot_id as usize) {
            buy(&mut matches, &mut entry, product.id);
        }
    }
}

pub(super) fn at_shop(entry: &PlayerQueryItem, matches: &Matches, upgrades: bool) -> Option<Seat> {
    entry.player.alive().filter(|seat| {
        matches!(matches.round(seat.mode).phase, Phase::Playing { .. })
            && entry
                .position
                .0
                .distance_squared(arena::feet(seat.mode.base(seat.team).shop(upgrades)))
                <= 16.0
    })
}

pub(super) fn buy(matches: &mut Matches, entry: &mut PlayerQueryItem, id: &str) {
    let upgrades = UPGRADES.iter().find(|product| product.id == id);
    let Some(product) = upgrades.or_else(|| PRODUCTS.iter().find(|product| product.id == id))
    else {
        entry
            .client
            .send_chat_message("Unknown item. Use /shop to see available items.");
        return;
    };
    let Some(seat) = at_shop(entry, matches, upgrades.is_some()) else {
        entry
            .client
            .send_chat_message("Move closer to the shopkeeper at your base.");
        return;
    };
    let position = entry.position.0;
    if balance(&entry.inventory, product.currency) < u16::from(product.price as u8) {
        entry
            .client
            .send_chat_message(format!("You need {}.", product.cost()));
        sounds::tell(&mut entry.client, position, sounds::REFUSAL);
        return;
    }
    let team = &mut matches.round_mut(seat.mode).teams[seat.team];
    if upgrades.is_some() {
        let unlocked = if id == "forge" {
            &mut team.forge
        } else {
            &mut team.sharpness
        };
        if *unlocked {
            entry
                .client
                .send_chat_message("Your team already has that upgrade.");
            sounds::tell(&mut entry.client, position, sounds::REFUSAL);
            return;
        }
        *unlocked = true;
    } else {
        let kind = if id == "wool" {
            seat.mode.base(seat.team).wool().0
        } else {
            product.icon
        };
        let equipped_sword =
            (9..=44).find(|&slot| combat::is_sword(entry.inventory.slot(slot).item));
        let replacement = equipped_sword.filter(|&slot| {
            combat::is_sword(kind)
                && combat::sword_damage(entry.inventory.slot(slot).item)
                    < combat::sword_damage(kind)
        });
        if let Some(slot) = replacement {
            entry
                .inventory
                .set_slot(slot, ItemStack::new(kind, 1, None));
        } else if room(&entry.inventory, kind) < i32::from(product.count) {
            entry
                .client
                .send_chat_message("Make room in your inventory first.");
            sounds::tell(&mut entry.client, position, sounds::REFUSAL);
            return;
        } else {
            store(&mut entry.inventory, kind, product.count);
        }
    }
    spend(&mut entry.inventory, product.currency, product.price);
    entry
        .client
        .send_chat_message(format!("Purchased {}.", product.name));
    sounds::tell(&mut entry.client, position, sounds::PURCHASE);
}

fn balance(inventory: &Inventory, kind: ItemKind) -> u16 {
    (0..inventory.slot_count())
        .map(|slot| inventory.slot(slot))
        .filter(|stack| stack.item == kind)
        .map(|stack| stack.count.max(0) as u16)
        .sum()
}

fn spend(inventory: &mut Inventory, kind: ItemKind, mut amount: i8) {
    for slot in 0..inventory.slot_count() {
        let stack = inventory.slot(slot);
        if stack.item != kind {
            continue;
        }
        let spent = stack.count.min(amount);
        let remaining = stack.count - spent;
        if remaining == 0 {
            inventory.set_slot(slot, ItemStack::EMPTY);
        } else {
            inventory.set_slot_amount(slot, remaining);
        }
        amount -= spent;
        if amount == 0 {
            break;
        }
    }
}

/// The slots that new items go to, in order of preference.
fn storage() -> impl Iterator<Item = u16> {
    (36..=44).chain(9..36)
}

fn room(inventory: &Inventory, kind: ItemKind) -> i32 {
    storage()
        .map(|slot| i32::from(fits(inventory.slot(slot), kind)))
        .sum()
}

/// How many more items of a kind fit on a stack.
fn fits(stack: &ItemStack, kind: ItemKind) -> i8 {
    if stack.is_empty() {
        kind.max_stack()
    } else if stack.item == kind && stack.nbt.is_none() {
        (kind.max_stack() - stack.count).max(0)
    } else {
        0
    }
}

/// Adds items to stacks of the same kind first, then to free slots. Returns how
/// many did not fit.
fn store(inventory: &mut Inventory, kind: ItemKind, mut count: i8) -> i8 {
    for free in [false, true] {
        for slot in storage() {
            let stack = inventory.slot(slot);
            let amount = fits(stack, kind).min(count);
            if amount > 0 && stack.is_empty() == free {
                let total = stack.count.max(0) + amount;
                inventory.set_slot(slot, ItemStack::new(kind, total, None));
                count -= amount;
            }
        }
    }
    count
}

pub(super) fn generators(
    commands: &mut Commands,
    mode: Mode,
    layer: Entity,
    round: &Round,
    elapsed: i64,
    alive: &[bool; 8],
    drops: &Query<(Entity, &Drop, &Position, &mut item::Stack), Without<Despawned>>,
) {
    if elapsed <= 0 {
        return;
    }
    let bases = mode
        .bases()
        .filter(|base| alive[base.index])
        .flat_map(|base| {
            let speed = if round.teams[base.index].forge { 2 } else { 1 };
            [
                (base.forge(), ItemKind::IronIngot, 20 / speed, 48),
                (base.forge(), ItemKind::GoldIngot, 80 / speed, 16),
            ]
        });
    for (pos, currency, interval, cap) in bases.chain(arena::neutral_generators(mode)) {
        if elapsed % interval != 0 {
            continue;
        }
        let position = arena::feet(pos)
            + DVec3::new(
                if currency == ItemKind::GoldIngot {
                    0.25
                } else {
                    0.0
                },
                0.2,
                0.0,
            );
        if let Some((entity, _, _, stack)) = drops.iter().find(|(_, drop, point, stack)| {
            drop.mode == mode
                && drop.thrown_until.is_none()
                && point.0 == position
                && stack.0.item == currency
        }) {
            if stack.0.count < cap {
                let next = stack.0.count + 1;
                commands
                    .entity(entity)
                    .insert(item::Stack(ItemStack::new(currency, next, None)));
            }
        } else {
            spawn_drop(
                commands,
                mode,
                layer,
                position,
                ItemStack::new(currency, 1, None),
                None,
            );
        }
    }
}

fn spawn_drop(
    commands: &mut Commands,
    mode: Mode,
    layer: Entity,
    pos: DVec3,
    stack: ItemStack,
    thrown_until: Option<i64>,
) {
    commands.spawn((
        ItemEntityBundle {
            item_stack: item::Stack(stack),
            position: Position::new(pos),
            layer: EntityLayerId(layer),
            entity_no_gravity: valence::entity::entity::NoGravity(true),
            ..Default::default()
        },
        Drop { mode, thrown_until },
    ));
}

/// Where a thrown item lands: ahead of the player, but not in a wall.
fn landing(chunk: &ChunkLayer, position: DVec3, yaw: f32) -> DVec3 {
    let yaw = f64::from(yaw).to_radians();
    let step = DVec3::new(-yaw.sin(), 0.0, yaw.cos()) * 0.25;
    let start = position + DVec3::Y * 0.2;
    let free = (1..=8).take_while(|&steps| {
        // Look a little further, because an item has a width.
        let point = start + step * f64::from(steps + 1);
        let cell = point.floor().as_ivec3();
        chunk
            .block([cell.x, cell.y, cell.z])
            .is_some_and(|block| block.state == BlockState::AIR)
    });
    start + step * free.count() as f64
}

/// Drops what a player threw, or has no room for. The shield goes back to the
/// offhand, because a player cannot block without it.
fn throw(
    commands: &mut Commands,
    chunks: &Query<&ChunkLayer>,
    entry: &mut PlayerQueryItem,
    stack: ItemStack,
    tick: i64,
) {
    let Some(seat) = entry.player.alive().filter(|_| !stack.is_empty()) else {
        return;
    };
    if stack.item == ItemKind::Shield {
        let slot = std::iter::once(45)
            .chain(storage())
            .find(|&slot| entry.inventory.slot(slot).is_empty());
        if let Some(slot) = slot {
            entry.inventory.set_slot(slot, stack);
        }
    } else if let Ok(chunk) = chunks.get(entry.layer.0) {
        spawn_drop(
            commands,
            seat.mode,
            entry.layer.0,
            landing(chunk, entry.position.0, entry.look.yaw),
            stack,
            Some(tick + PICKUP_DELAY),
        );
    }
}

/// Puts back what the player still carries or left in the crafting slots when
/// a window closes. Valence keeps it there, where the client no longer shows it.
pub(super) fn close(
    mut commands: Commands,
    mut packets: EventReader<PacketEvent>,
    server: Res<Server>,
    chunks: Query<&ChunkLayer>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for event in packets.read() {
        if event.decode::<CloseHandledScreenC2s>().is_none() {
            continue;
        }
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let mut loose = Vec::new();
        if !entry.cursor.0.is_empty() {
            loose.push(std::mem::replace(&mut entry.cursor.0, ItemStack::EMPTY));
        }
        for slot in 1..=4 {
            loose.push(entry.inventory.replace_slot(slot, ItemStack::EMPTY));
        }
        for mut stack in loose {
            if stack.is_empty() {
                continue;
            }
            if stack.item != ItemKind::Shield {
                stack.count = store(&mut entry.inventory, stack.item, stack.count);
            }
            throw(
                &mut commands,
                &chunks,
                &mut entry,
                stack,
                server.current_tick(),
            );
        }
    }
}

pub(super) fn pick_up(
    mut commands: Commands,
    matches: Res<Matches>,
    server: Res<Server>,
    mut clients: Query<PlayerQuery, (Without<Despawned>, Without<Drop>)>,
    mut drops: Query<(Entity, &EntityId, &Drop, &Position, &mut item::Stack), Without<Despawned>>,
) {
    let tick = server.current_tick();
    for (entity, id, drop, pos, mut stack) in &mut drops {
        if drop.thrown_until.is_some_and(|end| tick >= end + LIFETIME) {
            commands.entity(entity).insert(Despawned);
            continue;
        }
        if !matches!(matches.round(drop.mode).phase, Phase::Playing { .. })
            || drop.thrown_until.is_some_and(|end| tick < end)
        {
            continue;
        }
        for mut entry in &mut clients {
            if entry
                .player
                .alive()
                .is_none_or(|seat| seat.mode != drop.mode)
                || entry.position.0.distance_squared(pos.0) > 2.25
            {
                continue;
            }
            let count = stack.0.count;
            let left = store(&mut entry.inventory, stack.0.item, count);
            if left == 0 {
                commands.entity(entity).insert(Despawned);
                let collector = *entry.entity_id;
                sounds::collected(&mut clients, drop.mode, *id, collector, count);
                break;
            }
            if left < count {
                stack.0.count = left;
                // Older clients would remove the rest with the animation.
                let position = entry.position.0;
                let sound = (Sound::EntityItemPickup, 1.0);
                sounds::tell(&mut entry.client, position, sound);
            }
        }
    }
}

pub(super) fn drops(
    mut commands: Commands,
    mut events: EventReader<DropItemStackEvent>,
    mut packets: EventReader<PacketEvent>,
    server: Res<Server>,
    chunks: Query<&ChunkLayer>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    // Valence drops the whole carried stack for a right click outside the
    // window, which should drop one item.
    let single: HashSet<_> = packets
        .read()
        .filter(|event| {
            event.decode::<ClickSlotC2s>().is_some_and(|click| {
                click.slot_idx == -999 && click.mode == ClickMode::Click && click.button == 1
            })
        })
        .map(|event| event.client)
        .collect();
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let mut stack = event.stack.clone();
        if event.from_slot.is_none() && single.contains(&event.client) && stack.count > 1 {
            entry.cursor.0 = stack.clone().with_count(stack.count - 1);
            stack.count = 1;
        }
        // Valence does not send a slot that the client changed, but some
        // releases wait for that before they show the item as gone.
        entry.inventory.changed = u64::MAX;
        throw(
            &mut commands,
            &chunks,
            &mut entry,
            stack,
            server.current_tick(),
        );
    }
}
