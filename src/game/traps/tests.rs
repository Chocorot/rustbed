use crate::config::Shop;

#[test]
fn every_trap_has_its_own_name_for_buying() {
    let shop = Shop::default();
    assert_eq!(shop.traps.len(), 4);
    for trap in &shop.traps {
        let sold = shop
            .traps
            .iter()
            .filter(|other| other.id == trap.id || other.name == trap.name);
        assert_eq!(sold.count(), 1, "{}", trap.id);
        assert!(crate::game::upgrades::sold(&shop, &trap.id));
    }
}
