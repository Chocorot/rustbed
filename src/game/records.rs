//! What happens in each match, counted while it runs, and one line about every
//! finished one in `data/matches/`. The `report` and `forget` commands read
//! those files. Nothing here leaves the computer.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender as Channel};
use std::sync::Mutex;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use valence::prelude::*;

use super::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply, Sender,
};
use super::format;
use super::matches::{EndReason, Match};
use super::player::Player;
use super::signals::*;
use super::GameSet;
use crate::server::save::{write_atomic, Saver};
use crate::server::DataDir;

/// One player's part in a match.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub entity: Option<Entity>,
    pub uuid: Uuid,
    pub name: String,
    pub team: usize,
    pub kills: u32,
    pub final_kills: u32,
    pub deaths: u32,
    pub final_deaths: u32,
    pub beds: u32,
    pub assists: u32,
    pub damage: f32,
    pub resources: u32,
    /// The result is already in the player's profile.
    pub settled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimedEvent {
    pub at_seconds: i64,
    pub team: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Uuid>,
}

/// Counts for one running match. It is on the match entity from the start.
#[derive(Component, Debug, Default)]
pub struct MatchLog {
    pub started: i64,
    pub players: Vec<Tally>,
    pub purchases: BTreeMap<String, u32>,
    pub beds: Vec<TimedEvent>,
    pub eliminations: Vec<TimedEvent>,
    /// The most players on the whole server while it ran.
    pub peak_online: usize,
    tick_nanos: u64,
    ticks: u64,
}

impl MatchLog {
    pub fn of(&self, player: Entity) -> Option<&Tally> {
        self.players.iter().find(|t| t.entity == Some(player))
    }

    pub fn of_mut(&mut self, player: Entity) -> Option<&mut Tally> {
        self.players.iter_mut().find(|t| t.entity == Some(player))
    }

    /// The best killers, final kills counting as kills.
    pub fn top_killers(&self, count: usize) -> Vec<(&Tally, u32)> {
        let mut all: Vec<_> = self
            .players
            .iter()
            .map(|t| (t, t.kills + t.final_kills))
            .filter(|(_, kills)| *kills > 0)
            .collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
        all.truncate(count);
        all
    }
}

/// The line about a finished match.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub version: u32,
    /// Seconds since 1970 at the end.
    pub time: u64,
    pub map: String,
    pub mode: String,
    pub seconds: i64,
    pub players: Vec<RecordPlayer>,
    pub winner: Option<String>,
    pub end: String,
    pub purchases: BTreeMap<String, u32>,
    pub beds: Vec<TimedEvent>,
    pub eliminations: Vec<TimedEvent>,
    pub peak_online: usize,
    pub average_tick_micros: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordPlayer {
    pub uuid: Uuid,
    pub name: String,
    pub team: String,
    pub kills: u32,
    pub final_kills: u32,
    pub deaths: u32,
    pub beds: u32,
}

/// The systems that count a tick's events.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CountSet;

#[derive(Resource, Default)]
struct TickStart(Option<Instant>);

fn tick_start(mut start: ResMut<TickStart>) {
    start.0 = Some(Instant::now());
}

fn tick_end(start: Res<TickStart>, mut logs: Query<&mut MatchLog>) {
    let Some(start) = start.0 else {
        return;
    };
    let nanos = start.elapsed().as_nanos() as u64;
    for mut log in &mut logs {
        log.tick_nanos += nanos;
        log.ticks += 1;
    }
}

fn open(
    mut commands: Commands,
    server: Res<Server>,
    mut started: EventReader<MatchStarted>,
    matches: Query<&Match>,
    players: Query<(&Player, &Username, &UniqueId)>,
) {
    for event in started.read() {
        let Ok(game) = matches.get(event.id) else {
            continue;
        };
        let tallies = game.roster.iter().filter_map(|&entity| {
            let (player, name, uuid) = players.get(entity).ok()?;
            Some(Tally {
                entity: Some(entity),
                uuid: uuid.0,
                name: name.0.clone(),
                team: player.team?,
                ..Tally::default()
            })
        });
        commands.entity(event.id).insert(MatchLog {
            started: server.current_tick(),
            players: tallies.collect(),
            ..MatchLog::default()
        });
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Happenings<'w, 's> {
    died: EventReader<'w, 's, PlayerDied>,
    hurt: EventReader<'w, 's, PlayerHurt>,
    beds: EventReader<'w, 's, BedBroken>,
    out: EventReader<'w, 's, TeamEliminated>,
    picked: EventReader<'w, 's, ItemPickedUp>,
    bought: EventReader<'w, 's, Purchased>,
    upgraded: EventReader<'w, 's, UpgradeBought>,
    rejoined: EventReader<'w, 's, PlayerRejoined>,
}

fn count(
    server: Res<Server>,
    mut events: Happenings,
    mut logs: Query<(&Match, &mut MatchLog)>,
    players: Query<&Player>,
    online: Query<(), With<Client>>,
) {
    let tick = server.current_tick();
    let here = online.iter().count();
    for (_, mut log) in &mut logs {
        if here > log.peak_online {
            log.peak_online = here;
        }
    }
    // Someone who comes back goes on where they stopped, as a new entity.
    for event in events.rejoined.read() {
        if let Ok((_, mut log)) = logs.get_mut(event.id) {
            if let Some(tally) = log.of_mut(event.old) {
                tally.entity = Some(event.player);
            }
        }
    }
    for event in events.died.read() {
        let Ok((_, mut log)) = logs.get_mut(event.id) else {
            continue;
        };
        if let Some(victim) = log.of_mut(event.victim) {
            if event.final_kill {
                victim.final_deaths += 1;
            } else {
                victim.deaths += 1;
            }
        }
        let killer = event.killer.filter(|k| *k != event.victim);
        if let Some(killer) = killer.and_then(|k| log.of_mut(k)) {
            if event.final_kill {
                killer.final_kills += 1;
            } else {
                killer.kills += 1;
            }
        }
        for &helper in &event.assists {
            if let Some(helper) = log.of_mut(helper) {
                helper.assists += 1;
            }
        }
    }
    for event in events.hurt.read() {
        let Ok((_, mut log)) = logs.get_mut(event.id) else {
            continue;
        };
        let attacker = event.attacker.filter(|a| *a != event.victim);
        // The void "takes" whatever health is left, which nobody dealt.
        if event.cause != super::combat::Cause::Void {
            if let Some(attacker) = attacker.and_then(|a| log.of_mut(a)) {
                attacker.damage += event.amount;
            }
        }
    }
    for event in events.beds.read() {
        let Ok((game, mut log)) = logs.get_mut(event.id) else {
            continue;
        };
        let by = log.of_mut(event.breaker).map(|t| {
            t.beds += 1;
            t.uuid
        });
        let at_seconds = (tick - log.started) / 20;
        log.beds.push(TimedEvent {
            at_seconds,
            team: game.base(event.team).name().into(),
            by,
        });
    }
    for event in events.out.read() {
        let Ok((game, mut log)) = logs.get_mut(event.id) else {
            continue;
        };
        let at_seconds = (tick - log.started) / 20;
        log.eliminations.push(TimedEvent {
            at_seconds,
            team: game.base(event.team).name().into(),
            by: None,
        });
    }
    for event in events.picked.read() {
        let Ok((_, mut log)) = logs.get_mut(event.id) else {
            continue;
        };
        let currency = matches!(
            event.item,
            ItemKind::IronIngot | ItemKind::GoldIngot | ItemKind::Diamond | ItemKind::Emerald
        );
        if let Some(tally) = log.of_mut(event.player).filter(|_| currency) {
            tally.resources += u32::from(event.count.max(0) as u8);
        }
    }
    let bought = events.bought.read().map(|e| (e.player, e.product));
    let upgraded = events.upgraded.read().map(|e| (e.player, e.upgrade));
    for (player, product) in bought.chain(upgraded) {
        let Some(id) = players.get(player).ok().and_then(|p| p.match_id) else {
            continue;
        };
        if let Ok((_, mut log)) = logs.get_mut(id) {
            *log.purchases.entry(product.to_owned()).or_default() += 1;
        }
    }
}

fn record_of(game: &Match, log: &MatchLog, event: &MatchEnded, now: i64) -> Record {
    let name = |team: usize| game.base(team).name().to_owned();
    Record {
        version: 1,
        time: format::now(),
        map: game.map.name.clone(),
        mode: game.mode.name().into(),
        seconds: (now - log.started) / 20,
        players: log
            .players
            .iter()
            .map(|t| RecordPlayer {
                uuid: t.uuid,
                name: t.name.clone(),
                team: name(t.team),
                kills: t.kills,
                final_kills: t.final_kills,
                deaths: t.deaths + t.final_deaths,
                beds: t.beds,
            })
            .collect(),
        winner: event.winner.map(name),
        end: match event.reason {
            EndReason::LastTeam => "last_team",
            EndReason::AllEliminated => "all_eliminated",
            EndReason::TimeUp => "time_up",
        }
        .into(),
        purchases: log.purchases.clone(),
        beds: log.beds.clone(),
        eliminations: log.eliminations.clone(),
        peak_online: log.peak_online,
        average_tick_micros: log.tick_nanos / log.ticks.max(1) / 1000,
    }
}

/// The file of the month of a time.
pub fn month_file(folder: &Path, time: u64) -> std::path::PathBuf {
    let (year, month, _) = format::date_of(time / 86_400);
    folder.join(format!("{year}-{month:02}.jsonl"))
}

fn save(
    server: Res<Server>,
    saver: Option<Res<Saver>>,
    dir: Option<Res<DataDir>>,
    stop: Option<Res<crate::server::Shutdown>>,
    mut ended: EventReader<MatchEnded>,
    logs: Query<(&Match, &MatchLog)>,
) {
    for event in ended.read() {
        // A match cut off by the server stopping is not a result.
        if stop.as_deref().is_some_and(|s| s.stopping()) {
            continue;
        }
        let (Some(saver), Some(dir), Ok((game, log))) = (&saver, &dir, logs.get(event.id)) else {
            continue;
        };
        if game.unranked {
            continue;
        }
        let record = record_of(game, log, event, server.current_tick());
        saver.append_json(month_file(&dir.matches(), record.time), &record);
    }
}

/// Every record of the last `days` days. Lines that cannot be read are skipped.
pub fn read_records(folder: &Path, days: u64, now: u64) -> Vec<Record> {
    let since = now.saturating_sub(days.saturating_mul(86_400));
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let oldest = month_file(folder, since);
    let mut files: Vec<_> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl"))
        .filter(|path| path.file_name() >= oldest.file_name())
        .collect();
    files.sort();
    let mut records = Vec::new();
    for path in files {
        let text = fs::read_to_string(path).unwrap_or_default();
        records.extend(
            text.lines()
                .filter_map(|line| serde_json::from_str::<Record>(line).ok())
                .filter(|record| record.time >= since),
        );
    }
    records
}

/// The names with the highest counts, such as "eight 4, four 2".
fn popular(counts: BTreeMap<&str, u32>, count: usize) -> String {
    let mut all: Vec<_> = counts.into_iter().collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    all.truncate(count);
    let words: Vec<_> = all.iter().map(|(name, n)| format!("{name} {n}")).collect();
    if words.is_empty() {
        "none".into()
    } else {
        words.join(", ")
    }
}

/// What `report` says.
pub fn summary(records: &[Record], days: u64) -> Vec<String> {
    if records.is_empty() {
        return vec![format!("No finished matches in the last {days} days.")];
    }
    let mut maps = BTreeMap::new();
    let mut modes = BTreeMap::new();
    let mut items = BTreeMap::new();
    // Wins and matches of each team color.
    let mut colors: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
    for record in records {
        *maps.entry(record.map.as_str()).or_default() += 1;
        *modes.entry(record.mode.as_str()).or_default() += 1;
        for (item, &n) in &record.purchases {
            *items.entry(item.as_str()).or_default() += n;
        }
        let mut teams: Vec<_> = record.players.iter().map(|p| p.team.as_str()).collect();
        teams.sort_unstable();
        teams.dedup();
        for team in teams {
            let color = colors.entry(team).or_default();
            color.1 += 1;
            color.0 += u32::from(record.winner.as_deref() == Some(team));
        }
    }
    let count = records.len() as i64;
    let length = records.iter().map(|r| r.seconds).sum::<i64>() / count;
    let peak = records.iter().map(|r| r.peak_online).max().unwrap_or(0);
    let tick = records.iter().map(|r| r.average_tick_micros).sum::<u64>() / count as u64;
    let rates: Vec<_> = colors
        .iter()
        .map(|(team, (won, played))| format!("{team} {}%", won * 100 / played.max(&1)))
        .collect();
    vec![
        format!("Last {days} days: {count} matches."),
        format!("Average length: {}.", format::clock(length * 20)),
        format!("Peak players online: {peak}."),
        format!("Maps: {}.", popular(maps, 5)),
        format!("Modes: {}.", popular(modes, 5)),
        format!("Items bought: {}.", popular(items, 8)),
        format!("Win rate by team: {}.", rates.join(", ")),
        format!("Average tick: {}.{:02} ms.", tick / 1000, tick % 1000 / 10),
    ]
}

/// Takes a player out of the match files: the name becomes "forgotten" and the
/// ID nil. Returns the IDs that the name had.
pub fn scrub(folder: &Path, name: &str, known: Option<Uuid>) -> std::io::Result<Vec<Uuid>> {
    let mut ids: Vec<Uuid> = known.into_iter().collect();
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(ids),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "jsonl") {
            continue;
        }
        let text = fs::read_to_string(&path)?;
        let mut changed = false;
        let mut out = String::new();
        for line in text.lines() {
            match serde_json::from_str::<Record>(line) {
                Ok(mut record) => {
                    let mut gone = Vec::new();
                    for player in &mut record.players {
                        let same = player.name.eq_ignore_ascii_case(name)
                            || (!player.uuid.is_nil() && Some(player.uuid) == known);
                        if same {
                            gone.push(player.uuid);
                            player.name = "forgotten".into();
                            player.uuid = Uuid::nil();
                        }
                    }
                    if gone.is_empty() {
                        out.push_str(line);
                    } else {
                        changed = true;
                        for event in record.beds.iter_mut().chain(&mut record.eliminations) {
                            if event.by.is_some_and(|by| gone.contains(&by)) {
                                event.by = None;
                            }
                        }
                        ids.extend(gone);
                        out.push_str(&serde_json::to_string(&record)?);
                    }
                }
                Err(_) => out.push_str(line),
            }
            out.push('\n');
        }
        if changed {
            write_atomic(&path, out.as_bytes())?;
        }
    }
    ids.sort();
    ids.dedup();
    ids.retain(|id| !id.is_nil());
    Ok(ids)
}

/// Lines that a report has ready for whoever asked.
#[derive(Resource)]
struct Reports {
    send: Channel<(Sender, Vec<String>)>,
    receive: Mutex<Receiver<(Sender, Vec<String>)>>,
}

impl Default for Reports {
    fn default() -> Self {
        let (send, receive) = mpsc::channel();
        Self {
            send,
            receive: Mutex::new(receive),
        }
    }
}

/// Reading months of records takes a while, so it happens off the tick.
fn report(
    mut invoked: EventReader<CommandInvoked>,
    dir: Option<Res<DataDir>>,
    saver: Option<Res<Saver>>,
    reports: Res<Reports>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|c| c.name == "report") {
        let days = match command.args.first() {
            None => 30,
            Some(word) => match word.parse::<u64>() {
                Ok(days) if days > 0 => days,
                _ => {
                    replies.send(Reply::new(command.sender, "Use report [days]."));
                    continue;
                }
            },
        };
        let Some(dir) = &dir else {
            replies.send(Reply::new(command.sender, "No data folder."));
            continue;
        };
        let (folder, saver) = (dir.matches(), saver.as_deref().cloned());
        let (send, to) = (reports.send.clone(), command.sender);
        std::thread::spawn(move || {
            if let Some(saver) = saver {
                saver.flush();
            }
            let records = read_records(&folder, days, format::now());
            let _ = send.send((to, summary(&records, days)));
        });
    }
    if let Ok(receive) = reports.receive.lock() {
        for (to, lines) in receive.try_iter() {
            replies.send_batch(lines.into_iter().map(|line| Reply::new(to, line)));
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<TickStart>()
        .init_resource::<Reports>()
        .add_command(CommandSpec {
            name: "report",
            usage: "/report [days]",
            permission: Permission::Admin,
            args: Args::Choices(vec!["7", "30", "365"]),
        })
        .add_systems(First, tick_start)
        .add_systems(Last, tick_end)
        .add_systems(Update, report.in_set(GameSet::Act))
        .add_systems(
            Update,
            (open, count, save)
                .chain()
                .in_set(CountSet)
                .in_set(super::LookSet::Count),
        );
}

#[cfg(test)]
mod tests;
