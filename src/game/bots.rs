//! Bots: players without a person. They are clients like any other, and a program of its
//! own decides what they do; `feed` talks to it. Here is how they come to a match against
//! bots, `/playbots`, and to one of bots only, `/watchbots`, and how they leave it.

use std::collections::HashSet;

use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use valence::prelude::*;

pub mod feed;
mod line;
pub mod plain;

pub use feed::{Answers, Crew, FeedSet, Now};
pub use line::packet;
pub use rustbed_feed as plain_feed;

use crate::arena::Mode;
use crate::config::Settings;
use crate::game::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply, Sender,
};
use crate::game::matches::{Foes, Match, MatchId, MatchSystems, Phase, CLOSING_TICKS};
use crate::game::player::{self, Life, LifeSystems, PlayerQuery};
use crate::game::queue::{JoinQueue, PlayBots, QueueSystems};
use crate::game::signals::{CountdownStarted, PlayerJoinedMatch};
use crate::game::stats::Unsaved;
use crate::game::timer::Timer;
use crate::game::{GameSet, Layers};
use line::Line;

/// How good a bot is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    Noob,
    Pro,
    YouTuber,
}

impl Level {
    pub const ALL: [Self; 3] = [Self::Noob, Self::Pro, Self::YouTuber];

    pub fn name(self) -> &'static str {
        match self {
            Self::Noob => "Noob",
            Self::Pro => "Pro",
            Self::YouTuber => "YouTuber",
        }
    }

    pub fn find(text: &str) -> Option<Self> {
        let same = |level: &Self| level.name().eq_ignore_ascii_case(text);
        Self::ALL.into_iter().find(same)
    }
}

/// A client that is a bot.
#[derive(Component, Clone, Copy, Debug)]
pub struct Bot {
    pub level: Level,
}

/// Ticks until a new client has its place in the lobby.
const ARRIVAL: i64 = 3;
/// Ticks that a bot stays after its last death.
const FAREWELL: i64 = 20;

/// Bots are named after nobody.
const NAMES: [&str; 40] = [
    "Pebble", "Biscuit", "Waffle", "Pickle", "Noodle", "Mango", "Turnip", "Muffin", "Pretzel",
    "Radish", "Dumpling", "Cactus", "Acorn", "Bramble", "Clover", "Domino", "Ember", "Fidget",
    "Gizmo", "Hazel", "Juniper", "Kettle", "Lentil", "Marble", "Nugget", "Olive", "Papaya",
    "Quill", "Rocket", "Sprout", "Thimble", "Umber", "Velvet", "Walnut", "Yonder", "Zigzag",
    "Button", "Comet", "Doodle", "Fennel",
];

/// The match that a bot is for.
#[derive(Component, Clone, Copy, Debug)]
struct Guest {
    id: MatchId,
    /// When it joins that match.
    joins: i64,
    joined: bool,
    /// When it goes because it is out for good.
    goes: Option<i64>,
}

/// A bot that closes the game with the next tick.
#[derive(Component)]
struct Leaving;

type Staying = (Without<Despawned>, Without<Leaving>);

/// Whether bots can play a mode here.
pub fn possible(settings: &Settings, crew: Crew, mode: Mode) -> bool {
    settings.bots.enabled && crew.is_here() && mode.team_size() == 1
}

/// The most bots that one person can play against.
pub fn most(mode: Mode) -> usize {
    mode.capacity() - 1
}

/// `/playbots <level> [count]` and `/watchbots <level> [count]`.
fn ask(
    settings: Res<Settings>,
    crew: Res<Crew>,
    mut invoked: EventReader<CommandInvoked>,
    mut wanted: EventWriter<PlayBots>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read() {
        let watched = match command.name {
            "playbots" => false,
            "watchbots" => true,
            _ => continue,
        };
        let Some(player) = command.sender.player() else {
            let text = "Only a player can watch. Join the server first.";
            replies.send(Reply::error(command.sender, text));
            continue;
        };
        let mut modes = Mode::all().iter().copied();
        let Some(mode) = modes.find(|mode| possible(&settings, *crew, *mode)) else {
            replies.send(Reply::error(command.sender, "There are no bots here."));
            continue;
        };
        let mut words = command.args.iter();
        let level = words.next().and_then(|word| Level::find(word));
        let (least, usual) = if watched {
            (2, mode.capacity())
        } else {
            (1, 1)
        };
        let count = words.next().map_or(Ok(usual), |word| word.parse());
        let Some(count) = count.ok().filter(|count| *count >= least) else {
            let text = if watched {
                "How many bots? At least 2, for example /watchbots pro 4."
            } else {
                "How many bots? For example /playbots pro 3."
            };
            replies.send(Reply::error(command.sender, text));
            continue;
        };
        let foes = Foes {
            level,
            count,
            watched,
        };
        let map = None;
        wanted.send(PlayBots {
            join: JoinQueue { player, mode, map },
            foes,
        });
    }
}

/// Brings the bots that a new match asks for, as far as the server allows.
fn come(world: &mut World) {
    let mut matches = world.query_filtered::<(Entity, &Match), Without<Despawned>>();
    let mut guests = world.query::<&Guest>();
    let served: HashSet<_> = guests.iter(world).map(|guest| guest.id).collect();
    let mut wanted: Vec<_> = matches
        .iter(world)
        .filter(|(id, game)| game.waiting() && !served.contains(id))
        .filter_map(|(id, game)| Some((id, game.foes?, game.audience().next()?)))
        .collect();
    if wanted.is_empty() {
        return;
    }
    wanted.sort_by_key(|(id, ..)| *id);
    let tick = world.resource::<Server>().current_tick();
    let most = world.resource::<Settings>().bots.most;
    let mut names = world.query::<&Username>();
    let mut taken: HashSet<String> = names.iter(world).map(|name| name.0.clone()).collect();
    let mut here = world.query::<&Bot>().iter(world).count();
    let crew = world.resource::<Crew>().is_here();
    for (id, foes, host) in wanted {
        let count = foes.count.min(most.saturating_sub(here));
        let least = if foes.watched { 2 } else { 1 };
        if count < least || !crew {
            let text = if crew {
                "Too many bots are playing right now. Try again in a few minutes."
            } else {
                "There are no bots here."
            };
            world.send_event(Reply::error(Sender::Player(host), text));
            // They wait for nobody, so they go back.
            send_home(world, id, tick);
            continue;
        }
        here += count;
        let mut rng = StdRng::from_entropy();
        for index in 0..count {
            let mixed = Level::ALL[index % Level::ALL.len()];
            let name = name(&taken, &mut rng);
            let bot = join(world, &name, foes.level.unwrap_or(mixed));
            taken.insert(name);
            let guest = Guest {
                id,
                joins: tick + ARRIVAL,
                joined: false,
                goes: None,
            };
            world.entity_mut(bot).insert((Unsaved, guest));
        }
    }
}

/// Puts a bot into the server, as a client that has just joined. Whoever plays the bots
/// is told of it.
pub fn join(world: &mut World, name: &str, level: Level) -> Entity {
    let line = Line::default();
    let uuid = Uuid::from_u64_pair(0x7275_7374_6265_4000, rand::random::<u64>() | 1 << 63);
    let client = line.client(name, uuid);
    world.spawn((client, Bot { level }, line)).id()
}

fn name(taken: &HashSet<String>, rng: &mut StdRng) -> String {
    loop {
        let name = NAMES.choose(rng).expect("there are names");
        let name = format!("{name}{}", rng.gen_range(10..100));
        if !taken.contains(&name) {
            return name;
        }
    }
}

/// Sends everyone in a match back to the lobby and closes it.
fn send_home(world: &mut World, id: MatchId, tick: i64) {
    let lobby = world.resource::<Layers>().lobby;
    type Asked<'w, 's> = (
        Commands<'w, 's>,
        Query<'w, 's, &'static mut Match>,
        Query<'w, 's, PlayerQuery, Without<Despawned>>,
    );
    let mut state = bevy_ecs::system::SystemState::<Asked>::new(world);
    let (mut commands, mut matches, mut players) = state.get_mut(world);
    if let Ok(mut game) = matches.get_mut(id) {
        close(&mut commands, &mut game, &mut players, lobby, tick);
    }
    state.apply(world);
}

fn close(
    commands: &mut Commands,
    game: &mut Match,
    players: &mut Query<PlayerQuery, Without<Despawned>>,
    lobby: Entity,
    tick: i64,
) {
    for entity in std::mem::take(&mut game.roster) {
        if let Ok(mut entry) = players.get_mut(entity) {
            player::return_to_lobby(commands, entity, &mut entry, lobby, tick);
        }
    }
    game.phase = Phase::Closing(Timer::after(tick, CLOSING_TICKS));
}

/// Takes the bots into their match, and away when they are out, it is over or
/// nobody is left to play against.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn accompany(
    mut commands: Commands,
    server: Res<Server>,
    settings: Res<Settings>,
    crew: Res<Crew>,
    layers: Res<Layers>,
    mut guests: Query<(Entity, &mut Guest), Staying>,
    bots: Query<(), With<Bot>>,
    mut matches: Query<(Entity, &mut Match), Without<Despawned>>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
    mut joined: EventWriter<PlayerJoinedMatch>,
    mut started: EventWriter<CountdownStarted>,
    mut replies: EventWriter<Reply>,
) {
    let tick = server.current_tick();
    for (id, mut game) in matches.iter_mut().filter(|(_, game)| game.foes.is_some()) {
        let going = matches!(game.phase, Phase::Closing(_));
        let came = guests.iter().any(|(_, guest)| guest.id == id);
        if !crew.is_here() && came && !going {
            for person in game.audience().filter(|player| !bots.contains(*player)) {
                let text = "The bots had to leave, so the match is over.";
                replies.send(Reply::error(Sender::Player(person), text));
            }
            close(&mut commands, &mut game, &mut players, layers.lobby, tick);
            continue;
        }
        let mut waits = false;
        for (entity, mut guest) in guests.iter_mut().filter(|(_, guest)| guest.id == id) {
            if guest.joined {
                continue;
            }
            waits = true;
            let Ok(mut entry) = players.get_mut(entity) else {
                continue;
            };
            if tick < guest.joins || entry.player.life != Life::Lobby || !game.waiting() {
                continue;
            }
            guest.joined = true;
            game.roster.push(entity);
            player::enter_match(&mut entry, id, tick);
            joined.send(PlayerJoinedMatch {
                id,
                player: entity,
                mode: game.mode,
                count: game.roster.len(),
                capacity: game.mode.capacity(),
            });
        }
        let came = game.roster.iter().any(|player| bots.contains(*player));
        if came && !waits && game.phase == Phase::Waiting {
            game.forced = true;
            let watched = game.foes.is_some_and(|foes| foes.watched);
            let seconds = i64::from(if watched {
                settings.bots.watch_countdown_seconds
            } else {
                settings.bots.countdown_seconds
            });
            game.phase = Phase::Countdown(Timer::after(tick, seconds * 20));
            if seconds > 0 {
                started.send(CountdownStarted { id, seconds });
            }
        }
        let people = game.audience().any(|player| !bots.contains(player));
        // Whoever only watches may be gone again before the first bot is there.
        let begun = came || game.foes.is_some_and(|foes| foes.watched);
        if begun && !people && game.away.is_empty() && !going {
            close(&mut commands, &mut game, &mut players, layers.lobby, tick);
        }
    }
    for (entity, mut guest) in &mut guests {
        let player = players.get(entity).ok().map(|entry| entry.player);
        let place = player.and_then(|player| player.match_id);
        // Bots do not watch.
        let out = player.is_some_and(|player| player.life == Life::Eliminated);
        if out && guest.goes.is_none() {
            guest.goes = Some(tick + FAREWELL);
        }
        let done = guest.goes.is_some_and(|goes| tick >= goes);
        let over = matches
            .get(guest.id)
            .map_or(true, |(_, game)| matches!(game.phase, Phase::Closing(_)));
        if over || done || (guest.joined && place != Some(guest.id)) {
            commands.entity(entity).insert(Leaving);
        }
    }
}

/// Closes the game of the bots that are done. This is the first thing in a
/// tick: Valence stops counting a client as a viewer of the chunks around it,
/// so it must have seen the client's last move or change of world.
fn leave(mut commands: Commands, bots: Query<Entity, (With<Leaving>, With<Client>)>) {
    for bot in &bots {
        commands.entity(bot).remove::<Client>();
    }
}

fn levels(counts: [&str; 3]) -> Args {
    let count = || Args::Maybe("how many", counts.map(str::to_owned).to_vec());
    let words = ["noob", "pro", "youtuber", "mixed"];
    Args::Words(words.map(|word| (word, count())).to_vec(), None)
}

pub(super) fn plugin(app: &mut App) {
    feed::plugin(app);
    let play = CommandSpec::new("playbots", Permission::Player, levels(["1", "3", "7"]));
    let watch = CommandSpec::new("watchbots", Permission::Admin, levels(["2", "4", "8"]));
    app.add_command(play)
        .add_command(watch)
        .add_systems(First, leave)
        .add_systems(Update, ask.in_set(GameSet::Act).before(QueueSystems))
        .add_systems(
            Update,
            (come, accompany)
                .chain()
                .in_set(GameSet::Lifecycle)
                .after(LifeSystems)
                .before(MatchSystems),
        );
}

#[cfg(test)]
mod tests;
