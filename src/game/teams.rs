//! Colored names above heads, and health under them, as each client has them.
//!
//! A client refuses what does not fit what it holds, so this mirrors it and
//! sends only the difference.
//!
//! Players push each other as their own release does it: 1.8 not at all from
//! the server's side, later releases as vanilla. Characters that are not
//! players never push.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use valence::prelude::*;
use valence::protocol::packets::play::scoreboard_display_s2c::ScoreboardPosition;
use valence::protocol::packets::play::scoreboard_objective_update_s2c::{
    ObjectiveMode, ObjectiveRenderType,
};
use valence::protocol::packets::play::scoreboard_player_update_s2c::ScoreboardPlayerUpdateAction;
use valence::protocol::packets::play::team_s2c::{
    CollisionRule, Mode, NameTagVisibility, TeamColor, TeamFlags,
};
use valence::protocol::packets::play::{
    ScoreboardDisplayS2c, ScoreboardObjectiveUpdateS2c, ScoreboardPlayerUpdateS2c, TeamS2c,
};
use valence::protocol::status_effects::StatusEffect;
use valence::protocol::{VarInt, WritePacket};

use super::effects::Effects;
use super::format;
use super::matches::{Match, Phase};
use super::npc::Npc;
use super::player::{Life, Player};

/// The team of the characters that are not players: no name, no pushing.
pub const NPC_TEAM: &str = "npc";
/// The team of those who are out for good.
const OUT_TEAM: &str = "9out";
const HEALTH: &str = "health";

#[derive(Clone, PartialEq)]
struct Kind {
    prefix: String,
    color: TeamColor,
    visibility: NameTagVisibility,
    collision: CollisionRule,
}

#[derive(Clone)]
struct Held {
    kind: Kind,
    members: BTreeSet<String>,
}

/// The teams and health numbers that a client holds.
#[derive(Component, Default)]
pub struct Teams {
    teams: BTreeMap<String, Held>,
    health: Option<HashMap<String, i32>>,
}

impl Teams {
    /// The team that a client has a name in.
    #[cfg(test)]
    pub fn of(&self, name: &str) -> Option<&str> {
        let mut found = self.teams.iter().filter(|(_, t)| t.members.contains(name));
        let team = found.next();
        assert!(found.next().is_none(), "{name} is in two teams");
        team.map(|(team, _)| team.as_str())
    }

    #[cfg(test)]
    pub fn health(&self, name: &str) -> Option<i32> {
        self.health.as_ref()?.get(name).copied()
    }
}

fn packet<'a>(name: &'a str, mode: Mode<'a>) -> TeamS2c<'a> {
    TeamS2c {
        team_name: name,
        mode,
    }
}

fn create<'a>(name: &'a str, team: &'a Held, update: bool) -> TeamS2c<'a> {
    let kind = &team.kind;
    let display = std::borrow::Cow::Owned(name.to_owned().into_text());
    let prefix = std::borrow::Cow::Owned(kind.prefix.clone().into_text());
    let suffix = std::borrow::Cow::Owned(Text::default());
    let mode = if update {
        Mode::UpdateTeamInfo {
            team_display_name: display,
            friendly_flags: TeamFlags::new(),
            name_tag_visibility: kind.visibility,
            collision_rule: kind.collision,
            team_color: kind.color,
            team_prefix: prefix,
            team_suffix: suffix,
        }
    } else {
        Mode::CreateTeam {
            team_display_name: display,
            friendly_flags: TeamFlags::new(),
            name_tag_visibility: kind.visibility,
            collision_rule: kind.collision,
            team_color: kind.color,
            team_prefix: prefix,
            team_suffix: suffix,
            entities: team.members.iter().map(String::as_str).collect(),
        }
    };
    packet(name, mode)
}

/// Brings a client from the teams it holds to those it should. Names leave
/// before they join elsewhere, because 1.8 fails on removing a moved one.
fn sync(client: &mut Client, held: &mut BTreeMap<String, Held>, wanted: BTreeMap<String, Held>) {
    for (name, team) in held.iter() {
        let Some(want) = wanted.get(name) else {
            client.write_packet(&packet(name, Mode::RemoveTeam));
            continue;
        };
        let left: Vec<&str> = team
            .members
            .difference(&want.members)
            .map(String::as_str)
            .collect();
        if !left.is_empty() {
            client.write_packet(&packet(name, Mode::RemoveEntities { entities: left }));
        }
    }
    for (name, want) in &wanted {
        let Some(team) = held.get(name) else {
            client.write_packet(&create(name, want, false));
            continue;
        };
        if team.kind != want.kind {
            client.write_packet(&create(name, want, true));
        }
        let joined: Vec<&str> = want
            .members
            .difference(&team.members)
            .map(String::as_str)
            .collect();
        if !joined.is_empty() {
            client.write_packet(&packet(name, Mode::AddEntities { entities: joined }));
        }
    }
    *held = wanted;
}

/// The team a player belongs in: one for each color, one more for those who are
/// invisible, whose names enemies must not see, and a gray one, listed last, for
/// all who are out.
fn team_of(game: &Match, player: &Player, effects: Option<&Effects>) -> Option<(String, Kind)> {
    if player.life == Life::Eliminated {
        let kind = Kind {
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
    let kind = Kind {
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

fn join(teams: &mut BTreeMap<String, Held>, name: String, kind: Kind, member: String) {
    let team = teams.entry(name).or_insert_with(|| Held {
        kind,
        members: BTreeSet::new(),
    });
    team.members.insert(member);
}

fn add(mut commands: Commands, clients: Query<Entity, Added<Client>>) {
    for client in &clients {
        commands.entity(client).insert(Teams::default());
    }
}

fn teams(
    matches: Query<&Match>,
    people: Query<(&VisibleChunkLayer, &Username, &Player, Option<&Effects>), Without<Despawned>>,
    npcs: Query<(&EntityLayerId, &Npc), Without<Despawned>>,
    mut viewers: Query<(&mut Client, &VisibleChunkLayer, &mut Teams), Without<Despawned>>,
) {
    let mut worlds: HashMap<Entity, BTreeMap<String, Held>> = HashMap::new();
    for (layer, name, player, effects) in &people {
        let game = player.match_id.and_then(|id| matches.get(id).ok());
        let team = game.and_then(|game| team_of(game, player, effects));
        if let Some((team, kind)) = team {
            let world = worlds.entry(layer.0).or_default();
            join(world, team, kind, name.0.clone());
        }
    }
    for (layer, npc) in &npcs {
        let kind = Kind {
            prefix: String::new(),
            color: TeamColor::Gray,
            visibility: NameTagVisibility::Never,
            collision: CollisionRule::Never,
        };
        let world = worlds.entry(layer.0).or_default();
        join(world, NPC_TEAM.into(), kind, npc.profile_name());
    }
    for (mut client, layer, mut held) in &mut viewers {
        let wanted = worlds.get(&layer.0).cloned().unwrap_or_default();
        let same = held.teams.len() == wanted.len()
            && held
                .teams
                .iter()
                .zip(&wanted)
                .all(|(a, b)| a.0 == b.0 && a.1.kind == b.1.kind && a.1.members == b.1.members);
        if !same {
            sync(&mut client, &mut held.teams, wanted);
        }
    }
}

/// Hearts under names, while the viewer's match runs.
fn health(
    matches: Query<&Match>,
    people: Query<(&Username, &Player), Without<Despawned>>,
    mut viewers: Query<(&mut Client, &Player, &mut Teams), Without<Despawned>>,
) {
    for (mut client, viewer, mut held) in &mut viewers {
        let game = viewer
            .match_id
            .and_then(|id| matches.get(id).ok())
            .filter(|game| matches!(game.phase, Phase::Playing { .. }));
        let Some(game) = game else {
            if held.health.take().is_some() {
                client.write_packet(&ScoreboardObjectiveUpdateS2c {
                    objective_name: HEALTH,
                    mode: ObjectiveMode::Remove,
                });
            }
            continue;
        };
        if held.health.is_none() {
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
        let shown = held.health.get_or_insert_with(HashMap::new);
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
        (add, teams, health).chain().in_set(super::LookSet::Show),
    );
}

#[cfg(test)]
mod tests;
