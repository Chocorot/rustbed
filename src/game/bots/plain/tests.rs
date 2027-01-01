use serde::de::DeserializeOwned;
use serde::Serialize;
use valence::nbt::{compound, Compound};

use super::*;
use crate::config::{Gameplay, Shop};
use crate::{arena, maps};

/// As it comes out at the other end.
fn sent<T: Serialize + DeserializeOwned>(what: &T) -> T {
    serde_json::from_slice(&serde_json::to_vec(what).unwrap()).unwrap()
}

#[test]
fn every_included_map_is_the_same_at_the_other_end() {
    let included = maps::included().into_iter();
    let included = included.filter_map(|report| report.map);
    let mut all: Vec<_> = included.map(|map| Map::clone(&map)).collect();
    all.extend(arena::maps());
    assert!(all.len() > 3);
    for (id, ours) in all.iter().enumerate() {
        let theirs = read_map(&sent(&map(ours, id as u32))).unwrap();
        assert_eq!(theirs.name, ours.name);
        let base = |base: &Base| {
            let own = (base.index, base.color, base.spawn, base.yaw, base.bed);
            let places = [base.shop, base.upgrades, base.team_chest, base.ender_chest];
            (own, places, base.forges().collect::<Vec<_>>())
        };
        let bases = |map: &Map| map.bases.iter().map(base).collect::<Vec<_>>();
        assert_eq!(bases(&theirs), bases(ours));
        let sites = |map: &Map| {
            let sites = map.generators.iter();
            sites.map(|site| (site.pos, site.item)).collect::<Vec<_>>()
        };
        assert_eq!(sites(&theirs), sites(ours));
        for (own, other) in [
            (ours.waiting_area, theirs.waiting_area),
            (ours.build, theirs.build),
        ] {
            assert_eq!((own.min, own.max), (other.min, other.max));
        }
        assert_eq!(theirs.void_height, ours.void_height);
        assert_eq!(
            (&theirs.zones, theirs.bed_free),
            (&ours.zones, ours.bed_free)
        );
        assert!(theirs.blocks.sections().eq(ours.blocks.sections()));
    }
}

#[test]
fn the_rules_and_the_shop_are_the_same_at_the_other_end() {
    let mut rules = Gameplay::default();
    rules.combat.knockback = 0.123;
    let told = sent(&serde_json::to_value(&rules).unwrap());
    assert_eq!(serde_json::from_value::<Gameplay>(told).unwrap(), rules);
    let shop = Shop::default();
    let told = sent(&serde_json::to_value(&shop).unwrap());
    assert_eq!(serde_json::from_value::<Shop>(told).unwrap(), shop);
}

#[test]
fn what_a_bot_carries_is_the_same_at_the_other_end() {
    let named: Compound = compound! { "display" => compound! { "Name" => "x" } };
    let mut ours = Inventory::new(InventoryKind::Player);
    ours.set_slot(36, ItemStack::new(ItemKind::WoodenSword, 1, Some(named)));
    ours.set_slot(44, ItemStack::new(ItemKind::WhiteWool, 64, None));
    let mut theirs = Inventory::new(InventoryKind::Player);
    // This one is gone by now.
    theirs.set_slot(40, ItemStack::new(ItemKind::Diamond, 3, None));
    unpack(&sent(&bag(&ours)), &mut theirs);
    for slot in 0..ours.slot_count() {
        assert_eq!(theirs.slot(slot), ours.slot(slot), "slot {slot}");
    }
}

#[test]
fn a_map_that_makes_no_sense_is_refused() {
    let good = map(&arena::maps()[0], 0);
    assert!(read_map(&good).is_some());
    let mut bad = good.clone();
    bad.bases[0].color = "no color".into();
    assert!(read_map(&bad).is_none());
    let mut bad = good;
    bad.bases[0].forges.clear();
    assert!(read_map(&bad).is_none());
}
