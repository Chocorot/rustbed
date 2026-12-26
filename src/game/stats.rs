//! What is kept about each player from match to match: counts, level, titles
//! and daily challenges, in `data/players/<uuid>.json`. Files are read and
//! written off the tick.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender as Channel};
use std::sync::Mutex;

use serde::{Deserialize, Deserializer, Serialize};
use valence::inventory::{ClickSlotEvent, InventoryKind, OpenInventory};
use valence::nbt::{compound, List};
use valence::prelude::*;

use super::commands::{
    Args, CommandAppExt, CommandInvoked, CommandRegistry, CommandSpec, Permission, Reply,
};
use super::format;
use super::matches::{Match, MatchId};
use super::player::Player;
use super::records::{MatchLog, Tally};
use super::signals::*;
use super::GameSet;
use crate::arena::Mode;
use crate::config::{Challenge, Count, Rewards, Say, Texts, Title, Values, MOST_MODES};
use crate::server::save::{load_json, Saver};
use crate::server::{DataDir, Shutdown};

/// The layout of a profile file. A newer one is read but never written over.
const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counters {
    pub games: u32,
    pub wins: u32,
    pub losses: u32,
    pub streak: u32,
    pub best_streak: u32,
    pub kills: u32,
    pub deaths: u32,
    pub final_kills: u32,
    pub final_deaths: u32,
    pub beds: u32,
    pub assists: u32,
    pub damage: u64,
    pub resources: u64,
    pub seconds: u64,
}

impl Counters {
    fn add(&mut self, tally: &Tally, result: Outcome, seconds: u64) {
        self.games += 1;
        match result {
            Outcome::Win => {
                self.wins += 1;
                self.streak += 1;
                self.best_streak = self.best_streak.max(self.streak);
            }
            Outcome::Loss => {
                self.losses += 1;
                self.streak = 0;
            }
            Outcome::Draw => {}
        }
        self.kills += tally.kills;
        self.deaths += tally.deaths;
        self.final_kills += tally.final_kills;
        self.final_deaths += tally.final_deaths;
        self.beds += tally.beds;
        self.assists += tally.assists;
        self.damage += tally.damage.max(0.0).round() as u64;
        self.resources += u64::from(tally.resources);
        self.seconds += seconds;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Win,
    Loss,
    Draw,
}

/// How far a player is with the challenges of a day, by their ids.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedDaily")]
pub struct Daily {
    pub day: u64,
    pub counts: BTreeMap<String, u32>,
}

/// As it may be in a file: first there were three challenges, which had no ids.
#[derive(Default, Deserialize)]
#[serde(default)]
struct SavedDaily {
    day: u64,
    counts: BTreeMap<String, u32>,
    progress: [u32; 3],
}

impl From<SavedDaily> for Daily {
    fn from(saved: SavedDaily) -> Self {
        let mut counts = saved.counts;
        for (id, count) in ["win", "kills", "beds"].into_iter().zip(saved.progress) {
            if count > 0 {
                counts.entry(id.to_owned()).or_insert(count);
            }
        }
        Self {
            day: saved.day,
            counts,
        }
    }
}

/// Files had the names of the included modes before modes had ids.
fn by_id<'de, D: Deserializer<'de>>(file: D) -> Result<BTreeMap<String, Counters>, D::Error> {
    let mut modes = BTreeMap::deserialize(file)?;
    for mode in [Mode::Solo, Mode::Doubles, Mode::Threes, Mode::Fours] {
        if let Some(counts) = modes.remove(mode.name()) {
            modes.entry(mode.short().to_owned()).or_insert(counts);
        }
    }
    Ok(modes)
}

/// A player's lasting record.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub version: u32,
    pub name: String,
    #[serde(flatten)]
    pub total: Counters,
    /// The same counts for each mode, by its id.
    #[serde(deserialize_with = "by_id")]
    pub modes: BTreeMap<String, Counters>,
    pub xp: u64,
    /// The day of the last first win of a day.
    pub first_win_day: u64,
    /// The chosen title, by its id.
    pub title: Option<String>,
    pub daily: Daily,
    /// The shop's quick buy slots, by product.
    pub quick_buy: Vec<Option<String>>,
    /// Marked in the map menu, by the name of their folder.
    pub favorite_maps: Vec<String>,
    /// How many matches were played on each map.
    pub maps_played: BTreeMap<String, u32>,
    /// The last choice for a match against bots.
    pub bots: BotChoice,
}

/// What a player last played against.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotChoice {
    /// The name of a level. Empty for some of each.
    pub level: String,
    pub count: usize,
    /// The name of a map, or none for any.
    pub map: Option<String>,
}

impl Default for BotChoice {
    fn default() -> Self {
        Self {
            level: "Noob".into(),
            count: 1,
            map: None,
        }
    }
}

impl Profile {
    /// How much a player has of something, over all matches.
    fn count(&self, count: Count, rewards: &Rewards) -> u32 {
        let total = &self.total;
        match count {
            Count::Games => total.games,
            Count::Wins => total.wins,
            Count::Kills => total.kills,
            Count::FinalKills => total.final_kills,
            Count::AllKills => total.kills.saturating_add(total.final_kills),
            Count::Beds => total.beds,
            Count::Assists => total.assists,
            Count::Streak => total.best_streak,
            Count::Level => rewards.level(self.xp).0,
        }
    }

    fn has(&self, title: &Title, rewards: &Rewards) -> bool {
        let mut needs = title.needs.iter();
        needs.all(|&(count, goal)| self.count(count, rewards) >= goal)
    }

    pub fn unlocked<'a>(&'a self, rewards: &'a Rewards) -> impl Iterator<Item = &'a Title> + 'a {
        rewards.titles.iter().filter(|t| self.has(t, rewards))
    }

    /// The chosen title, if it is still unlocked.
    pub fn title<'a>(&self, rewards: &'a Rewards) -> Option<&'a Title> {
        let id = self.title.as_deref()?;
        let title = rewards.titles.iter().find(|title| title.id == id)?;
        self.has(title, rewards).then_some(title)
    }

    /// "[5✫] ", then the title, as they go before a name.
    pub fn prefix(&self, texts: &Texts, rewards: &Rewards) -> String {
        let (level, _) = rewards.level(self.xp);
        let title = self
            .title(rewards)
            .map_or_else(String::new, |title| format!("{}§r ", title.shown));
        texts.say(Say::NamePrefix, &[("level", &level), ("title", &title)])
    }

    fn played(&mut self, map: &str) {
        *self.maps_played.entry(map.to_owned()).or_insert(0) += 1;
    }

    /// Adds one finished match and returns what to tell the player.
    pub fn settle<'a>(
        &mut self,
        rewards: &'a Rewards,
        mode: &str,
        tally: &Tally,
        result: Outcome,
        seconds: u64,
        day: u64,
    ) -> Vec<News<'a>> {
        let before_level = rewards.level(self.xp).0;
        let had = |mine: &Self| -> Vec<_> {
            let titles = rewards.titles.iter();
            titles.map(|title| mine.has(title, rewards)).collect()
        };
        let before = had(self);
        self.total.add(tally, result, seconds);
        let counts = self.modes.entry(mode.to_owned()).or_default();
        counts.add(tally, result, seconds);

        let won = result == Outcome::Win;
        let each = &rewards.xp;
        let mut xp = seconds * each.minute / 60
            + u64::from(tally.kills) * each.kill
            + u64::from(tally.final_kills) * each.final_kill
            + u64::from(tally.beds) * each.bed
            + if won { each.win } else { 0 };
        let mut news = Vec::new();
        if won && self.first_win_day != day {
            self.first_win_day = day;
            xp += each.first_win;
            if each.first_win > 0 {
                news.push(News::FirstWin(each.first_win));
            }
        }
        if self.daily.day != day {
            self.daily = Daily {
                day,
                ..Daily::default()
            };
        }
        for challenge in &rewards.challenges {
            let gained = match challenge.count {
                Count::Games => 1,
                Count::Wins => u32::from(won),
                Count::Kills => tally.kills,
                Count::FinalKills => tally.final_kills,
                Count::AllKills => tally.kills + tally.final_kills,
                Count::Beds => tally.beds,
                Count::Assists => tally.assists,
                Count::Streak | Count::Level => 0,
            };
            let progress = self.daily.counts.entry(challenge.id.clone()).or_default();
            let was = *progress;
            *progress = was.saturating_add(gained).min(challenge.goal);
            if was < challenge.goal && *progress == challenge.goal {
                xp += challenge.xp;
                news.push(News::Challenge(challenge));
            }
        }
        self.xp += xp;
        news.insert(0, News::Xp(xp));
        let after_level = rewards.level(self.xp).0;
        if after_level > before_level {
            news.push(News::Level(after_level));
        }
        let titles = rewards.titles.iter().zip(before).zip(had(self));
        for ((title, before), now) in titles {
            if now && !before {
                news.push(News::Title(title));
            }
        }
        news
    }
}

/// What a player got for a match.
#[derive(Clone, Copy)]
pub enum News<'a> {
    Xp(u64),
    FirstWin(u64),
    Challenge(&'a Challenge),
    Level(u32),
    Title(&'a Title),
}

impl News<'_> {
    pub fn text(&self, texts: &Texts) -> String {
        match self {
            Self::Xp(xp) => texts.say(Say::RewardXp, &[("xp", xp)]),
            Self::FirstWin(xp) => texts.say(Say::RewardFirstWin, &[("xp", xp)]),
            Self::Challenge(challenge) => {
                let values: Values = &[("challenge", &challenge.name), ("xp", &challenge.xp)];
                texts.say(Say::RewardChallenge, values)
            }
            Self::Level(level) => texts.say(Say::RewardLevel, &[("level", level)]),
            Self::Title(title) => {
                let values: Values = &[("title", &title.shown), ("id", &title.id)];
                texts.say(Say::RewardTitle, values)
            }
        }
    }
}

/// A player whose profile is still being read.
#[derive(Component)]
struct Loading;

/// Their file could not be read, or is from a newer server: never write it.
#[derive(Component)]
pub struct Unsaved;

/// A player has reached a new level, for the fanfare.
#[derive(Event, Clone, Copy, Debug)]
pub struct LevelUp(pub Entity);

/// What the lobby boards need to know of everyone who ever played.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub name: String,
    pub wins: u32,
    pub final_kills: u32,
    pub beds: u32,
    pub kills: u32,
    pub xp: u64,
}

impl Standing {
    fn of(profile: &Profile) -> Self {
        Self {
            name: profile.name.clone(),
            wins: profile.total.wins,
            final_kills: profile.total.final_kills,
            beds: profile.total.beds,
            kills: profile.total.kills,
            xp: profile.xp,
        }
    }
}

/// The standings of all saved players, kept in memory so that nothing is read
/// from disk while the server runs.
#[derive(Resource, Default)]
pub struct Standings(pub HashMap<Uuid, Standing>);

enum Asked {
    /// For a player who joined.
    Join(Entity),
    /// For the `/stats` of someone who is away.
    Look(Entity),
}

enum Request {
    Load(Uuid, Asked),
    Index,
}

enum Answer {
    Loaded(Asked, Box<std::io::Result<Option<Profile>>>),
    Index(Vec<(Uuid, Standing)>),
}

/// The thread that reads profiles.
#[derive(Resource)]
struct Loader {
    requests: Channel<Request>,
    answers: Mutex<Receiver<Answer>>,
}

fn file(folder: &std::path::Path, uuid: Uuid) -> PathBuf {
    folder.join(format!("{uuid}.json"))
}

impl Loader {
    fn start(folder: PathBuf, saver: Saver) -> std::io::Result<Self> {
        let (requests, wanted) = mpsc::channel();
        let (send, answers) = mpsc::channel();
        std::thread::Builder::new()
            .name("loader".into())
            .spawn(move || {
                for request in wanted {
                    // What was saved a moment ago must be on disk first.
                    saver.flush();
                    let answer = match request {
                        Request::Load(uuid, asked) => {
                            let loaded = load_json(&file(&folder, uuid));
                            Answer::Loaded(asked, Box::new(loaded))
                        }
                        Request::Index => Answer::Index(index(&folder)),
                    };
                    if send.send(answer).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            requests,
            answers: Mutex::new(answers),
        })
    }
}

/// Reads every profile once. A damaged one is left alone here: it is moved
/// aside when its player joins.
fn index(folder: &std::path::Path) -> Vec<(Uuid, Standing)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let uuid = path.file_name()?.to_str()?.strip_suffix(".json")?;
            let uuid = Uuid::parse_str(uuid).ok()?;
            let profile: Profile = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
            Some((uuid, Standing::of(&profile)))
        })
        .collect()
}

fn start_loader(mut commands: Commands, dir: Option<Res<DataDir>>, saver: Option<Res<Saver>>) {
    let (Some(dir), Some(saver)) = (dir, saver) else {
        return;
    };
    match Loader::start(dir.players(), saver.clone()) {
        Ok(loader) => {
            let _ = loader.requests.send(Request::Index);
            commands.insert_resource(loader);
        }
        Err(error) => tracing::error!("Profiles will not be saved: {error}."),
    }
}

fn join(
    mut commands: Commands,
    loader: Option<Res<Loader>>,
    joined: Query<(Entity, &UniqueId, &Username), Added<Player>>,
    online: Query<(&UniqueId, &Profile)>,
) {
    for (entity, uuid, name) in &joined {
        // Someone who took over their own connection keeps what they had.
        if let Some((_, profile)) = online.iter().find(|(id, _)| id.0 == uuid.0) {
            commands.entity(entity).insert(profile.clone());
        } else if let Some(loader) = &loader {
            commands.entity(entity).insert(Loading);
            let request = Request::Load(uuid.0, Asked::Join(entity));
            let _ = loader.requests.send(request);
        } else {
            commands.entity(entity).insert(Profile {
                version: VERSION,
                name: name.0.clone(),
                ..Profile::default()
            });
        }
    }
}

/// Gives players the profiles that have been read.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn loaded(
    mut commands: Commands,
    loader: Option<Res<Loader>>,
    mut standings: ResMut<Standings>,
    loading: Query<&Username, (With<Loading>, Without<Despawned>)>,
    mut menus: MenuOpener,
) {
    let Some(loader) = loader else {
        return;
    };
    let Ok(answers) = loader.answers.lock() else {
        return;
    };
    for answer in answers.try_iter() {
        match answer {
            Answer::Index(found) => {
                for (uuid, standing) in found {
                    standings.0.entry(uuid).or_insert(standing);
                }
            }
            Answer::Loaded(Asked::Join(player), result) => {
                let Ok(name) = loading.get(player) else {
                    continue;
                };
                let mut entity = commands.entity(player);
                entity.remove::<Loading>();
                let mut profile = match *result {
                    Ok(profile) => profile.unwrap_or_default(),
                    Err(error) => {
                        tracing::warn!("The profile of {} cannot be read: {error}.", name.0);
                        entity.insert(Unsaved);
                        Profile::default()
                    }
                };
                if profile.version > VERSION {
                    tracing::warn!("The profile of {} is from a newer server.", name.0);
                    entity.insert(Unsaved);
                } else {
                    profile.version = VERSION;
                }
                profile.name.clone_from(&name.0);
                entity.insert(profile);
            }
            Answer::Loaded(Asked::Look(viewer), result) => match *result {
                Ok(Some(profile)) => menus.open(viewer, &profile),
                _ => menus.say(viewer, "§cThat profile cannot be read."),
            },
        }
    }
}

fn write(profile: &Profile, uuid: Uuid, saver: &Saver, dir: &DataDir, standings: &mut Standings) {
    standings.0.insert(uuid, Standing::of(profile));
    saver.save_json(file(&dir.players(), uuid), profile);
}

#[derive(bevy_ecs::system::SystemParam)]
struct Store<'w, 's> {
    saver: Option<Res<'w, Saver>>,
    dir: Option<Res<'w, DataDir>>,
    standings: ResMut<'w, Standings>,
    profiles: Query<'w, 's, (&'static UniqueId, &'static mut Profile, Has<Unsaved>)>,
}

impl Store<'_, '_> {
    fn write(&mut self, absentee: &Absentee) {
        if let (Some(saver), Some(dir), false) = (&self.saver, &self.dir, absentee.unsaved) {
            write(
                &absentee.profile,
                absentee.uuid,
                saver,
                dir,
                &mut self.standings,
            );
        }
    }

    fn save(&mut self, player: Entity) {
        let (Some(saver), Some(dir)) = (&self.saver, &self.dir) else {
            return;
        };
        if let Ok((uuid, profile, false)) = self.profiles.get(player) {
            write(profile, uuid.0, saver, dir, &mut self.standings);
        }
    }
}

/// Someone who left and may still come back to their match.
struct Absentee {
    id: MatchId,
    old: Entity,
    uuid: Uuid,
    profile: Profile,
    unsaved: bool,
}

/// Their results wait until they are back or their seat is gone.
#[derive(Resource, Default)]
struct Absent(Vec<Absentee>);

type Online = (With<Profile>, Without<Despawned>);

#[derive(bevy_ecs::system::SystemParam)]
struct Seats<'w, 's> {
    absent: ResMut<'w, Absent>,
    reserved: EventReader<'w, 's, SeatReserved>,
    rejoined: EventReader<'w, 's, PlayerRejoined>,
    online: Query<'w, 's, (Entity, &'static UniqueId), Online>,
    quit: Query<'w, 's, Entity, Added<Despawned>>,
}

impl Seats<'_, '_> {
    /// Notes who went and who came back.
    fn update(&mut self, store: &Store) {
        // Who left for the lobby may have changed their profile there.
        for player in &self.quit {
            if let Ok((uuid, profile, false)) = store.profiles.get(player) {
                for absentee in self.absent.0.iter_mut().filter(|a| a.uuid == uuid.0) {
                    absentee.profile = profile.clone();
                    absentee.unsaved = false;
                }
            }
        }
        for event in self.reserved.read() {
            if let Ok((uuid, profile, unsaved)) = store.profiles.get(event.player) {
                self.absent.0.push(Absentee {
                    id: event.id,
                    old: event.player,
                    uuid: uuid.0,
                    profile: profile.clone(),
                    unsaved,
                });
            }
        }
        let back = self.rejoined.read();
        let back: Vec<_> = back.map(|event| (event.id, event.old)).collect();
        for (id, old) in back {
            self.take(id, old);
        }
    }

    fn take(&mut self, id: MatchId, old: Entity) -> Option<Absentee> {
        let mut all = self.absent.0.iter();
        let index = all.position(|a| a.id == id && a.old == old)?;
        Some(self.absent.0.swap_remove(index))
    }
}

/// Puts a result into the profile of each player whose match is over for them:
/// at its end, or when they leave it early, which is a loss.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn settle(
    server: Res<Server>,
    rewards: Res<Rewards>,
    texts: Res<Texts>,
    stop: Option<Res<Shutdown>>,
    mut left: EventReader<PlayerLeft>,
    mut ended: EventReader<MatchEnded>,
    mut matches: Query<(&Match, &mut MatchLog)>,
    mut store: Store,
    mut seats: Seats,
    mut replies: EventWriter<Reply>,
    mut levels: EventWriter<LevelUp>,
) {
    seats.update(&store);
    // Leaving because the server stops is nobody's loss.
    if stop.is_some_and(|stop| stop.stopping()) {
        left.clear();
        ended.clear();
        return;
    }
    let day = format::today();
    let mut over: Vec<(Entity, Entity, Outcome)> = Vec::new();
    for event in ended.read() {
        let Ok((_, log)) = matches.get(event.id) else {
            continue;
        };
        for tally in &log.players {
            let Some(player) = tally.entity else {
                continue;
            };
            let result = match event.winner {
                None => Outcome::Draw,
                Some(team) if team == tally.team => Outcome::Win,
                Some(_) => Outcome::Loss,
            };
            over.push((event.id, player, result));
        }
    }
    // After the results: someone who left on the last tick has one already.
    for event in left.read() {
        let away = |a: &Absentee| a.id == event.id && a.old == event.player;
        if matches.get(event.id).is_ok_and(|(game, _)| game.playing())
            && !seats.absent.0.iter().any(away)
        {
            over.push((event.id, event.player, Outcome::Loss));
        }
    }
    for absentee in &seats.absent.0 {
        let kept = matches
            .get(absentee.id)
            .is_ok_and(|(game, _)| game.away.iter().any(|away| away.old == absentee.old));
        if !kept {
            over.push((absentee.id, absentee.old, Outcome::Loss));
        }
    }
    for (id, player, result) in over {
        let Ok((game, mut log)) = matches.get_mut(id) else {
            continue;
        };
        let seconds = u64::try_from((server.current_tick() - log.started) / 20).unwrap_or(0);
        let Some(tally) = log.of_mut(player).filter(|tally| !tally.settled) else {
            continue;
        };
        tally.settled = true;
        let mut player = player;
        if let Some(mut absentee) = seats.take(id, player) {
            // They may be back in the lobby already, with a profile of their own.
            let back = seats.online.iter().find(|(_, u)| u.0 == absentee.uuid);
            let Some((entity, _)) = back else {
                let mode = game.mode.short();
                if !game.unranked {
                    let profile = &mut absentee.profile;
                    profile.settle(&rewards, mode, tally, result, seconds, day);
                    absentee.profile.played(&game.map.name);
                }
                store.write(&absentee);
                continue;
            };
            player = entity;
        }
        if game.unranked {
            continue;
        }
        let Ok((_, mut profile, _)) = store.profiles.get_mut(player) else {
            continue;
        };
        let before = rewards.level(profile.xp).0;
        let news = profile.settle(&rewards, game.mode.short(), tally, result, seconds, day);
        profile.played(&game.map.name);
        if rewards.level(profile.xp).0 > before {
            levels.send(LevelUp(player));
        }
        let lines = news.iter().map(|news| news.text(&texts));
        let lines = lines.filter(|line| !line.is_empty());
        replies.send_batch(lines.map(|line| Reply::to_player(player, line)));
        store.save(player);
    }
}

/// Saves those who have disconnected, after their results are in.
fn save_quitters(quit: Query<Entity, (With<Profile>, Added<Despawned>)>, mut store: Store) {
    for player in &quit {
        store.save(player);
    }
}

fn save_all(
    mut stopping: EventReader<Stopping>,
    players: Query<Entity, With<Profile>>,
    mut store: Store,
) {
    if stopping.read().count() > 0 {
        for player in &players {
            store.save(player);
        }
    }
}

/// An item of a menu, with a name and lines under it.
pub fn menu_item(kind: ItemKind, name: &str, lore: &[String]) -> ItemStack {
    let text = |line: &str| {
        let mut text = Text::text(line.to_owned());
        text.italic = Some(false);
        serde_json::to_string(&text).unwrap_or_default()
    };
    let lore: Vec<_> = lore.iter().map(|line| text(line)).collect();
    let display = compound!("Name" => text(name), "Lore" => List::String(lore));
    ItemStack::new(kind, 1, Some(compound!("display" => display)))
}

fn ratio(a: u32, b: u32) -> String {
    format!("{:.2}", f64::from(a) / f64::from(b.max(1)))
}

fn count_lines(c: &Counters) -> Vec<String> {
    vec![
        format!("§7Wins: §a{}  §7Losses: §c{}", c.wins, c.losses),
        format!("§7Kills: §a{}  §7Deaths: §c{}", c.kills, c.deaths),
        format!("§7K/D: §e{}", ratio(c.kills, c.deaths)),
        format!(
            "§7Final kills: §a{}  §7Final deaths: §c{}",
            c.final_kills, c.final_deaths
        ),
        format!("§7Final K/D: §e{}", ratio(c.final_kills, c.final_deaths)),
        format!("§7Beds: §e{}  §7Assists: §e{}", c.beds, c.assists),
    ]
}

/// The `/stats` window of a profile.
fn contents(profile: &Profile, rewards: &Rewards) -> Inventory {
    let mut menu = Inventory::with_title(
        InventoryKind::Generic9x3,
        Text::text(format!("Statistics of {}", profile.name)),
    );
    menu.readonly = true;
    let c = &profile.total;
    let (rank, into) = rewards.level(profile.xp);
    let mut overview = count_lines(c);
    overview.push(format!("§7Games: §f{}", c.games));
    overview.push(format!(
        "§7Win streak: §f{}  §7Best: §f{}",
        c.streak, c.best_streak
    ));
    menu.set_slot(4, menu_item(ItemKind::Book, "§aOverall", &overview));
    let progress = [
        format!("§7Level: §e{rank}"),
        format!("§7Next level: §b{into}§7/§a{} XP", rewards.level_cost(rank)),
        format!("§7Damage dealt: §f{}", c.damage),
        format!("§7Resources collected: §f{}", c.resources),
        format!(
            "§7Time played: §f{}h {}m",
            c.seconds / 3600,
            c.seconds / 60 % 60
        ),
    ];
    menu.set_slot(
        0,
        menu_item(ItemKind::ExperienceBottle, "§bLevel", &progress),
    );
    let icons = [
        ItemKind::WoodenSword,
        ItemKind::StoneSword,
        ItemKind::IronSword,
        ItemKind::GoldenSword,
        ItemKind::DiamondSword,
    ];
    // Around the middle of the second row.
    let modes = Mode::all();
    let first = 13 - modes.len().min(MOST_MODES) as u16 / 2;
    let icons = icons.into_iter().cycle();
    for ((slot, mode), icon) in (first..18).zip(modes).zip(icons) {
        let counts = profile.modes.get(mode.short());
        let counts = counts.copied().unwrap_or_default();
        let name = format!("§a{}", mode.name());
        menu.set_slot(slot, menu_item(icon, &name, &count_lines(&counts)));
    }
    let titles: Vec<_> = rewards
        .titles
        .iter()
        .map(|title| {
            let mark = if profile.has(title, rewards) {
                "§a✔"
            } else {
                "§c✘"
            };
            format!("{mark} {} §8- §7{}", title.shown, title.how)
        })
        .collect();
    menu.set_slot(21, menu_item(ItemKind::NameTag, "§6Titles", &titles));
    let today = profile.daily.day == format::today();
    let challenges: Vec<_> = rewards
        .challenges
        .iter()
        .map(|challenge| {
            let done = profile.daily.counts.get(&challenge.id).filter(|_| today);
            let done = done.map_or(0, |&done| done.min(challenge.goal));
            format!("§7{}: §e{done}/{}", challenge.name, challenge.goal)
        })
        .collect();
    let challenge = menu_item(ItemKind::Clock, "§dDaily challenges", &challenges);
    menu.set_slot(23, challenge);
    menu
}

/// A window made for one viewer, removed once they close it.
#[derive(Component)]
struct OwnMenu(Entity);

#[derive(bevy_ecs::system::SystemParam)]
struct MenuOpener<'w, 's> {
    rewards: Res<'w, Rewards>,
    commands: Commands<'w, 's>,
    replies: EventWriter<'w, Reply>,
}

impl MenuOpener<'_, '_> {
    fn open(&mut self, viewer: Entity, profile: &Profile) {
        if self.commands.get_entity(viewer).is_none() {
            return;
        }
        let menu = self
            .commands
            .spawn((contents(profile, &self.rewards), OwnMenu(viewer)))
            .id();
        self.commands
            .entity(viewer)
            .insert(OpenInventory::new(menu));
    }

    fn say(&mut self, viewer: Entity, text: &str) {
        self.replies.send(Reply::to_player(viewer, text));
    }
}

fn close_menus(
    mut commands: Commands,
    menus: Query<(Entity, &OwnMenu)>,
    open: Query<&OpenInventory, Without<Despawned>>,
) {
    for (menu, owner) in &menus {
        if open.get(owner.0).map_or(true, |open| open.entity != menu) {
            commands.entity(menu).despawn();
        }
    }
}

/// Clicks in the statistics window do nothing but must not reach a shop.
fn ignore_clicks(
    mut clicks: EventReader<ClickSlotEvent>,
    open: Query<&OpenInventory>,
    menus: Query<(), With<OwnMenu>>,
) {
    clicks
        .read()
        .filter(|click| {
            open.get(click.client)
                .is_ok_and(|open| menus.contains(open.entity))
        })
        .count();
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn commands(
    mut invoked: EventReader<CommandInvoked>,
    loader: Option<Res<Loader>>,
    standings: Res<Standings>,
    online: Query<(Entity, &Username, &Profile)>,
    mut menus: MenuOpener,
) {
    for command in invoked.read().filter(|c| c.name == "stats") {
        let Some(viewer) = command.sender.player() else {
            continue;
        };
        let found = match command.args.first() {
            None => online.get(viewer).ok(),
            Some(name) => online
                .iter()
                .find(|(_, username, _)| username.0.eq_ignore_ascii_case(name)),
        };
        if let Some((.., profile)) = found {
            menus.open(viewer, profile);
            continue;
        }
        let name = command.args.first().map_or("", String::as_str);
        let away = standings
            .0
            .iter()
            .find(|(_, s)| s.name.eq_ignore_ascii_case(name));
        match (away, &loader) {
            (Some((&uuid, _)), Some(loader)) => {
                let _ = loader
                    .requests
                    .send(Request::Load(uuid, Asked::Look(viewer)));
            }
            _ => menus.say(viewer, "§cNo such player has played here."),
        }
    }
}

/// `/title` lists the titles, chooses one, or removes it with `none`.
fn choose_title(
    rewards: Res<Rewards>,
    mut invoked: EventReader<CommandInvoked>,
    mut players: Query<&mut Profile>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|c| c.name == "title") {
        let Some(player) = command.sender.player() else {
            continue;
        };
        let Ok(mut profile) = players.get_mut(player) else {
            continue;
        };
        let mut reply = |text: String| {
            replies.send(Reply::to_player(player, text));
        };
        match command.args.first().map(String::as_str) {
            Some("none") => {
                profile.title = None;
                reply("§7Your title was removed.".into());
            }
            Some(id) => {
                let found = rewards.titles.iter().find(|title| title.id == id);
                let found = found.filter(|title| profile.has(title, &rewards));
                if let Some(title) = found {
                    profile.title = Some(title.id.clone());
                    reply(format!("§aYour title is now {}§a.", title.shown));
                } else {
                    reply("§cYou have not unlocked that title.".into());
                }
            }
            None => {
                let ids: Vec<_> = profile.unlocked(&rewards).map(|t| t.id.as_str()).collect();
                if ids.is_empty() {
                    reply("§7No titles yet. /stats shows how to get them.".into());
                } else {
                    reply(format!(
                        "§7Your titles: {}. Use /title <name>.",
                        ids.join(", ")
                    ));
                }
            }
        }
    }
}

/// Tab offers the titles that there are.
fn offer_titles(rewards: Res<Rewards>, mut registry: ResMut<CommandRegistry>) {
    if rewards.is_changed() {
        let titles = rewards.titles.iter().map(|title| title.id.clone());
        registry.offer("title", titles.chain(["none".to_owned()]).collect());
    }
}

/// `forget <player>` removes a player's file and their name from match records.
fn forget(
    mut invoked: EventReader<CommandInvoked>,
    dir: Option<Res<DataDir>>,
    saver: Option<Res<Saver>>,
    mut standings: ResMut<Standings>,
    mut absent: ResMut<Absent>,
    online: Query<&Username>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|c| c.name == "forget") {
        let name = command.args.first().map_or("", String::as_str);
        let mut reply = |text: String| {
            replies.send(Reply::new(command.sender, text));
        };
        if online.iter().any(|n| n.0.eq_ignore_ascii_case(name)) {
            reply(format!("{name} is online. Kick them first."));
            continue;
        }
        let (Some(dir), Some(saver)) = (&dir, &saver) else {
            reply("No data folder.".into());
            continue;
        };
        // Rare, so it waits here: no line can be added while it rewrites.
        saver.flush();
        let known: Vec<_> = standings
            .0
            .iter()
            .filter(|(_, s)| s.name.eq_ignore_ascii_case(name))
            .map(|(&uuid, _)| uuid)
            .collect();
        let found = super::records::scrub(&dir.matches(), name, known.first().copied());
        let mut ids = match found {
            Ok(ids) => ids,
            Err(error) => {
                reply(format!("The match records could not be changed: {error}."));
                continue;
            }
        };
        ids.extend(known);
        ids.sort();
        ids.dedup();
        absent.0.retain(|absentee| !ids.contains(&absentee.uuid));
        let mut failed = false;
        for uuid in &ids {
            standings.0.remove(uuid);
            match std::fs::remove_file(file(&dir.players(), *uuid)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    failed = true;
                    reply(format!("A profile could not be removed: {error}."));
                }
                _ => {}
            }
        }
        if ids.is_empty() {
            reply(format!("Nothing is stored about {name}."));
        } else if !failed {
            reply(format!("Forgot {name}."));
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<LevelUp>()
        .init_resource::<Standings>()
        .init_resource::<Absent>()
        .add_command(CommandSpec::new(
            "stats",
            Permission::Player,
            Args::MaybePlayer,
        ))
        .add_command(CommandSpec::new(
            "title",
            Permission::Player,
            Args::Maybe("name", Vec::new()), // `offer_titles` fills it in.
        ))
        .add_command(CommandSpec::new("forget", Permission::Admin, Args::Player))
        .add_systems(Startup, start_loader)
        .add_systems(
            Update,
            (offer_titles, ignore_clicks, commands, choose_title, forget).in_set(GameSet::Act),
        )
        .add_systems(
            Update,
            (join, loaded, settle, save_quitters, save_all, close_menus)
                .chain()
                .in_set(super::LookSet::Count)
                // Records are counted before they are read.
                .after(super::records::CountSet),
        );
}

#[cfg(test)]
mod tests;
