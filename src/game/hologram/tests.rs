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
fn holograms_stand_over_generators_and_chests_but_not_beds() {
    let mut app = setup(true);
    timeline(&mut app, &[(TimelineStep::DiamondTwo, 2)]);
    let [_first, _other] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    let found = texts(&app, id);
    assert!(found.iter().any(|t| t.contains("Tier §cII|")), "{found:#?}");
    // One over each chest, or one between two that are close, at every base.
    let expected: Vec<_> = round(&app, Mode::Solo)
        .map
        .bases
        .iter()
        .flat_map(super::over_chests)
        .collect();
    let chests = found.iter().filter(|t| t.contains("Punch the chest|"));
    assert_eq!(chests.count(), expected.len());
    // The text shows through walls, so none may tell where a bed is.
    assert!(!found.iter().any(|t| t.contains("Bed")), "{found:#?}");
}

#[test]
fn chests_side_by_side_share_a_text() {
    let mut base = base_of(Mode::Solo, 0);
    base.team_chest = BlockPos::new(0, 65, 0);
    base.ender_chest = BlockPos::new(2, 65, 0);
    assert_eq!(super::over_chests(&base), [DVec3::new(1.5, 65.0, 0.5)]);
    base.ender_chest = BlockPos::new(3, 65, 0);
    let over = [DVec3::new(0.5, 65.0, 0.5), DVec3::new(3.5, 65.0, 0.5)];
    assert_eq!(super::over_chests(&base), over);
}

#[test]
fn a_host_can_leave_the_text_over_chests_out() {
    let mut app = setup(true);
    let file = "[holograms]\nchest = \"\"\nbed = \"an old text\""
        .parse()
        .unwrap();
    let mut errors = Vec::new();
    let changed = crate::config::Texts::build(&file, &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    app.insert_resource(changed);
    let [_first, _other] = solo(&mut app);
    let found = texts(&app, match_of(&app, Mode::Solo));
    assert!(!found.iter().any(|t| t.is_empty()), "{found:#?}");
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
    app.world_mut().entity_mut(hologram).insert(Despawned);
    tick(&mut app, 3);
    assert_eq!(app.world().entities().len(), count);
}
