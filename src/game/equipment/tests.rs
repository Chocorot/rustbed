use std::collections::HashMap;

use valence::entity::armor_stand::ArmorStandEntityBundle;
use valence::prelude::bevy_ecs::schedule::Schedules;
use valence::protocol::packets::play::EntityEquipmentUpdateS2c;
use valence::{CompressionThreshold, ServerSettings};

use crate::game::support::*;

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
    let update = |id| names[id] == super::UPDATE;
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
}

#[test]
fn others_see_what_a_new_entity_wears_and_each_change_of_it() {
    let mut app = App::new();
    // Or a mock client cannot read what comes through a layer.
    app.insert_resource(ServerSettings {
        compression_threshold: CompressionThreshold::DEFAULT,
        ..Default::default()
    });
    testing::add_plugins(&mut app);
    app.add_plugins(GamePlugin { development: true });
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
