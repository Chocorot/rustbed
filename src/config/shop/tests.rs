use super::*;

fn build(text: &str) -> (Shop, Mistakes, Mistakes) {
    let (mut errors, mut warnings) = (Vec::new(), Vec::new());
    let shop = Shop::build(toml::from_str(text).unwrap(), &mut errors, &mut warnings);
    (shop, errors, warnings)
}

#[test]
fn the_default_shop_has_no_mistakes() {
    let (shop, errors, warnings) = build(SHOP_FILE);
    assert!(
        errors.is_empty() && warnings.is_empty(),
        "{errors:?} {warnings:?}"
    );
    assert_eq!((shop.items.len(), shop.upgrades.len()), (36, 6));
    assert!(shop.quick_buy.iter().all(Option::is_some));
    // What a file leaves out whole is as in the default one.
    assert_eq!(build("").0, shop);
    let (own, errors, _) = build("trap_prices = [\"9 gold\"]");
    assert!(errors.is_empty());
    assert_eq!(own.items, shop.items);
    assert_eq!(own.trap_costs.len(), 1);
}

#[test]
fn mistakes_name_their_key() {
    let item =
        |more: &str| format!("[[item]]\nid = \"a\"\ncategory = \"blocks\"\nname = \"A\"\n{more}\n");
    let wool = "gives = \"wool\"\nprice = \"1 iron\"";
    for (text, key) in [
        (item("gives = \"wool\"\nprice = \"0 iron\""), "item.0.price"),
        (item("gives = \"wool\"\nprice = \"200 iron\""), "item.0.price"),
        (item("gives = \"wool\"\nprice = \"4 stone\""), "item.0.price"),
        (item("gives = \"wool\"\nprice = 4"), "item.0.price"),
        (item("gives = \"wool\"\nprice = \"4 iron\"\nteam_price = \"x\""), "item.0.team_price"),
        (item("gives = \"axe\"\nprice = \"4 iron\""), "item.0.price"),
        (item("gives = \"axe\"\nprice = [\"1 iron\", \"1 iron\", \"1 iron\", \"no\"]"), "item.0.price.3"),
        (item("gives = \"bedrock\"\nprice = \"4 iron\""), "item.0.gives"),
        (item("gives = \"honey_block\"\nprice = \"4 iron\""), "item.0.gives"),
        (item("gives = \"potion\"\nprice = \"4 iron\""), "item.0.potion"),
        (item(&format!("amount = 65\n{wool}")), "item.0.amount"),
        (item(&format!("enchantments = {{ mending = 1 }}\n{wool}")), "item.0.enchantments.mending"),
        (format!("{}{}", item(wool), item(wool)), "item.1.id"),
        (item(wool).replace("\"blocks\"", "\"none\""), "item.0.category"),
        (item(wool).replace("\"A\"", "\"\""), "item.0.name"),
        ((0..22).map(|n| item(wool).replace("\"a\"", &format!("\"a{n}\""))).collect(), "item.21.category"),
        ("trap_prices = []".into(), "trap_prices"),
        ("[[upgrade]]\nid = \"u\"\nname = \"U\"\nicon = \"x\"\ndoes = \"forge\"\nlevels = [{ price = \"1 iron\" }]".into(), "upgrade.0.icon"),
        ("[[upgrade]]\nid = \"u\"\nname = \"U\"\nicon = \"tnt\"\ndoes = \"heal_pool\"\nlevels = []".into(), "upgrade.0.levels"),
        ("[[trap]]\nid = \"t\"\nname = \"T\"\nicon = \"tnt\"\non = \"team\"\neffects = [{ effect = \"luck\", seconds = 1 }]".into(), "trap.0.effects.0.effect"),
    ] {
        let errors = build(&text).1;
        assert!(errors.iter().any(|(found, _)| found == key), "{text}: {errors:?}");
    }
}

#[test]
fn old_prices_are_carried_over() {
    let old = r#"
[prices]
wool = { currency = "gold", amount = 2 }
clay = { currency = "iron", amount = 12 }
tnt = { currency = "gold", amount = 4 }
bow = { currency = "gold", amount = 12, team_amount = 14 }
golden_pickaxe = { currency = "gold", amount = 5 }
diamond_axe = { currency = "gold", amount = 6, team_amount = 9 }
wol = { currency = "gold", amount = 2 }
[upgrades]
protection_2 = { currency = "diamond", amount = 1 }
sharpness = { currency = "emerald", amount = 1, team_amount = 2 }
trap_3 = { currency = "diamond", amount = 7 }
"#;
    let (text, changed) = carry_over(old).unwrap();
    assert_eq!(changed, 8);
    let (shop, errors, _) = build(&text);
    assert!(errors.is_empty(), "{errors:?}");
    let costs = |id: &str| {
        let words = |p: Price| format!("{} {:?}", p.amount, p.currency);
        let costs = &shop.items[shop.find(id).unwrap()].costs;
        let costs = costs.iter().map(|c| (words(c.price), c.team.map(words)));
        costs.collect::<Vec<_>>()
    };
    assert_eq!(costs("wool"), [("2 Gold".into(), None)]);
    assert_eq!(costs("tnt"), [("4 Gold".into(), None)]);
    assert_eq!(costs("bow"), [("12 Gold".into(), Some("14 Gold".into()))]);
    assert_eq!(costs("pickaxe")[2].0, "5 Gold");
    assert_eq!(costs("axe")[3], ("6 Gold".into(), Some("9 Gold".into())));
    let level = |upgrade: usize, level: usize| shop.upgrades[upgrade].levels[level].cost;
    assert_eq!((level(1, 1).price.amount, level(1, 1).team), (1, None));
    assert_eq!(level(0, 0).price.currency, Currency::Emerald);
    assert_eq!(level(0, 0).team.unwrap().amount, 2);
    assert_eq!(shop.trap_costs[2].price.amount, 7);
    // The comments are still there, and so is everything else.
    assert!(text.contains("# Traps, up to seven."));
    assert_eq!(shop.items.len(), 36);

    assert_eq!(carry_over("").unwrap(), (SHOP_FILE.to_owned(), 0));
    assert!(carry_over("[prices]\nwool = 3").is_none());
}
