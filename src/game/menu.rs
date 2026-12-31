//! Draws the menus and hotbars of `menus.toml`. What stands in them and what a
//! click leads to is up to the module whose menu it is.

use valence::inventory::InventoryKind;
use valence::prelude::*;

use super::shop;
use crate::config::{Look, Menu, MenuItem};
use crate::template::Template;

/// The first slot of the hotbar in a player's own window.
pub const HOTBAR: u16 = 36;

/// A line, or nothing if it is only there for a value that is empty.
fn line(line: &Template, value: &dyn Fn(&str) -> String) -> Option<String> {
    let (mut any, mut full) = (false, false);
    let text = line.fill(|name| {
        let value = value(name);
        any = true;
        full |= !value.is_empty();
        value
    });
    (full || !any).then_some(text)
}

fn look(look: &Look, amount: i8, value: &dyn Fn(&str) -> String) -> ItemStack {
    let lines: Vec<_> = look.lines.iter().filter_map(|l| line(l, value)).collect();
    let mut stack = ItemStack::new(look.icon, amount, None);
    shop::describe(&mut stack, &look.name.fill(value), "white", &lines);
    stack
}

/// An item with the values of its texts.
pub fn stack(item: &MenuItem, chosen: bool, value: &dyn Fn(&str) -> String) -> ItemStack {
    let shown = if chosen { &item.chosen } else { &item.look };
    look(shown, item.amount, value)
}

/// An empty window for a menu. `last` is the last slot in use, for a menu that
/// shrinks.
pub fn window(menu: &Menu, title: String, last: u16) -> Inventory {
    let rows = if menu.shrink {
        (last / 9 + 1).min(menu.rows.into())
    } else {
        menu.rows.into()
    };
    let kind = match rows {
        0 | 1 => InventoryKind::Generic9x1,
        2 => InventoryKind::Generic9x2,
        3 => InventoryKind::Generic9x3,
        4 => InventoryKind::Generic9x4,
        5 => InventoryKind::Generic9x5,
        _ => InventoryKind::Generic9x6,
    };
    let mut window = Inventory::with_title(kind, title);
    window.readonly = true;
    window
}

/// Makes a window show these items and no others. Of two in a slot the first
/// counts.
pub fn fill(
    menu: &Menu,
    window: &mut Inventory,
    shown: impl IntoIterator<Item = (u16, ItemStack)>,
) {
    let mut slots: Vec<Option<ItemStack>> = vec![None; usize::from(window.slot_count())];
    for (slot, stack) in shown {
        if let Some(place) = slots.get_mut(usize::from(slot)) {
            place.get_or_insert(stack);
        }
    }
    let empty = menu
        .fill
        .map_or(ItemStack::EMPTY, |kind| shop::button(kind, " ", "white"));
    for (slot, stack) in (0..).zip(slots) {
        let stack = stack.unwrap_or_else(|| empty.clone());
        if *window.slot(slot) != stack {
            window.set_slot(slot, stack);
        }
    }
}
