use super::{generator_status, Hologram};
use crate::config::TimelineStep;
use crate::game::support::*;

fn texts(app: &App, layer: Entity) -> Vec<String> {
    let world = app.world();
    let holograms = world.iter_entities().filter(|e| !e.contains::<Despawned>());
    holograms
        .filter_map(|e| e.get::<Hologram>())
        .filter(|hologram| hologram.layer == layer)
        .map(|hologram| hologram.lines.join("|"))
        .collect()
}

#[test]
fn a_generator_counts_down_and_gains_tiers() {
    let mut gameplay = Gameplay::default();
    let interval = gameplay.generators.diamond_ticks;
    let status = |gameplay: &Gameplay, at| generator_status(gameplay, ItemKind::Diamond, at);
    assert_eq!(status(&gameplay, 0), (1, interval));
    assert_eq!(status(&gameplay, interval - 1), (1, 1));
    assert_eq!(status(&gameplay, 6 * 60 * 20).0, 2);
    assert_eq!(status(&gameplay, 18 * 60 * 20).0, 3);
    gameplay.timeline.events.clear();
    assert_eq!(status(&gameplay, 1_000_000).0, 1);
}

#[test]
fn holograms_stand_over_generators_and_beds() {
    let mut app = setup(true);
    timeline(&mut app, &[(TimelineStep::DiamondTwo, 2)]);
    let [(first, _client, _), _other] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    let found = texts(&app, id);
    assert!(found.iter().any(|t| t.contains("Tier §cII|")), "{found:#?}");
    let beds = |app: &App| {
        texts(app, id)
            .iter()
            .filter(|t| t.ends_with(" Bed"))
            .count()
    };
    assert_eq!(beds(&app), 2);

    let team = player(&app, first).team.unwrap();
    app.world_mut().get_mut::<Match>(id).unwrap().teams[team].bed = false;
    tick(&mut app, 2);
    assert_eq!(beds(&app), 1);
}

#[test]
fn a_hologram_and_its_stands_go_together() {
    let mut app = setup(true);
    app.update();
    let count = app.world().entities().len();
    let layer = app.world().resource::<Layers>().lobby;
    let lines = vec!["one".into(), "two".into()];
    let mut commands = app.world_mut().commands();
    let hologram = super::spawn(&mut commands, layer, DVec3::ZERO, lines);
    tick(&mut app, 2);
    assert_eq!(app.world().entities().len(), count + 3);
    let found = app.world_mut().get_mut::<Hologram>(hologram);
    found.unwrap().lines.pop();
    tick(&mut app, 3);
    assert_eq!(app.world().entities().len(), count + 2);
    super::remove(&mut app.world_mut().commands(), hologram);
    tick(&mut app, 3);
    assert_eq!(app.world().entities().len(), count);
}
