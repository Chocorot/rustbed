use std::collections::HashMap;

use valence::entity::armor_stand::ArmorStandEntityBundle;
use valence::prelude::bevy_ecs::schedule::Schedules;
use valence::protocol::packets::play::{
    EntitiesDestroyS2c, EntityEquipmentUpdateS2c, PlayerSpawnS2c,
};
use valence::protocol::status_effects::StatusEffect;
use valence::{CompressionThreshold, ServerSettings};

use crate::game::effects::ApplyEffect;
use crate::game::spectate::Ghosts;
use crate::game::support::*;

/// A game whose mock clients can read what comes through a layer.
fn uncompressed() -> App {
    let mut app = App::new();
    app.insert_resource(ServerSettings {
        compression_threshold: CompressionThreshold::DEFAULT,
        ..Default::default()
    });
    testing::add_plugins(&mut app);
    app.insert_resource(crate::game::Development(true))
        .add_plugins((rustgate_sdk::SdkPlugin, GamePlugin));
    app
}

/// Bevy knows which systems touch the same things without an order between them. That is
/// the same at every start, while a bad order comes up only in some.
#[test]
fn the_order_of_equipment_is_not_left_to_chance() {
    let mut app = setup(true);
    tick(&mut app, 1);
    let schedules = app.world().resource::<Schedules>();
    let schedule = schedules.get(PostUpdate).unwrap();
    let names: HashMap<_, _> = schedule
        .systems()
        .unwrap()
        .map(|(id, system)| (id, system.name()))
        .collect();
    let update = |id| names[id] == rustgate_sdk::equipment::UPDATE;
    assert!(names.keys().any(update));
    let open: Vec<_> = schedule
        .graph()
        .conflicting_systems()
        .iter()
        .filter_map(|(a, b, _)| match (update(a), update(b)) {
            (true, _) => Some(&names[b]),
            (_, true) => Some(&names[a]),
            _ => None,
        })
        // What numbers new entities, and what fills, reads and clears the layers.
        .filter(|name| name.starts_with("valence_entity::") || name.starts_with("valence_server::"))
        .collect();
    assert!(open.is_empty(), "no order between equipment and {open:?}");
    // What a client is told of a newly shown entity comes after what shows it.
    let load = |id| names[id] == rustgate_sdk::equipment::LOAD;
    assert!(names.keys().any(load));
    let shows = |id| {
        let name: &str = &names[id];
        name.ends_with("::handle_layer_messages") || name.ends_with("::update_view_and_layers")
    };
    assert_eq!(names.keys().filter(|id| shows(id)).count(), 2);
    let mut open = schedule.graph().conflicting_systems().iter();
    assert!(!open.any(|(a, b, _)| (load(a) && shows(b)) || (load(b) && shows(a))));
}

#[test]
fn others_see_what_a_new_entity_wears_and_each_change_of_it() {
    let mut app = uncompressed();
    let (viewer, mut client) = connect(&mut app, "Viewer");
    tick(&mut app, 5);
    client.clear_received();
    let layer = app.world().resource::<Layers>().lobby;
    let position = *app.world().get::<Position>(viewer).unwrap();
    let mut worn = Equipment::default();
    worn.set_head(ItemStack::new(ItemKind::DiamondBlock, 1, None));
    let stand = ArmorStandEntityBundle {
        layer: EntityLayerId(layer),
        position,
        ..Default::default()
    };
    let stand = app.world_mut().spawn((stand, worn)).id();
    let mut seen = |app: &mut App| -> Vec<_> {
        tick(app, 1);
        let frames = client.collect_received().0;
        frames
            .iter()
            .filter(|frame| frame.id == EntityEquipmentUpdateS2c::ID)
            .map(|frame| frame.decode::<EntityEquipmentUpdateS2c>().unwrap())
            .map(|packet| (packet.entity_id.0, packet.equipment[0].item.item))
            .collect()
    };
    let first = seen(&mut app);
    let id = app.world().get::<EntityId>(stand).unwrap().get();
    assert_eq!(first, [(id, ItemKind::DiamondBlock)]);
    for item in [ItemKind::EmeraldBlock, ItemKind::Stone, ItemKind::Dirt] {
        let mut worn = app.world_mut().get_mut::<Equipment>(stand).unwrap();
        worn.set_head(ItemStack::new(item, 1, None));
        assert_eq!(seen(&mut app), [(id, item)]);
    }
}

/// Slots as others are told of them.
const HAND: i8 = Equipment::MAIN_HAND_IDX as i8;
const OFF_HAND: i8 = Equipment::OFF_HAND_IDX as i8;
const FEET: i8 = Equipment::FEET_IDX as i8;
const LEGS: i8 = Equipment::LEGS_IDX as i8;
const CHEST: i8 = Equipment::CHEST_IDX as i8;
const HEAD: i8 = Equipment::HEAD_IDX as i8;

/// What a client draws on each player it was shown. As in a real client, a player who is
/// shown anew wears nothing until the client is told.
#[derive(Default)]
struct Drawn(HashMap<i32, HashMap<i8, ItemKind>>);

impl Drawn {
    fn follow(&mut self, client: &mut MockClientHelper) {
        for frame in client.collect_received().0 {
            match frame.id {
                PlayerSpawnS2c::ID => {
                    let packet = frame.decode::<PlayerSpawnS2c>().unwrap();
                    self.0.insert(packet.entity_id.0, HashMap::new());
                }
                EntitiesDestroyS2c::ID => {
                    let packet = frame.decode::<EntitiesDestroyS2c>().unwrap();
                    for id in packet.entity_ids.iter() {
                        self.0.remove(&id.0);
                    }
                }
                EntityEquipmentUpdateS2c::ID => {
                    let packet = frame.decode::<EntityEquipmentUpdateS2c>().unwrap();
                    let Some(worn) = self.0.get_mut(&packet.entity_id.0) else {
                        continue;
                    };
                    for entry in packet.equipment {
                        if entry.item.is_empty() {
                            worn.remove(&entry.slot);
                        } else {
                            worn.insert(entry.slot, entry.item.item);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// How many packets about equipment a client got, and of whom.
fn told(client: &mut MockClientHelper) -> Vec<i32> {
    let frames = client.collect_received().0;
    let frames = frames
        .iter()
        .filter(|frame| frame.id == EntityEquipmentUpdateS2c::ID);
    frames
        .map(|frame| frame.decode::<EntityEquipmentUpdateS2c>().unwrap())
        .map(|packet| packet.entity_id.0)
        .collect()
}

/// Two enemies: one who walks, and one who stands still at the base of the first.
struct Enemies {
    app: App,
    walker: Entity,
    id: i32,
    client: MockClientHelper,
    drawn: Drawn,
    near: DVec3,
}

impl Enemies {
    fn new() -> Self {
        let mut app = uncompressed();
        let [(walker, ..), (viewer, client, _)] = solo(&mut app);
        let near = app.world().get::<Position>(walker).unwrap().0;
        move_player(&mut app, viewer, near + DVec3::X);
        let id = app.world().get::<EntityId>(walker).unwrap().get();
        let mut enemies = Self {
            app,
            walker,
            id,
            client,
            drawn: Drawn::default(),
            near,
        };
        enemies.walk_away();
        enemies
    }

    fn tick(&mut self, count: i64) {
        for _ in 0..count {
            tick(&mut self.app, 1);
            self.drawn.follow(&mut self.client);
        }
    }

    fn walk_away(&mut self) {
        move_player(&mut self.app, self.walker, self.near + DVec3::X * 200.0);
        self.tick(3);
        assert_eq!(self.worn(), None, "still in view");
    }

    fn come_back(&mut self) {
        move_player(&mut self.app, self.walker, self.near);
        self.tick(1);
    }

    /// What the viewer sees the other wear and hold, or nothing if they do not see them.
    fn worn(&self) -> Option<Vec<(i8, ItemKind)>> {
        let worn = self.drawn.0.get(&self.id)?;
        let mut worn: Vec<_> = worn.iter().map(|(slot, item)| (*slot, *item)).collect();
        worn.sort_by_key(|(slot, _)| *slot);
        Some(worn)
    }
}

/// The shield is for blocking with a sword.
const OUTFIT: [(i8, ItemKind); 6] = [
    (HAND, ItemKind::WoodenSword),
    (OFF_HAND, ItemKind::Shield),
    (FEET, ItemKind::LeatherBoots),
    (LEGS, ItemKind::LeatherLeggings),
    (CHEST, ItemKind::LeatherChestplate),
    (HEAD, ItemKind::LeatherHelmet),
];

#[test]
fn who_stands_still_sees_what_an_enemy_wears_who_walks_into_view() {
    let mut enemies = Enemies::new();
    enemies.come_back();
    assert_eq!(enemies.worn().as_deref(), Some(&OUTFIT[..]));
}

#[test]
fn who_stands_still_sees_what_an_enemy_wears_who_respawns() {
    let mut enemies = Enemies::new();
    enemies.come_back();
    drop_into_void(&mut enemies.app, enemies.walker);
    enemies.tick(3);
    assert_eq!(enemies.worn(), None, "the dead are hidden");
    enemies.tick(RESPAWN_DELAY + 5);
    assert!(player(&enemies.app, enemies.walker).alive().is_some());
    assert_eq!(enemies.worn().as_deref(), Some(&OUTFIT[..]));
}

#[test]
fn an_invisible_enemy_who_walks_into_view_shows_no_armor() {
    let mut enemies = Enemies::new();
    enemies.app.world_mut().send_event(ApplyEffect {
        player: enemies.walker,
        effect: StatusEffect::Invisibility,
        level: 1,
        ticks: 30,
    });
    enemies.tick(3);
    enemies.come_back();
    for _ in 0..10 {
        let worn = enemies.worn().expect("in view");
        assert!(worn.iter().all(|(slot, _)| *slot <= OFF_HAND), "{worn:?}");
        enemies.tick(1);
    }
    enemies.tick(30);
    assert_eq!(enemies.worn().as_deref(), Some(&OUTFIT[..]));
}

#[test]
fn who_sees_an_enemy_already_is_not_told_again_when_they_walk_on() {
    let mut enemies = Enemies::new();
    move_player(&mut enemies.app, enemies.walker, enemies.near);
    tick(&mut enemies.app, 1);
    assert_eq!(told(&mut enemies.client), [enemies.id]);
    // Into the next chunk, which is in view too.
    for step in [16.0, 0.0] {
        let place = enemies.near + DVec3::X * step;
        move_player(&mut enemies.app, enemies.walker, place);
        tick(&mut enemies.app, 1);
        assert!(told(&mut enemies.client).is_empty());
    }
}

/// The dead are in a layer of their own. What leaves it with its things on
/// is shown with them. A player who respawns gets theirs a tick later.
#[test]
fn who_stands_still_sees_what_one_from_the_hidden_layer_wears() {
    let mut enemies = Enemies::new();
    enemies.come_back();
    let world = enemies.app.world_mut();
    let arena = world.get::<EntityLayerId>(enemies.walker).unwrap().0;
    let hidden = world.get::<Ghosts>(arena).unwrap().0;
    let mut worn = Equipment::default();
    worn.set_head(ItemStack::new(ItemKind::DiamondBlock, 1, None));
    let stand = ArmorStandEntityBundle {
        layer: EntityLayerId(hidden),
        position: Position(enemies.near),
        ..Default::default()
    };
    let ghost = world.spawn((stand, worn)).id();
    tick(&mut enemies.app, 2);
    enemies.client.clear_received();
    let world = enemies.app.world_mut();
    let id = world.get::<EntityId>(ghost).unwrap().get();
    world.get_mut::<EntityLayerId>(ghost).unwrap().0 = arena;
    tick(&mut enemies.app, 1);
    assert_eq!(told(&mut enemies.client), [id]);
    tick(&mut enemies.app, 5);
    assert!(told(&mut enemies.client).is_empty());
}
