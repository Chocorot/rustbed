//! What the shop sells, in the numbers of each release.

use crate::game::items::{placed_block, sellable};

use super::*;

/// Something that a release lacks shares its number with what is shown in
/// its place, so two of them alike would be a mix-up.
#[test]
fn everything_that_can_be_sold_is_known_on_every_release() {
    let sold: Vec<_> = ItemKind::ALL
        .into_iter()
        .filter(|item| sellable(*item))
        .collect();
    assert!(sold.len() > 100, "only {}", sold.len());
    for table in Table::all().iter().chain([&OLDEST]) {
        let mut items = std::collections::HashMap::new();
        let mut blocks = std::collections::HashMap::new();
        for &item in &sold {
            let protocol = table.protocol;
            if let Some(other) = items.insert(table.item(item), item) {
                panic!("{protocol}: {item:?} is the same as {other:?}");
            }
            let Some(block) = placed_block(item) else {
                continue;
            };
            if let Some(other) = blocks.insert(table.state(block), item) {
                panic!("{protocol}: {item:?} places the same as {other:?}");
            }
        }
    }
}
