//! What ops may do to players in a match: lightning and sudden death.

use valence::entity::lightning::LightningEntityBundle;
use valence::prelude::*;

use super::combat::{Cause, Hurt};
use super::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply, Sender,
};
use super::matches::Match;
use super::player::Player;
use super::timer::Timer;
use super::GameSet;
use crate::config::Gameplay;

/// How long a bolt stays, which is longer than any client shows it.
const BOLT_TICKS: i64 = 20;

/// Lightning, which is only to be seen: the damage is a `Hurt` of its own.
#[derive(Component)]
struct Bolt(Timer);

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn punish(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut invoked: EventReader<CommandInvoked>,
    players: Query<(Entity, &Username, &Player, &Position), Without<Despawned>>,
    matches: Query<&Match, Without<Despawned>>,
    mut hurts: EventWriter<Hurt>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read() {
        let smite = match command.name {
            "smite" => true,
            "kill" => false,
            _ => continue,
        };
        let target = command.args.first().map_or("", String::as_str);
        let found = players
            .iter()
            .find(|(_, name, ..)| name.0.eq_ignore_ascii_case(target));
        let Some((victim, name, player, position)) = found else {
            let text = format!("{target} is not online.");
            replies.send(Reply::new(command.sender, text));
            continue;
        };
        let seat = player.alive().filter(|seat| {
            let game = matches.get(seat.id);
            game.is_ok_and(|game| game.playing())
        });
        let Some(seat) = seat else {
            let text = format!("{} is not alive in a match.", name.0);
            replies.send(Reply::new(command.sender, text));
            continue;
        };
        let mut hurt = Hurt::lethal(victim, Cause::Operator);
        if smite {
            hurt.amount = gameplay.combat.smite_damage;
            commands.spawn((
                LightningEntityBundle {
                    position: *position,
                    layer: EntityLayerId(seat.id),
                    ..Default::default()
                },
                Bolt(Timer::after(server.current_tick(), BOLT_TICKS)),
            ));
        }
        hurts.send(hurt);
        // The victim sees what happens, and everyone reads of a death.
        if command.sender != Sender::Player(victim) {
            let done = if smite { "Smote" } else { "Killed" };
            replies.send(Reply::new(command.sender, format!("{done} {}.", name.0)));
        }
    }
}

fn fade(
    mut commands: Commands,
    server: Res<Server>,
    bolts: Query<(Entity, &Bolt), Without<Despawned>>,
) {
    for (entity, bolt) in &bolts {
        if bolt.0.done(server.current_tick()) {
            commands.entity(entity).insert(Despawned);
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    for (name, usage) in [("smite", "/smite <player>"), ("kill", "/kill <player>")] {
        app.add_command(CommandSpec {
            name,
            usage,
            permission: Permission::Admin,
            args: Args::Word("player"),
        });
    }
    app.add_systems(Update, (fade, punish).chain().in_set(GameSet::Act));
}

#[cfg(test)]
mod tests;
