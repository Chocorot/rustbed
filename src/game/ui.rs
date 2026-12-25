//! What is on the screen besides the world: the sidebar and short messages.

use std::borrow::Cow;

use valence::prelude::*;
use valence::protocol::packets::play::scoreboard_display_s2c::ScoreboardPosition;
use valence::protocol::packets::play::scoreboard_objective_update_s2c::{
    ObjectiveMode, ObjectiveRenderType,
};
use valence::protocol::packets::play::scoreboard_player_update_s2c::ScoreboardPlayerUpdateAction;
use valence::protocol::packets::play::{
    ScoreboardDisplayS2c, ScoreboardObjectiveUpdateS2c, ScoreboardPlayerUpdateS2c,
};
use valence::protocol::{VarInt, WritePacket};

use super::events;
use super::matches::{Match, Phase};
use super::player::{Life, Player};
use super::GameSet;
use crate::config::{Gameplay, TimelineStep};

const OBJECTIVE: &str = "rustbed";

/// The line above the hotbar.
pub fn action_bar(client: &mut Client, text: impl Into<String>) {
    client.send_action_bar_message(text.into());
}

/// The lines of the sidebar that a client has.
#[derive(Component, Default)]
pub struct Sidebar(Vec<String>);

impl Sidebar {
    /// Shows these lines from the top, sending only what changed.
    pub fn show(&mut self, client: &mut Client, lines: Vec<String>) {
        if self.0.is_empty() {
            client.write_packet(&ScoreboardObjectiveUpdateS2c {
                objective_name: OBJECTIVE,
                mode: ObjectiveMode::Create {
                    objective_display_name: Cow::Owned("BED WARS".into_text()),
                    render_type: ObjectiveRenderType::Integer,
                },
            });
            client.write_packet(&ScoreboardDisplayS2c {
                position: ScoreboardPosition::Sidebar,
                score_name: OBJECTIVE,
            });
        }
        for (index, line) in lines.iter().enumerate() {
            if let Some(old) = self.0.get(index) {
                if old == line {
                    continue;
                }
                client.write_packet(&ScoreboardPlayerUpdateS2c {
                    entity_name: old,
                    action: ScoreboardPlayerUpdateAction::Remove {
                        objective_name: OBJECTIVE,
                    },
                });
            }
            client.write_packet(&ScoreboardPlayerUpdateS2c {
                entity_name: line,
                action: ScoreboardPlayerUpdateAction::Update {
                    objective_name: OBJECTIVE,
                    objective_score: VarInt((lines.len() - index) as i32),
                },
            });
        }
        self.0 = lines;
    }

    pub fn clear(&mut self, client: &mut Client) {
        if !self.0.is_empty() {
            client.write_packet(&ScoreboardObjectiveUpdateS2c {
                objective_name: OBJECTIVE,
                mode: ObjectiveMode::Remove,
            });
            self.0.clear();
        }
    }
}

fn lines(game: &Match, gameplay: &Gameplay, elapsed: i64) -> Vec<String> {
    let left = events::until(gameplay, TimelineStep::TimeUp, elapsed).unwrap_or(0);
    let seconds = (left + 19) / 20;
    let mut lines = vec![format!(
        "{} | {:02}:{:02}",
        game.mode.name(),
        seconds / 60,
        seconds % 60
    )];
    lines.extend(game.map.bases.iter().map(|base| {
        let team = &game.teams[base.index];
        let state = if team.eliminated {
            "Out"
        } else if team.bed {
            "Bed intact"
        } else {
            "Bed gone"
        };
        format!("{}: {state}", base.name())
    }));
    lines
}

fn add_sidebar(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for entity in &players {
        commands.entity(entity).insert(Sidebar::default());
    }
}

fn sidebar(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    mut players: Query<(&mut Client, &Player, &mut Sidebar), Without<Despawned>>,
) {
    for (mut client, player, mut sidebar) in &mut players {
        let game = player.match_id.and_then(|id| matches.get(id).ok());
        match game.map(|game| (game, game.phase)) {
            Some((game, Phase::Playing { started })) => {
                let elapsed = server.current_tick() - started;
                sidebar.show(&mut client, lines(game, &gameplay, elapsed));
            }
            // The last state stays while the results are up.
            Some(_) => {}
            None => sidebar.clear(&mut client),
        }
    }
}

fn respawn_countdown(server: Res<Server>, mut players: Query<(&mut Client, &Player)>) {
    let tick = server.current_tick();
    for (mut client, player) in &mut players {
        if let Life::Respawning(timer) = player.life {
            if tick % 20 == 0 && !timer.done(tick) {
                let text = format!("Respawning in {}s", timer.seconds_left(tick));
                action_bar(&mut client, text);
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (add_sidebar, sidebar, respawn_countdown)
            .chain()
            .in_set(GameSet::Present),
    );
}
