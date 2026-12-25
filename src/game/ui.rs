//! The sidebar and the line above the hotbar.

use std::collections::HashSet;

use valence::prelude::bevy_ecs::query::QueryData;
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
use super::format;
use super::matches::{Match, Phase};
use super::player::{Life, Player};
use super::records::MatchLog;
use super::stats::{self, Profile};
use crate::config::Gameplay;

pub const OBJECTIVE: &str = "sidebar";
/// The most lines that clients show.
pub const MAX_LINES: usize = 15;
/// The longest line that 1.8 takes.
pub const MAX_LINE: usize = 40;

/// The lines of the sidebar that a client has, from the top.
#[derive(Component, Default)]
pub struct Sidebar {
    shown: Vec<String>,
}

/// Makes lines that a client can hold: at most fifteen, each short enough and
/// unlike the others, because a line is known by its text.
fn fit(lines: Vec<String>) -> Vec<String> {
    let mut used = HashSet::new();
    let mut spacer = 0;
    lines
        .into_iter()
        .take(MAX_LINES)
        .map(|line| {
            let mut line: String = line.chars().take(MAX_LINE).collect();
            if line.ends_with('§') {
                line.pop();
            }
            while line.is_empty() || !used.insert(line.clone()) {
                // A color code shows nothing but tells two lines apart.
                let code = char::from_digit(spacer % 16, 16).unwrap_or('0');
                spacer += 1;
                if line.chars().count() > MAX_LINE - 2 {
                    line = line.chars().take(MAX_LINE - 2).collect();
                }
                line.push('§');
                line.push(code);
            }
            line
        })
        .collect()
}

/// The score of each line: the top one is the highest.
fn scores(lines: &[String]) -> impl Iterator<Item = (&str, i32)> {
    let count = lines.len() as i32;
    lines
        .iter()
        .enumerate()
        .map(move |(index, line)| (line.as_str(), count - index as i32))
}

impl Sidebar {
    #[cfg(test)]
    pub fn lines(&self) -> &[String] {
        &self.shown
    }

    /// Shows these lines from the top, sending only what changed. New lines go
    /// out before old ones leave, so nothing blinks.
    pub fn show(&mut self, client: &mut Client, lines: Vec<String>) {
        let lines = fit(lines);
        if lines == self.shown {
            return;
        }
        if self.shown.is_empty() {
            client.write_packet(&ScoreboardObjectiveUpdateS2c {
                objective_name: OBJECTIVE,
                mode: ObjectiveMode::Create {
                    objective_display_name: "§e§lBED WARS".into_cow_text(),
                    render_type: ObjectiveRenderType::Integer,
                },
            });
            client.write_packet(&ScoreboardDisplayS2c {
                position: ScoreboardPosition::Sidebar,
                score_name: OBJECTIVE,
            });
        }
        for (line, score) in scores(&lines) {
            if scores(&self.shown).any(|old| old == (line, score)) {
                continue;
            }
            client.write_packet(&ScoreboardPlayerUpdateS2c {
                entity_name: line,
                action: ScoreboardPlayerUpdateAction::Update {
                    objective_name: OBJECTIVE,
                    objective_score: VarInt(score),
                },
            });
        }
        for old in self.shown.iter().filter(|old| !lines.contains(old)) {
            client.write_packet(&ScoreboardPlayerUpdateS2c {
                entity_name: old,
                action: ScoreboardPlayerUpdateAction::Remove {
                    objective_name: OBJECTIVE,
                },
            });
        }
        self.shown = lines;
    }
}

/// How much a message above the hotbar matters. A lower one does not replace a
/// higher one that is still showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    /// Something was picked up.
    Pickup,
    /// Blocks left while building.
    Blocks,
    /// Where the tracked enemy is.
    Tracker,
    /// What an arrow hit.
    Target,
    #[allow(dead_code)] // For warnings from other features.
    Alert,
}

/// Ask for a line above the hotbar.
#[derive(Event, Clone, Debug)]
pub struct ShowActionBar {
    pub player: Entity,
    pub priority: Priority,
    pub text: String,
    /// How long nothing lesser may replace it.
    pub ticks: i64,
}

#[derive(Component, Default)]
struct ActionBar {
    priority: Option<Priority>,
    until: i64,
}

fn action_bars(
    server: Res<Server>,
    mut wanted: EventReader<ShowActionBar>,
    mut players: Query<(&mut Client, &mut ActionBar), Without<Despawned>>,
) {
    let tick = server.current_tick();
    for event in wanted.read() {
        let Ok((mut client, mut bar)) = players.get_mut(event.player) else {
            continue;
        };
        if tick < bar.until && bar.priority.is_some_and(|p| p > event.priority) {
            continue;
        }
        bar.priority = Some(event.priority);
        bar.until = tick + event.ticks;
        client.send_action_bar_message(event.text.clone());
    }
}

/// "12/25/26  m12", as Hypixel heads its sidebar.
fn heading(server_id: Option<u32>) -> String {
    let (year, month, day) = format::date_of(format::today());
    let id = server_id.map_or_else(|| "L".to_owned(), |id| format!("m{id}"));
    format!("§7{month:02}/{day:02}/{:02}  §8{id}", year % 100)
}

const FOOTER: &str = "§erustbed";

fn lobby_lines(profile: Option<&Profile>, online: usize) -> Vec<String> {
    let empty = Profile::default();
    let profile = profile.unwrap_or(&empty);
    let (level, into) = stats::level(profile.xp);
    let total = &profile.total;
    vec![
        heading(None),
        String::new(),
        format!("Level: §7{level}✫"),
        format!("Progress: §b{into}§7/§a{}", stats::level_cost(level)),
        String::new(),
        format!("Wins: §a{}", total.wins),
        format!("Win Streak: §a{}", total.streak),
        format!("Kills: §a{}", total.kills),
        format!("Final Kills: §a{}", total.final_kills),
        format!("Beds Broken: §a{}", total.beds),
        String::new(),
        format!("Online: §a{online}"),
        String::new(),
        FOOTER.into(),
    ]
}

fn waiting_lines(game: &Match, id: u32, tick: i64) -> Vec<String> {
    let status = match game.phase {
        Phase::Countdown(timer) => format!("Starting in §a{}s", timer.seconds_left(tick)),
        _ => "Waiting...".into(),
    };
    vec![
        heading(Some(id)),
        String::new(),
        format!("Map: §a{}", game.map.name),
        format!("Players: §a{}/{}", game.roster.len(), game.mode.capacity()),
        String::new(),
        status,
        String::new(),
        format!("Mode: §a{}", game.mode.name()),
        String::new(),
        FOOTER.into(),
    ]
}

/// The state of each team: its bed, or how many are left, or out.
fn team_lines(game: &Match, alive: &[usize], own: Option<usize>) -> Vec<String> {
    game.map
        .bases
        .iter()
        .map(|base| {
            let team = &game.teams[base.index];
            let state = if team.eliminated {
                "§c✘".to_owned()
            } else if team.bed {
                "§a✔".to_owned()
            } else {
                format!("§a{}", alive[base.index])
            };
            let code = format::code(base.color);
            let you = if own == Some(base.index) {
                " §7YOU"
            } else {
                ""
            };
            format!(
                "§{code}{} §r{}: {state}{you}",
                &base.name()[..1],
                base.name()
            )
        })
        .collect()
}

/// The sidebar of a running match, for one player in it.
fn match_lines(
    game: &Match,
    id: u32,
    alive: &[usize],
    player: &Player,
    tally: (u32, u32, u32),
    next: Option<(&str, i64)>,
) -> Vec<String> {
    let mut lines = vec![heading(Some(id)), String::new()];
    if let Some((event, left)) = next {
        lines.push(format!("{event} in §a{}", format::clock(left)));
        lines.push(String::new());
    }
    let watching = player.life == Life::Eliminated;
    let own = player.team.filter(|_| !watching);
    lines.extend(team_lines(game, alive, own));
    lines.push(String::new());
    let (kills, finals, beds) = tally;
    // Eight teams leave room for one line only.
    if game.teams.len() > 4 {
        lines.push(format!("K: §a{kills} §rFinal: §a{finals} §rBeds: §a{beds}"));
        lines.push(FOOTER.into());
    } else {
        lines.push(format!("Kills: §a{kills}"));
        lines.push(format!("Final Kills: §a{finals}"));
        lines.push(format!("Beds Broken: §a{beds}"));
        lines.push(String::new());
        lines.push(if watching {
            "§7Spectating".into()
        } else {
            FOOTER.into()
        });
    }
    lines
}

fn results_lines(game: &Match, id: u32, tally: (u32, u32, u32)) -> Vec<String> {
    let alive = game.teams.iter().position(|team| !team.eliminated);
    let remaining = game.teams.iter().filter(|team| !team.eliminated).count();
    let winner = match alive.filter(|_| remaining == 1) {
        Some(team) => format!("Winner: {}", format::team(game.base(team).color)),
        None => "§eDraw".into(),
    };
    let (kills, finals, beds) = tally;
    vec![
        heading(Some(id)),
        String::new(),
        "§6§lGAME OVER".into(),
        winner,
        String::new(),
        format!("Kills: §a{kills}"),
        format!("Final Kills: §a{finals}"),
        format!("Beds Broken: §a{beds}"),
        String::new(),
        FOOTER.into(),
    ]
}

fn add_screens(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for entity in &players {
        commands
            .entity(entity)
            .insert((Sidebar::default(), ActionBar::default()));
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
struct Screen {
    entity: Entity,
    client: &'static mut Client,
    player: &'static Player,
    profile: Option<&'static Profile>,
    sidebar: &'static mut Sidebar,
}

fn sidebar(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<(&Match, Option<&MatchLog>), Without<Despawned>>,
    everyone: Query<&Player, Without<Despawned>>,
    mut players: Query<Screen, Without<Despawned>>,
) {
    let tick = server.current_tick();
    let online = everyone.iter().count();
    for mut screen in &mut players {
        let found = screen
            .player
            .match_id
            .and_then(|id| Some((id.index(), matches.get(id).ok()?)));
        let lines = match found {
            None => lobby_lines(screen.profile, online),
            Some((id, (game, log))) => {
                let tally = log
                    .and_then(|log| log.of(screen.entity))
                    .map_or((0, 0, 0), |t| (t.kills, t.final_kills, t.beds));
                match game.phase {
                    Phase::Waiting | Phase::Countdown(_) => waiting_lines(game, id, tick),
                    Phase::Playing { started } => {
                        let mut alive = vec![0; game.teams.len()];
                        for player in everyone.iter_many(&game.roster) {
                            let team = player.team.filter(|_| player.life != Life::Eliminated);
                            if let Some(team) = team {
                                alive[team] += 1;
                            }
                        }
                        let next = events::next(&gameplay, tick - started)
                            .map(|(step, left)| (events::label(step), left));
                        match_lines(game, id, &alive, screen.player, tally, next)
                    }
                    Phase::Results(_) | Phase::Closing(_) => results_lines(game, id, tally),
                }
            }
        };
        screen.sidebar.show(&mut screen.client, lines);
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<ShowActionBar>().add_systems(
        Update,
        (add_screens, sidebar, action_bars)
            .chain()
            .in_set(super::LookSet::Show),
    );
}

#[cfg(test)]
mod tests;
