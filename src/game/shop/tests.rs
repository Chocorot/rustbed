use crate::game::support::*;

#[test]
fn shift_click_buys_and_uses_every_free_place() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    move_player(&mut app, first, arena::feet(base.shop));
    for slot in 9..45 {
        give(&mut app, first, slot, ItemKind::OakPlanks, 64);
    }
    give(&mut app, first, 9, ItemKind::IronIngot, 8);
    give(&mut app, first, 20, base.wool().0, 55);
    give(&mut app, first, 38, base.wool().0, 57);
    command(&mut client, "shop");
    app.update();
    client.send(&click(&app, first, 0, 0, ClickMode::ShiftClick));
    app.update();
    assert_eq!(item(&app, first, 38), (base.wool().0, 64));
    assert_eq!(item(&app, first, 20), (base.wool().0, 64));
    assert_eq!(item(&app, first, 9), (ItemKind::IronIngot, 4));
}
