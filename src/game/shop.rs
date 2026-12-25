use valence::entity::item::{self, ItemEntityBundle};
use valence::inventory::{ClickSlotEvent, DropItemStackEvent, InventoryKind};
use valence::nbt::{compound, List};
use valence::protocol::packets::play::click_slot_c2s::ClickMode;

use crate::arena::Npc;

use super::*;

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
    expires_at: Option<i64>,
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
        if event.window_id == 0 || event.mode != ClickMode::Click || event.button != 0 {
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
    if balance(&entry.inventory, product.currency) < u16::from(product.price as u8) {
        entry
            .client
            .send_chat_message(format!("You need {}.", product.cost()));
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
        } else if !store(&mut entry.inventory, kind, product.count) {
            entry
                .client
                .send_chat_message("Make room in your inventory first.");
            return;
        }
    }
    spend(&mut entry.inventory, product.currency, product.price);
    entry
        .client
        .send_chat_message(format!("Purchased {}.", product.name));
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

fn store(inventory: &mut Inventory, kind: ItemKind, count: i8) -> bool {
    let max = kind.max_stack();
    let slot = (36..=44)
        .chain(9..36)
        .find(|&slot| {
            let stack = inventory.slot(slot);
            stack.item == kind && stack.nbt.is_none() && stack.count <= max - count
        })
        .or_else(|| {
            (36..=44)
                .chain(9..36)
                .find(|&slot| inventory.slot(slot).is_empty())
        });
    let Some(slot) = slot else { return false };
    let stack = inventory.slot(slot);
    let new_count = if stack.is_empty() {
        count
    } else {
        stack.count + count
    };
    inventory.set_slot(slot, ItemStack::new(kind, new_count, None));
    true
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
                && drop.expires_at.is_none()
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
    expires_at: Option<i64>,
) {
    commands.spawn((
        ItemEntityBundle {
            item_stack: item::Stack(stack),
            position: Position::new(pos),
            layer: EntityLayerId(layer),
            entity_no_gravity: valence::entity::entity::NoGravity(true),
            ..Default::default()
        },
        Drop { mode, expires_at },
    ));
}

pub(super) fn drops(
    mut commands: Commands,
    mut events: EventReader<DropItemStackEvent>,
    matches: Res<Matches>,
    server: Res<Server>,
    mut clients: Query<PlayerQuery, (Without<Despawned>, Without<Drop>)>,
    mut drops: Query<(Entity, &Drop, &Position, &mut item::Stack), Without<Despawned>>,
) {
    let tick = server.current_tick();
    for (entity, drop, pos, stack) in &mut drops {
        if drop.expires_at.is_some_and(|end| tick >= end) {
            commands.entity(entity).insert(Despawned);
            continue;
        }
        if !matches!(matches.round(drop.mode).phase, Phase::Playing { .. })
            || drop.expires_at.is_some_and(|end| tick < end - 5_980)
        {
            continue;
        }
        for mut entry in &mut clients {
            if entry
                .player
                .alive()
                .is_some_and(|seat| seat.mode == drop.mode)
                && entry.position.0.distance_squared(pos.0) <= 2.25
                && store(&mut entry.inventory, stack.0.item, stack.0.count)
            {
                commands.entity(entity).insert(Despawned);
                break;
            }
        }
    }
    for event in events.read() {
        let Ok(entry) = clients.get(event.client) else {
            continue;
        };
        let Some(seat) = entry.player.alive() else {
            continue;
        };
        if matches!(matches.round(seat.mode).phase, Phase::Playing { .. })
            && event.stack.item != ItemKind::Shield
        {
            spawn_drop(
                &mut commands,
                seat.mode,
                entry.layer.0,
                entry.position.0,
                event.stack.clone(),
                Some(tick + 6_000),
            );
        }
    }
}
