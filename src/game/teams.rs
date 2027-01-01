//! The colors of names above heads, and health under them, as each client has them.
//! The SDK sends the teams; this says who belongs in which.
//!
//! Players push each other as their own release does it: 1.8 not at all from
//! the server's side, later releases as vanilla. Characters that are not
//! players never push.

use std::collections::HashMap;

use valence::prelude::*;
use valence::protocol::packets::play::scoreboard_display_s2c::ScoreboardPosition;
use valence::protocol::packets::play::scoreboard_objective_update_s2c::{
    ObjectiveMode, ObjectiveRenderType,
};
use valence::protocol::packets::play::scoreboard_player_update_s2c::ScoreboardPlayerUpdateAction;
use valence::protocol::packets::play::{
    ScoreboardDisplayS2c, ScoreboardObjectiveUpdateS2c, ScoreboardPlayerUpdateS2c,
};
use valence::protocol::status_effects::StatusEffect;
use valence::protocol::{VarInt, WritePacket};

use super::effects::Effects;
use super::format;
use super::matches::{Match, Phase};
use super::player::{Life, Player};
use super::LookSet;

pub use rustgate_sdk::teams::*;

/// The team of those who are out for good.
const OUT_TEAM: &str = "9out";
const HEALTH: &str = "health";

/// The health numbers that a client holds, by name. Nothing while it shows none.
#[derive(Component, Default)]
pub struct Hearts(pub Option<HashMap<String, i32>>);

/// The team a player belongs in: one for each color, one more for those who are
/// invisible, whose names enemies must not see, and a gray one, listed last, for
/// all who are out.
fn team_of(game: &Match, player: &Player, effects: Option<&Effects>) -> Option<(String, TeamLook)> {
    if player.life == Life::Eliminated {
        let kind = TeamLook {
            prefix: "§7".into(),
            color: TeamColor::Gray,
            visibility: NameTagVisibility::Always,
            // They fly through players. 1.8 has no such rule and still pushes.
            collision: CollisionRule::Never,
        };
        return Some((OUT_TEAM.into(), kind));
    }
    let team = player.team?;
    let color = game.base(team).color;
    let hidden = effects.is_some_and(|e| e.level(StatusEffect::Invisibility) > 0);
    let name = format!("{team}{}{}", color.name(), if hidden { "~" } else { "" });
    let letter = &color.name()[..1];
    let kind = TeamLook {
        prefix: format!("§{}§l{letter} §r", format::code(color)),
        color: format::packet_color(color),
        visibility: if hidden {
            NameTagVisibility::HideForOtherTeams
        } else {
            NameTagVisibility::Always
        },
        collision: CollisionRule::Always,
    };
    Some((name, kind))
}

fn add(mut commands: Commands, clients: Query<Entity, Added<Client>>) {
    for client in &clients {
        let none = (Team::default(), Hearts::default());
        commands.entity(client).insert(none);
    }
}

fn teams(
    matches: Query<&Match>,
    mut people: Query<(&Player, Option<&Effects>, &mut Team), Without<Despawned>>,
) {
    for (player, effects, mut team) in &mut people {
        let game = player.match_id.and_then(|id| matches.get(id).ok());
        let new = game.and_then(|game| team_of(game, player, effects));
        team.set_if_neq(Team(new));
    }
}

/// Hearts under names, while the viewer's match runs.
fn health(
    matches: Query<&Match>,
    people: Query<(&Username, &Player), Without<Despawned>>,
    mut viewers: Query<(&mut Client, &Player, &mut Hearts), Without<Despawned>>,
) {
    for (mut client, viewer, mut held) in &mut viewers {
        let game = viewer
            .match_id
            .and_then(|id| matches.get(id).ok())
            .filter(|game| matches!(game.phase, Phase::Playing { .. }));
        let Some(game) = game else {
            if held.0.take().is_some() {
                client.write_packet(&ScoreboardObjectiveUpdateS2c {
                    objective_name: HEALTH,
                    mode: ObjectiveMode::Remove,
                });
            }
            continue;
        };
        if held.0.is_none() {
            client.write_packet(&ScoreboardObjectiveUpdateS2c {
                objective_name: HEALTH,
                mode: ObjectiveMode::Create {
                    objective_display_name: "§c❤".into_cow_text(),
                    render_type: ObjectiveRenderType::Integer,
                },
            });
            client.write_packet(&ScoreboardDisplayS2c {
                position: ScoreboardPosition::BelowName,
                score_name: HEALTH,
            });
        }
        let shown = held.0.get_or_insert_with(HashMap::new);
        for (name, player) in people.iter_many(&game.roster) {
            if player.life != Life::Alive {
                continue;
            }
            let hearts = player.health.ceil() as i32;
            if shown.get(&name.0) == Some(&hearts) {
                continue;
            }
            shown.insert(name.0.clone(), hearts);
            client.write_packet(&ScoreboardPlayerUpdateS2c {
                entity_name: &name.0,
                action: ScoreboardPlayerUpdateAction::Update {
                    objective_name: HEALTH,
                    objective_score: VarInt(hearts),
                },
            });
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (add, teams, health)
            .chain()
            .before(TeamSet)
            .in_set(LookSet::Show),
    );
}

#[cfg(test)]
mod tests;
