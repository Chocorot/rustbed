use valence::protocol::status_effects::StatusEffect;

use super::{ApplyEffect, Effects};
use crate::game::combat::{Cause, Hurt};
use crate::game::support::*;

fn give_effect(app: &mut App, player: Entity, effect: StatusEffect, level: u8, ticks: i64) {
    app.world_mut().send_event(ApplyEffect {
        player,
        effect,
        level,
        ticks,
    });
    app.update();
}

fn level(app: &App, player: Entity, effect: StatusEffect) -> u8 {
    app.world().get::<Effects>(player).unwrap().level(effect)
}

fn hurt(app: &mut App, victim: Entity, attacker: Option<Entity>, amount: f32) {
    app.world_mut().send_event(Hurt {
        victim,
        attacker,
        cause: Cause::Projectile,
        amount,
        knockback: None,
    });
    app.update();
}

#[test]
fn the_stronger_effect_wins_and_runs_out() {
    let mut app = setup(true);
    let [(first, _, _), _] = solo(&mut app);
    let speed = StatusEffect::Speed;
    give_effect(&mut app, first, speed, 2, 40);
    give_effect(&mut app, first, speed, 1, 400);
    assert_eq!(level(&app, first, speed), 2);
    give_effect(&mut app, first, speed, 2, 60);
    tick(&mut app, 45);
    assert_eq!(level(&app, first, speed), 2);
    tick(&mut app, 20);
    assert_eq!(level(&app, first, speed), 0);
}

#[test]
fn golden_hearts_go_first_and_regeneration_heals() {
    let mut app = setup(true);
    let [(first, _, _), (second, _, _)] = solo(&mut app);
    give_effect(&mut app, first, StatusEffect::Absorption, 1, 600);
    hurt(&mut app, first, Some(second), 6.0);
    // Leather armor lets 18 of 25 parts through, and four go to the hearts.
    let expected = STARTING_HEALTH - (6.0 * 18.0 / 25.0 - 4.0);
    assert!((player(&app, first).health - expected).abs() < 0.001);
    tick(&mut app, 11);
    give_effect(&mut app, first, StatusEffect::Regeneration, 2, 101);
    tick(&mut app, 101);
    assert_eq!(player(&app, first).health, STARTING_HEALTH);
}

#[test]
fn poison_never_kills_and_death_clears_all() {
    let mut app = setup(true);
    let [(first, _, _), _] = solo(&mut app);
    app.world_mut().get_mut::<Player>(first).unwrap().health = 3.0;
    give_effect(&mut app, first, StatusEffect::Poison, 1, 500);
    tick(&mut app, 200);
    assert_eq!(player(&app, first).life, Life::Alive);
    assert!(player(&app, first).health >= 1.0 && player(&app, first).health < 3.0);
    app.world_mut().send_event(Hurt::lethal(first, Cause::Void));
    tick(&mut app, 2);
    assert_eq!(level(&app, first, StatusEffect::Poison), 0);
}

#[test]
fn a_hit_shows_an_invisible_player() {
    let mut app = setup(true);
    let [(first, _, _), (second, _, _)] = solo(&mut app);
    let invisibility = StatusEffect::Invisibility;
    let invisible = |app: &App| {
        app.world()
            .get::<valence::entity::entity::Flags>(first)
            .unwrap()
            .invisible()
    };
    give_effect(&mut app, first, invisibility, 1, 600);
    assert!(invisible(&app));
    hurt(&mut app, first, Some(second), 1.0);
    tick(&mut app, 2);
    assert_eq!(level(&app, first, invisibility), 0);
    assert!(!invisible(&app));
}
