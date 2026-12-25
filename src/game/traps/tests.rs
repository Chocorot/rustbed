use super::Trap;

#[test]
fn every_trap_has_its_own_name_for_buying() {
    let all = [
        Trap::Trespass,
        Trap::CounterOffensive,
        Trap::Alarm,
        Trap::MinerFatigue,
    ];
    for trap in all {
        let sold = crate::game::upgrades::UPGRADES
            .iter()
            .filter(|upgrade| upgrade.id == trap.id() && upgrade.name == trap.name());
        assert_eq!(sold.count(), 1, "{}", trap.id());
    }
}
