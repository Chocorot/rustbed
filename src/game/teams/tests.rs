use super::{Hearts, Teams, NPC_TEAM};
use crate::game::npc::Npc;
use crate::game::support::*;

fn teams(app: &App, player: Entity) -> &Teams {
    app.world().get::<Teams>(player).unwrap()
}

fn health(app: &App, player: Entity, name: &str) -> Option<i32> {
    let hearts = app.world().get::<Hearts>(player).unwrap();
    hearts.0.as_ref()?.get(name).copied()
}

#[test]
fn names_take_team_colors_and_hearts_follow_health() {
    let mut app = setup(true);
    let [(first, mut client, _), (second, _other, _)] = solo(&mut app);
    for (name, entity) in [("First", first), ("Second", second)] {
        let team = player(&app, entity).team.unwrap();
        let color = round(&app, Mode::Solo).base(team).color.name();
        let held = teams(&app, first).of(name).unwrap();
        assert_eq!(held, format!("{team}{color}"));
    }
    let id = match_of(&app, Mode::Solo);
    let mut npcs = app.world_mut().query::<(&Npc, &EntityLayerId)>();
    let keepers: Vec<String> = npcs
        .iter(app.world())
        .filter(|(_, layer)| layer.0 == id)
        .map(|(npc, _)| npc.profile_name())
        .collect();
    assert_eq!(keepers.len(), 16);
    for name in &keepers {
        assert_eq!(teams(&app, first).of(name), Some(NPC_TEAM));
    }
    assert_eq!(health(&app, first, "Second"), Some(20));

    move_player(&mut app, first, DVec3::new(0.5, 65.0, 9.5));
    move_player(&mut app, second, DVec3::new(1.5, 65.0, 9.5));
    let target = app.world().get::<EntityId>(second).unwrap().get();
    attack(&mut client, target);
    tick(&mut app, 2);
    let hearts = health(&app, first, "Second").unwrap();
    assert!(hearts < 20, "{hearts}");

    command(&mut client, "lobby");
    tick(&mut app, 4);
    assert_eq!(teams(&app, first).of("First"), None);
    assert_eq!(health(&app, first, "Second"), None);
}

#[test]
fn only_who_is_out_passes_through_players() {
    use valence::protocol::packets::play::team_s2c::CollisionRule;
    let mut app = setup(true);
    let [(first, _client, _), (second, _other, _)] = solo(&mut app);
    app.world_mut().get_mut::<Player>(second).unwrap().life = Life::Eliminated;
    tick(&mut app, 1);
    for viewer in [first, second] {
        let teams = teams(&app, viewer);
        let rule = |name| teams.look(teams.of(name).unwrap()).unwrap().collision;
        assert_eq!(rule("First"), CollisionRule::Always);
        assert_eq!(rule("Second"), CollisionRule::Never);
    }
}
