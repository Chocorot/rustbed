use super::{MapMenu, Purpose};
use crate::config::Menus;
use crate::game::matches::Maps;
use crate::game::npc::OnClick;
use crate::game::stats::Profile;
use crate::game::support::*;
use crate::maps::places::Click;

/// A game with a second Solo map, called "other".
fn two_maps() -> App {
    let mut app = setup(true);
    let mut copy = arena::maps().swap_remove(0);
    copy.name = "other".into();
    copy.title = "A \"quoted\" name".into();
    copy.author = "Someone".into();
    let mut maps = app.world_mut().resource_mut::<Maps>();
    maps.0.push(std::sync::Arc::new(copy));
    app
}

fn use_slot(app: &mut App, client: &mut MockClientHelper, hotbar: u16) {
    client.send(&UpdateSelectedSlotC2s { slot: hotbar });
    client.send(&PlayerInteractItemC2s {
        hand: Hand::Main,
        sequence: VarInt(1),
    });
    tick(app, 2);
}

fn choose(app: &mut App, entity: Entity, client: &mut MockClientHelper, slot: i16) {
    client.send(&click(app, entity, slot, 0, ClickMode::Click));
    tick(app, 3);
}

fn menu(app: &App, entity: Entity) -> Option<&MapMenu> {
    let open = app.world().get::<OpenInventory>(entity)?;
    app.world().get::<MapMenu>(open.entity)
}

fn menus_open(app: &mut App) -> usize {
    app.world_mut()
        .query::<&MapMenu>()
        .iter(app.world())
        .count()
}

fn map_of(app: &App, entity: Entity) -> (MatchId, String) {
    let id = player(app, entity).match_id.expect("in a match");
    let game = app.world().get::<Match>(id).unwrap();
    (id, game.map.name.clone())
}

#[test]
fn the_leave_item_returns_to_the_lobby_and_waiting_items_stay_put() {
    let mut app = setup(true);
    let (first, mut client) = connect(&mut app, "First");
    queue(&mut client, Mode::Solo);
    tick(&mut app, 3);
    let id = match_of(&app, Mode::Solo);
    assert_eq!(item(&app, first, 44), (ItemKind::RedBed, 1));
    client.send(&click(&app, first, 44, 0, ClickMode::Click));
    tick(&mut app, 2);
    assert_eq!(item(&app, first, 44), (ItemKind::RedBed, 1));
    assert!(app.world().get::<CursorItem>(first).unwrap().0.is_empty());

    use_slot(&mut app, &mut client, 8);
    tick(&mut app, 5);
    assert_eq!(player(&app, first).life, Life::Lobby);
    assert_eq!(item(&app, first, 44).0, ItemKind::Air);
    assert!(app.world().get_entity(id).is_none());
}

/// Right-clicks the lobby guide of a mode.
fn ask_guide(app: &mut App, player: Entity, client: &mut MockClientHelper, mode: Mode) {
    ask(app, player, client, &Click::Play(mode));
}

/// Right-clicks the character that does this.
fn ask(app: &mut App, player: Entity, client: &mut MockClientHelper, wanted: &Click) {
    let world = app.world_mut();
    let mut guides = world.query::<(&OnClick, &EntityId, &Position)>();
    let (id, position) = guides
        .iter(world)
        .find(|(click, ..)| click.0 == *wanted)
        .map(|(_, id, position)| (id.get(), position.0))
        .expect("a guide for it");
    move_player(app, player, position + DVec3::Z);
    client.send(&PlayerInteractEntityC2s {
        entity_id: VarInt(id),
        interact: EntityInteraction::Interact(Hand::Main),
        sneaking: false,
    });
    tick(app, 3);
}

/// The name and the text of a menu's slot, as JSON.
fn shown(app: &App, entity: Entity, slot: u16) -> String {
    let open = app.world().get::<OpenInventory>(entity).expect("a menu");
    let window = app.world().get::<Inventory>(open.entity).unwrap();
    format!("{:?}", window.slot(slot))
}

fn mark(app: &mut App, entity: Entity, client: &mut MockClientHelper, slot: i16) {
    client.send(&click(app, entity, slot, 1, ClickMode::Click));
    tick(app, 3);
}

fn profile(app: &App, entity: Entity) -> &Profile {
    app.world().get::<Profile>(entity).unwrap()
}

#[test]
fn a_guide_offers_the_maps_and_a_chosen_one_is_kept() {
    let mut app = two_maps();
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    let (second, mut other) = connect(&mut app, "Second");
    tick(&mut app, 2);
    ask_guide(&mut app, first, &mut client, Mode::Solo);
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Guide));
    // Nothing to go back to.
    assert!(!shown(&app, first, 13).contains("Rejoin"));
    choose(&mut app, first, &mut client, 15);
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Select));
    // By name: "A "quoted" name" is before "eight".
    assert!(shown(&app, first, 10).contains("By: §fSomeone"));
    // The arrow leads back.
    choose(&mut app, first, &mut client, 45);
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Guide));
    choose(&mut app, first, &mut client, 15);
    choose(&mut app, first, &mut client, 10);
    assert_eq!(map_of(&app, first).1, "other");
    // The leave item is all there is to hold.
    assert_eq!(item(&app, first, 40).0, ItemKind::Air);
    assert_eq!(menus_open(&mut app), 0);

    // The selector counts who waits, and "Play" joins the match that waits.
    ask_guide(&mut app, second, &mut other, Mode::Solo);
    choose(&mut app, second, &mut other, 15);
    let text = shown(&app, second, 10);
    assert!(text.contains("Open Games: §a1"), "{text}");
    assert!(text.contains("Players Waiting: §a1"), "{text}");
    choose(&mut app, second, &mut other, 45);
    choose(&mut app, second, &mut other, 11);
    assert_eq!(map_of(&app, second), map_of(&app, first));
}

#[test]
fn the_small_menu_closes_and_ignores_empty_slots() {
    let mut app = setup(true);
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 2);
    ask_guide(&mut app, first, &mut client, Mode::Doubles);
    choose(&mut app, first, &mut client, 0);
    assert_eq!(menus_open(&mut app), 1);
    choose(&mut app, first, &mut client, 26);
    assert_eq!(menus_open(&mut app), 0);
    assert_eq!(player(&app, first).life, Life::Lobby);
}

#[test]
fn favorites_are_marked_at_once_and_come_first_the_next_time() {
    let mut app = two_maps();
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 2);
    ask_guide(&mut app, first, &mut client, Mode::Solo);
    choose(&mut app, first, &mut client, 15);
    // Without a favorite, a random one says so and the menu stays.
    choose(&mut app, first, &mut client, 50);
    assert_eq!(player(&app, first).life, Life::Lobby);
    assert_eq!(menus_open(&mut app), 1);

    mark(&mut app, first, &mut client, 11);
    assert_eq!(profile(&app, first).favorite_maps, ["eight"]);
    // It has its star, and stays where it is while the menu is open.
    assert!(shown(&app, first, 11).contains('✯'));
    assert!(!shown(&app, first, 10).contains('✯'));
    choose(&mut app, first, &mut client, 45);
    choose(&mut app, first, &mut client, 15);
    assert!(shown(&app, first, 10).contains('✯'));
    mark(&mut app, first, &mut client, 10);
    assert!(profile(&app, first).favorite_maps.is_empty());
    mark(&mut app, first, &mut client, 10);

    choose(&mut app, first, &mut client, 50);
    assert_eq!(map_of(&app, first).1, "eight");
}

#[test]
fn many_maps_have_pages() {
    let mut app = setup(true);
    let map = arena::maps().swap_remove(0);
    let mut maps = app.world_mut().resource_mut::<Maps>();
    for number in 0..24 {
        let mut copy = map.clone();
        copy.name = format!("map{number}");
        copy.title = format!("Copy {number:02}");
        maps.0.push(std::sync::Arc::new(copy));
    }
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 2);
    ask_guide(&mut app, first, &mut client, Mode::Solo);
    choose(&mut app, first, &mut client, 15);
    assert!(shown(&app, first, 34).contains("Copy 20"));
    assert!(!shown(&app, first, 47).contains("Page"));
    choose(&mut app, first, &mut client, 51);
    assert!(shown(&app, first, 10).contains("Copy 21"));
    assert!(!shown(&app, first, 51).contains("Page"));
    choose(&mut app, first, &mut client, 47);
    assert!(shown(&app, first, 10).contains("Copy 00"));
    choose(&mut app, first, &mut client, 51);
    choose(&mut app, first, &mut client, 12);
    assert_eq!(map_of(&app, first).1, "map23");
}

#[test]
fn the_guide_brings_a_player_back_to_their_match() {
    let mut app = setup(true);
    let [(first, mut client), (_, mut other)] =
        ["First", "Second"].map(|name| connect(&mut app, name));
    queue(&mut client, Mode::Solo);
    queue(&mut other, Mode::Solo);
    tick(&mut app, START_DELAY + 10);
    let id = map_of(&app, first).0;
    command(&mut client, "lobby");
    tick(&mut app, 10);
    assert_eq!(player(&app, first).life, Life::Lobby);
    ask_guide(&mut app, first, &mut client, Mode::Solo);
    assert!(shown(&app, first, 13).contains("Rejoin"));
    choose(&mut app, first, &mut client, 13);
    tick(&mut app, 10);
    assert_eq!(map_of(&app, first).0, id);
}

#[test]
fn matches_on_other_maps_leave_nothing_behind() {
    let mut app = two_maps();
    leaving_is_final(&mut app);
    let [(first, mut client), (_, mut other)] =
        ["First", "Second"].map(|name| connect(&mut app, name));
    tick(&mut app, 3);
    let mut counts = Vec::new();
    let mut maps = Vec::new();
    for _ in 0..5 {
        queue(&mut client, Mode::Solo);
        queue(&mut other, Mode::Solo);
        tick(&mut app, 3);
        maps.push(map_of(&app, first).1);
        tick(&mut app, START_DELAY + 40);
        command(&mut client, "lobby");
        tick(&mut app, RESET_DELAY + 8);
        assert_eq!(player(&app, first).life, Life::Lobby);
        client.clear_received();
        other.clear_received();
        counts.push(app.world().entities().len());
    }
    assert!(maps.windows(2).all(|two| two[0] != two[1]), "{maps:?}");
    assert!(counts.iter().all(|count| *count == counts[0]), "{counts:?}");
}

#[test]
fn a_match_against_bots_is_set_up_in_the_menu_and_the_choice_is_kept() {
    let mut app = two_maps();
    stand_in(&mut app);
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 2);
    ask(&mut app, first, &mut client, &Click::Bots(Mode::Solo));
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Bots));
    // Nothing was open before it.
    assert!(!shown(&app, first, 45).contains("Go Back"));
    // A Noob, until someone chooses.
    let green = |app: &App, slot| shown(app, first, slot).contains("LimeStainedGlassPane");
    assert!(shown(&app, first, 10).contains("✔") && green(&app, 19));
    choose(&mut app, first, &mut client, 14);
    // The panes under the items choose too.
    choose(&mut app, first, &mut client, 40);
    assert!(shown(&app, first, 14).contains("✔ YouTuber") && green(&app, 23));
    assert!(shown(&app, first, 31).contains("✔ 3 bots") && green(&app, 40));
    assert!(!shown(&app, first, 10).contains("✔") && !green(&app, 19));
    assert!(shown(&app, first, 33).contains("7 bots"));
    choose(&mut app, first, &mut client, 47);
    // A match against bots has no favorite of chance.
    assert!(!shown(&app, first, 50).contains("Favorite"));
    choose(&mut app, first, &mut client, 10);
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Bots));
    assert!(shown(&app, first, 47).contains("quoted"));
    choose(&mut app, first, &mut client, 49);
    tick(&mut app, 10);
    let (id, map) = map_of(&app, first);
    assert_eq!(map, "other");
    assert_eq!(app.world().get::<Match>(id).unwrap().roster.len(), 4);
    let bots = &profile(&app, first).bots;
    assert_eq!((bots.level.as_str(), bots.count), ("YouTuber", 3));
}

/// Menus as a host may write them, with the bots in the menu of a mode.
fn bots_in_the_guide(app: &mut App) {
    let file = "[play]\ntitle = \"{mode}\"\nrows = 3\n\
                [[play.item]]\nslot = 13\nicon = \"iron_sword\"\n\
                name = \"Play with Bots\"\nclick = \"bots\"";
    let mut errors = Vec::new();
    let menus = Menus::build(toml::from_str(file).unwrap(), &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    app.insert_resource(menus);
    stand_in(app);
}

#[test]
fn back_leads_all_the_way_also_after_the_maps() {
    let mut app = two_maps();
    bots_in_the_guide(&mut app);
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 2);
    ask_guide(&mut app, first, &mut client, Mode::Solo);
    choose(&mut app, first, &mut client, 13);
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Bots));
    choose(&mut app, first, &mut client, 47);
    choose(&mut app, first, &mut client, 10);
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Bots));
    choose(&mut app, first, &mut client, 45);
    assert_eq!(menu(&app, first).map(|m| m.purpose), Some(Purpose::Guide));
}

#[test]
fn only_modes_for_single_players_have_bots_and_a_host_can_turn_them_off() {
    let mut app = setup(true);
    bots_in_the_guide(&mut app);
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 2);
    ask_guide(&mut app, first, &mut client, Mode::Solo);
    assert!(shown(&app, first, 13).contains("Bots"));
    ask_guide(&mut app, first, &mut client, Mode::Doubles);
    assert!(!shown(&app, first, 13).contains("Bots"));
    app.world_mut().resource_mut::<Settings>().bots.enabled = false;
    ask_guide(&mut app, first, &mut client, Mode::Solo);
    assert!(!shown(&app, first, 13).contains("Bots"));
    // Their own guide says so.
    app.world_mut().entity_mut(first).remove::<OpenInventory>();
    tick(&mut app, 2);
    said(&mut client);
    ask(&mut app, first, &mut client, &Click::Bots(Mode::Solo));
    assert!(app.world().get::<OpenInventory>(first).is_none());
    let lines = said(&mut client);
    assert!(lines.iter().any(|l| l.contains("no bots")), "{lines:?}");
}

#[test]
fn a_host_can_change_the_menus() {
    let mut app = setup(true);
    tick(&mut app, 1);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 2);
    let file = "[play]\ntitle = \"&c{mode}\"\nrows = 1\nfill = \"stone\"\n\
                [[play.item]]\nslot = 4\nicon = \"dirt\"\nname = \"{players} play\"\n\
                lines = [\"a\"]\nclick = \"command play doubles\"\n\
                [waiting]\n[[waiting.item]]\nslot = 0\nicon = \"clock\"\n\
                name = \"Out, {player}\"\nclick = \"leave\"";
    let file = file.replace(", {player}", "");
    let mut errors = Vec::new();
    let menus = Menus::build(toml::from_str(&file).unwrap(), &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    app.insert_resource(menus);
    ask_guide(&mut app, first, &mut client, Mode::Solo);
    assert!(shown(&app, first, 4).contains("0 play"));
    assert!(shown(&app, first, 0).contains("Stone"));
    choose(&mut app, first, &mut client, 0);
    assert_eq!(menus_open(&mut app), 1);
    choose(&mut app, first, &mut client, 4);
    tick(&mut app, 3);
    let id = player(&app, first).match_id.unwrap();
    assert_eq!(app.world().get::<Match>(id).unwrap().mode, Mode::Doubles);
    assert_eq!(item(&app, first, 36), (ItemKind::Clock, 1));
    assert_eq!(item(&app, first, 44).0, ItemKind::Air);
    use_slot(&mut app, &mut client, 0);
    tick(&mut app, 3);
    assert_eq!(player(&app, first).life, Life::Lobby);
}
