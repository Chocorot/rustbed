use super::Hologram;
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
fn a_generator_shows_when_its_next_item_comes() {
    let mut app = setup(true);
    let [_first, _other] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    // Whole seconds, rounded up.
    let shows = |app: &App, seconds: i64| {
        let text = format!("Spawns in §c{seconds} ");
        texts(app, id).iter().any(|t| t.contains(&text))
    };
    let next = |app: &App| {
        let sites = app
            .world()
            .get::<crate::game::generators::Sites>(id)
            .unwrap();
        let site = sites.list.iter().find(|site| site.team.is_none()).unwrap();
        site.next - app.world().resource::<Server>().current_tick()
    };
    tick(&mut app, 2);
    let left = next(&app);
    // The tick has already been counted on when a test looks.
    assert!(shows(&app, (left + 1 + 19) / 20) || shows(&app, (left + 19) / 20));
    tick(&mut app, 40);
    assert_eq!(next(&app), left - 40);
    assert!(!shows(&app, (left + 1 + 19) / 20));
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
