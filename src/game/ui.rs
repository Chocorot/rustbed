//! The sidebar and the line above the hotbar.

use std::collections::HashSet;
use std::fmt::Display;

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
use super::stats::Profile;
use crate::config::{Gameplay, Rewards, Say, Texts, TimelineStep, Values};

pub const OBJECTIVE: &str = "sidebar";
/// The most lines that clients show.
pub const MAX_LINES: usize = 15;
/// The longest line that 1.8 takes.
pub const MAX_LINE: usize = 40;

/// The lines of the sidebar that a client has, from the top.
#[derive(Component, Default)]
pub struct Sidebar {
    title: String,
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
    pub fn show(&mut self, client: &mut Client, title: &str, lines: Vec<String>) {
        let lines = fit(lines);
        if lines == self.shown && title == self.title {
            return;
        }
        // Without lines clients show nothing, so it only goes with a new title.
        if title != self.title {
            if !self.title.is_empty() {
                client.write_packet(&ScoreboardObjectiveUpdateS2c {
                    objective_name: OBJECTIVE,
                    mode: ObjectiveMode::Remove,
                });
                self.shown.clear();
            }
            self.title = title.to_owned();
            client.write_packet(&ScoreboardObjectiveUpdateS2c {
                objective_name: OBJECTIVE,
                mode: ObjectiveMode::Create {
                    objective_display_name: title.to_owned().into_cow_text(),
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
    /// Where the tracked enemy is.
    Tracker,
    /// What an arrow hit.
    Target,
    /// Why something did not work.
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
    for event in wanted.read().filter(|event| !event.text.is_empty()) {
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

/// The date of today as "12/25/26".
fn date() -> String {
    let (year, month, day) = format::date_of(format::today());
    format!("{month:02}/{day:02}/{:02}", year % 100)
}

/// A sidebar as the host wrote it, with values that `value` gives.
fn screen(texts: &Texts, say: Say, values: Values) -> Vec<String> {
    let lines = texts.templates(say).iter();
    lines.map(|line| Texts::fill(line, values)).collect()
}

/// What every sidebar can show. A lobby is "L", a match "m12".
struct Common {
    date: String,
    server: String,
    player: String,
}

impl Common {
    fn new(match_id: Option<u32>, player: &str) -> Self {
        Self {
            date: date(),
            server: match_id.map_or_else(|| "L".to_owned(), |id| format!("m{id}")),
            player: player.to_owned(),
        }
    }

    fn values(&self) -> [(&str, &dyn Display); 3] {
        [
            ("date", &self.date),
            ("server", &self.server),
            ("player", &self.player),
        ]
    }
}

fn lobby_lines(
    texts: &Texts,
    rewards: &Rewards,
    common: &Common,
    profile: Option<&Profile>,
    online: usize,
) -> Vec<String> {
    let empty = Profile::default();
    let profile = profile.unwrap_or(&empty);
    let (level, into) = rewards.level(profile.xp);
    let total = &profile.total;
    let values: Values = &[
        ("level", &level),
        ("xp", &into),
        ("xp_needed", &rewards.level_cost(level)),
        ("wins", &total.wins),
        ("streak", &total.streak),
        ("kills", &total.kills),
        ("final_kills", &total.final_kills),
        ("beds", &total.beds),
        ("online", &online),
    ];
    screen(texts, Say::SideLobby, &[&common.values(), values].concat())
}

fn waiting_lines(texts: &Texts, common: &Common, game: &Match, tick: i64) -> Vec<String> {
    let status = match game.phase {
        Phase::Countdown(timer) => {
            let seconds = timer.seconds_left(tick);
            texts.say(Say::SideStatusStarting, &[("seconds", &seconds)])
        }
        _ => texts.say(Say::SideStatusWaiting, &[]),
    };
    let values: Values = &[
        ("map", &game.map.title),
        ("mode", &game.mode.name()),
        ("players", &game.roster.len()),
        ("capacity", &game.mode.capacity()),
        ("status", &status),
    ];
    screen(
        texts,
        Say::SideWaiting,
        &[&common.values(), values].concat(),
    )
}

/// The state of each team: its bed, or how many are left, or out.
fn team_lines(texts: &Texts, game: &Match, alive: &[usize], own: Option<usize>) -> Vec<String> {
    let line = |base: &crate::map::Base| {
        let team = &game.teams[base.index];
        let state = if team.eliminated {
            texts.say(Say::SideTeamOut, &[])
        } else if team.bed {
            texts.say(Say::SideTeamBed, &[])
        } else {
            texts.say(Say::SideTeamAlive, &[("players", &alive[base.index])])
        };
        let you = if own == Some(base.index) {
            texts.say(Say::SideYou, &[])
        } else {
            String::new()
        };
        let values: Values = &[
            ("color", &format::color(base.color)),
            ("letter", &&base.name()[..1]),
            ("team", &base.name()),
            ("state", &state),
            ("you", &you),
        ];
        texts.say(Say::SideTeam, values)
    };
    game.map.bases.iter().map(line).collect()
}

/// The kills, final kills and beds of a player in a match.
type Score = (u32, u32, u32);

/// The sidebar of a running match, for one player in it.
fn match_lines(
    texts: &Texts,
    common: &Common,
    game: &Match,
    alive: &[usize],
    player: &Player,
    (kills, finals, beds): Score,
    next: Option<(TimelineStep, i64)>,
) -> Vec<String> {
    let watching = player.life == Life::Eliminated;
    let own = player.team.filter(|_| !watching);
    let event = next.map_or_else(String::new, |(step, _)| texts.say(events::label(step), &[]));
    let time = next.map_or_else(String::new, |(_, left)| format::clock(left));
    let footer = if watching {
        Say::SideSpectating
    } else {
        Say::SideFooter
    };
    let values: Values = &[
        ("map", &game.map.title),
        ("mode", &game.mode.name()),
        ("kills", &kills),
        ("final_kills", &finals),
        ("beds", &beds),
        ("event", &event),
        ("time", &time),
        ("footer", &texts.say(footer, &[])),
        ("teams", &""),
    ];
    let values = [&common.values(), values].concat();
    // Eight teams leave less room.
    let say = if game.teams.len() > 4 {
        Say::SideMatchMany
    } else {
        Say::SideMatch
    };
    let mut lines = Vec::new();
    let mut skipped = false;
    for line in texts.templates(say) {
        let after = std::mem::take(&mut skipped);
        if line.uses(&["teams"]) {
            lines.extend(team_lines(texts, game, alive, own));
        } else if next.is_none() && line.uses(&["event", "time"]) {
            skipped = true;
        } else if !(after && line.source().is_empty()) {
            lines.push(Texts::fill(line, &values));
        }
    }
    lines
}

fn results_lines(
    texts: &Texts,
    common: &Common,
    game: &Match,
    (kills, finals, beds): Score,
) -> Vec<String> {
    let alive = game.teams.iter().position(|team| !team.eliminated);
    let remaining = game.teams.iter().filter(|team| !team.eliminated).count();
    let winner = match alive.filter(|_| remaining == 1) {
        Some(team) => {
            let team = format::team(game.base(team).color);
            texts.say(Say::SideWinner, &[("team", &team)])
        }
        None => texts.say(Say::SideDraw, &[]),
    };
    let values: Values = &[
        ("map", &game.map.title),
        ("mode", &game.mode.name()),
        ("kills", &kills),
        ("final_kills", &finals),
        ("beds", &beds),
        ("winner", &winner),
    ];
    screen(
        texts,
        Say::SideResults,
        &[&common.values(), values].concat(),
    )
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
    name: &'static Username,
    player: &'static Player,
    profile: Option<&'static Profile>,
    sidebar: &'static mut Sidebar,
}

fn sidebar(
    server: Res<Server>,
    texts: Res<Texts>,
    rewards: Res<Rewards>,
    gameplay: Res<Gameplay>,
    matches: Query<(&Match, Option<&MatchLog>), Without<Despawned>>,
    everyone: Query<&Player, Without<Despawned>>,
    mut players: Query<Screen, Without<Despawned>>,
) {
    let tick = server.current_tick();
    let online = everyone.iter().count();
    let title = texts.say(Say::SideTitle, &[]);
    for mut screen in &mut players {
        let found = screen
            .player
            .match_id
            .and_then(|id| Some((id.index(), matches.get(id).ok()?)));
        let common = Common::new(found.as_ref().map(|(id, _)| *id), &screen.name.0);
        let lines = match found {
            None => lobby_lines(&texts, &rewards, &common, screen.profile, online),
            Some((_, (game, log))) => {
                let tally = log
                    .and_then(|log| log.of(screen.entity))
                    .map_or((0, 0, 0), |t| (t.kills, t.final_kills, t.beds));
                match game.phase {
                    Phase::Waiting | Phase::Countdown(_) => {
                        waiting_lines(&texts, &common, game, tick)
                    }
                    Phase::Playing { started } => {
                        let mut alive = vec![0; game.teams.len()];
                        for player in everyone.iter_many(&game.roster) {
                            let team = player.team.filter(|_| player.life != Life::Eliminated);
                            if let Some(team) = team {
                                alive[team] += 1;
                            }
                        }
                        let next = events::next(&gameplay, tick - started);
                        let player = screen.player;
                        match_lines(&texts, &common, game, &alive, player, tally, next)
                    }
                    Phase::Results(_) | Phase::Closing(_) => {
                        results_lines(&texts, &common, game, tally)
                    }
                }
            }
        };
        screen.sidebar.show(&mut screen.client, &title, lines);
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
