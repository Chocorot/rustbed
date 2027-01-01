//! Characters, floating texts and boards: keeps each world equal to its
//! `Places`, which come from `places.toml`.
//!
//! Change the `Scenery` of a world, or the `Lobby`, and what differs is replaced
//! at once for everyone in it.

use std::collections::{BTreeMap, HashMap};

use valence::prelude::*;

use super::bots::{Bot, Crew};
use super::hologram::{self, personal, Hologram, LINE};
use super::matches::{Match, MatchScoped};
use super::npc;
use super::player::{Life, Player};
use super::signals::MatchCreated;
use super::stats::Profile;
use super::{leaderboard, Layers};
use crate::arena::{self, Mode};
use crate::config::{Rewards, Say, Texts};
use crate::maps::places::{Click, NpcPlace, Places, Shows, Skin, Spot, PERSONAL};
use crate::maps::Lobby;
use crate::template::Template;

/// How often the values in the texts are worked out again, in ticks.
const UPDATE_TICKS: i64 = 10;
/// How far the text of a character is above its feet.
const OVERHEAD: f64 = 2.0;

/// What stands in a world: a match, or the layer of the lobby.
#[derive(Component, Clone, PartialEq)]
pub struct Scenery(pub Places);

/// One thing that stands there.
#[derive(Clone, PartialEq)]
enum Piece {
    Npc {
        spot: Spot,
        skin: Skin,
        lines: Vec<Template>,
        click: Click,
    },
    Text {
        at: DVec3,
        lines: Vec<Template>,
    },
    Board {
        at: DVec3,
        shows: Shows,
        places: usize,
    },
}

/// A piece that is there, and the entities it is made of.
#[derive(Component)]
pub(super) struct Standing {
    world: Entity,
    key: String,
    piece: Piece,
    parts: Vec<Entity>,
}

/// A text whose values are the same for everyone who sees it.
#[derive(Component)]
struct Live(Vec<Template>);

/// A text that each player sees with their own values.
#[derive(Component)]
struct Personal {
    world: Entity,
    bottom: DVec3,
    lines: Vec<Template>,
}

/// All that should stand in a world. The keepers of a match are at the places
/// that its signs mark.
fn wanted(
    places: &Places,
    game: Option<&Match>,
    texts: &Texts,
    bots: bool,
) -> BTreeMap<String, Piece> {
    let mut all = BTreeMap::new();
    // Nobody is led to bots that are not there.
    let of_use = |npc: &&NpcPlace| bots || !matches!(npc.click, Click::Bots(_));
    for npc in places.npcs.iter().filter(of_use) {
        let piece = Piece::Npc {
            spot: npc.spot,
            skin: npc.skin.clone(),
            lines: npc.lines.clone(),
            click: npc.click.clone(),
        };
        all.insert(format!("npc {}", npc.id), piece);
    }
    for text in &places.texts {
        let (at, lines) = (text.at, text.lines.clone());
        all.insert(format!("text {}", text.id), Piece::Text { at, lines });
    }
    for board in &places.boards {
        let piece = match board.shows {
            Shows::Own => Piece::Text {
                at: board.at,
                lines: texts.templates(Say::BoardOwn).to_vec(),
            },
            shows => Piece::Board {
                at: board.at,
                shows,
                places: board.places,
            },
        };
        all.insert(format!("board {}", board.id), piece);
    }
    for base in game.iter().flat_map(|game| &game.map.bases) {
        for (upgrades, yaw) in [(false, base.shop_yaw), (true, base.upgrades_yaw)] {
            let look = &places.keepers[usize::from(upgrades)];
            let piece = Piece::Npc {
                spot: Spot {
                    at: arena::feet(base.keeper(upgrades)),
                    yaw,
                },
                skin: look.skin(upgrades),
                lines: look.lines(upgrades),
                click: if upgrades {
                    Click::Upgrades
                } else {
                    Click::Shop
                },
            };
            all.insert(format!("keeper {} {upgrades}", base.index), piece);
        }
    }
    all
}

fn write(commands: &mut Commands, world: Entity, bottom: DVec3, lines: &[Template]) -> Entity {
    let lines = lines.to_vec();
    if lines.iter().any(|line| line.uses(PERSONAL)) {
        let personal = Personal {
            world,
            bottom,
            lines,
        };
        return commands.spawn((personal, MatchScoped(world))).id();
    }
    // `refresh` fills the values in before anyone sees it.
    let empty = lines.iter().map(|_| String::new()).collect();
    let text = hologram::spawn(commands, world, bottom, empty);
    commands.entity(text).insert(Live(lines));
    text
}

impl Piece {
    fn build(
        &self,
        commands: &mut Commands,
        numbers: &mut npc::Numbers,
        world: Entity,
    ) -> Vec<Entity> {
        match self {
            Self::Npc {
                spot,
                skin,
                lines,
                click,
            } => {
                let body = npc::spawn(commands, numbers, world, *spot, skin, click.clone());
                if lines.is_empty() {
                    return vec![body];
                }
                let above = spot.at + DVec3::Y * OVERHEAD;
                vec![body, write(commands, world, above, lines)]
            }
            Self::Text { at, lines } => vec![write(commands, world, *at, lines)],
            Self::Board { at, shows, places } => {
                vec![leaderboard::spawn(commands, world, *at, *shows, *places)]
            }
        }
    }
}

/// A new match starts with what its map says.
fn furnish(
    mut commands: Commands,
    mut created: EventReader<MatchCreated>,
    matches: Query<&Match, Without<Scenery>>,
) {
    for event in created.read() {
        if let Ok(game) = matches.get(event.id) {
            let scenery = Scenery(game.map.places.clone());
            commands.entity(event.id).insert(scenery);
        }
    }
}

fn follow_lobby(mut commands: Commands, lobby: Res<Lobby>, layers: Res<Layers>) {
    if lobby.is_changed() || layers.is_changed() {
        let scenery = Scenery(lobby.places.clone());
        commands.entity(layers.lobby).insert(scenery);
    }
}

/// A world, what stands in it, and its match.
type Dressed<'a> = (Entity, Ref<'a, Scenery>, Option<&'a Match>);

/// Takes away what should no longer stand there, and puts up what is new.
pub(super) fn arrange(
    mut commands: Commands,
    mut numbers: ResMut<npc::Numbers>,
    texts: Res<Texts>,
    crew: Res<Crew>,
    worlds: Query<Dressed, Without<Despawned>>,
    standing: Query<(Entity, &Standing), Without<Despawned>>,
) {
    for (world, scenery, game) in &worlds {
        if !scenery.is_changed() && !texts.is_changed() && !crew.is_changed() {
            continue;
        }
        let mut wanted = wanted(&scenery.0, game, &texts, crew.is_here());
        for (entity, there) in standing.iter().filter(|(_, there)| there.world == world) {
            if wanted.get(&there.key) == Some(&there.piece) {
                wanted.remove(&there.key);
                continue;
            }
            for &part in there.parts.iter().chain([&entity]) {
                commands.entity(part).insert(Despawned);
            }
        }
        for (key, piece) in wanted {
            let parts = piece.build(&mut commands, &mut numbers, world);
            let standing = Standing {
                world,
                key,
                piece,
                parts,
            };
            commands.spawn((standing, MatchScoped(world)));
        }
    }
}

/// The values that are the same for everyone in a world.
#[derive(bevy_ecs::system::SystemParam)]
struct Values<'w, 's> {
    matches: Query<'w, 's, (Entity, &'static Match), Without<Despawned>>,
    online: Query<'w, 's, (), With<Client>>,
    bots: Query<'w, 's, (), With<Bot>>,
}

impl Values<'_, '_> {
    fn of(&self, world: Entity, name: &str) -> String {
        // Bots are no players, wherever they are.
        let players = |meant: &dyn Fn(&Match) -> bool| {
            let games = self.matches.iter().map(|(_, game)| game);
            let people = games
                .filter(|game| meant(game))
                .flat_map(|game| &game.roster);
            let people = people.filter(|player| !self.bots.contains(**player));
            people.count().to_string()
        };
        match name {
            "online" => self.online.iter().count().to_string(),
            "players" => players(&|_| true),
            "players:bots" => players(&|game| game.foes.is_some()),
            "map" => match self.matches.get(world) {
                Ok((_, game)) => game.map.title.clone(),
                Err(_) => "Lobby".into(),
            },
            _ => match name.strip_prefix("players:").map(Mode::find) {
                Some(Some(mode)) => players(&|game| game.mode == mode && game.foes.is_none()),
                _ => String::new(),
            },
        }
    }
}

fn own_value(
    name: &str,
    player: &str,
    profile: Option<&Profile>,
    rewards: &Rewards,
) -> Option<String> {
    let total = profile.map(|profile| profile.total).unwrap_or_default();
    let number = match name {
        "player" => return Some(player.to_owned()),
        "level" => rewards.level(profile.map_or(0, |profile| profile.xp)).0,
        "wins" => total.wins,
        "kills" => total.kills,
        "final_kills" => total.final_kills,
        "beds" => total.beds,
        _ => return None,
    };
    Some(number.to_string())
}

fn refresh(
    server: Res<Server>,
    values: Values,
    mut texts: Query<(&MatchScoped, Ref<Live>, &mut Hologram), Without<Despawned>>,
) {
    let due = server.current_tick() % UPDATE_TICKS == 0;
    for (world, live, mut text) in &mut texts {
        // Most texts never change once they are filled in.
        if !live.is_added() && !(due && live.0.iter().any(|line| line.changes())) {
            continue;
        }
        let fill = |line: &Template| line.fill(|name| values.of(world.0, name));
        let lines: Vec<_> = live.0.iter().map(fill).collect();
        if text.lines != lines {
            text.lines = lines;
        }
    }
}

/// The personal texts that a client has, each with its first number.
#[derive(Component)]
struct Seen {
    texts: HashMap<Entity, (i32, Vec<String>)>,
    next: i32,
}

fn add_seen(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for player in &players {
        commands.entity(player).insert(Seen {
            texts: HashMap::new(),
            next: personal::FIRST_ID,
        });
    }
}

type Viewer = (
    &'static mut Client,
    &'static Username,
    &'static Player,
    &'static VisibleChunkLayer,
    Option<&'static Profile>,
    &'static mut Seen,
);

/// Shows each player the texts of their world with their own values.
fn show_own(
    server: Res<Server>,
    rewards: Res<Rewards>,
    values: Values,
    texts: Query<(Entity, &Personal), Without<Despawned>>,
    mut viewers: Query<Viewer, Without<Despawned>>,
) {
    let due = server.current_tick() % UPDATE_TICKS == 0;
    for (mut client, name, player, layer, profile, mut seen) in &mut viewers {
        // Not in the world yet: the client forgets what it gets before that.
        let there = !matches!(
            player.life,
            Life::Arriving(_) | Life::Joining(_) | Life::ComingToWatch(_)
        );
        let here = |text: &Personal| there && text.world == layer.0;
        // Not every client forgets entities when it changes world.
        let gone = |text: &Entity| !texts.get(*text).is_ok_and(|(_, text)| here(text));
        let gone: Vec<_> = seen
            .texts
            .keys()
            .filter(|text| gone(text))
            .copied()
            .collect();
        for text in gone {
            if let Some((first, lines)) = seen.texts.remove(&text) {
                for index in 0..lines.len() as i32 {
                    personal::hide(&mut client, first - index);
                }
            }
        }
        for (entity, text) in texts.iter().filter(|(_, text)| here(text)) {
            let known = seen.texts.contains_key(&entity);
            if known && !due {
                continue;
            }
            let value = |value: &str| {
                let own = own_value(value, &name.0, profile, &rewards);
                own.unwrap_or_else(|| values.of(text.world, value))
            };
            let lines: Vec<_> = text.lines.iter().map(|line| line.fill(value)).collect();
            if let Some((first, old)) = seen.texts.get_mut(&entity) {
                for (index, line) in lines.iter().enumerate() {
                    if old[index] != *line {
                        personal::rename(&mut client, *first - index as i32, line);
                    }
                }
                *old = lines;
                continue;
            }
            let first = seen.next;
            seen.next -= lines.len() as i32;
            for (index, line) in lines.iter().enumerate() {
                let up = (lines.len() - 1 - index) as f64 * LINE;
                let at = text.bottom + DVec3::Y * up;
                personal::show(&mut client, first - index as i32, at, line);
            }
            seen.texts.insert(entity, (first, lines));
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<npc::Numbers>()
        .add_systems(
            Startup,
            (follow_lobby, arrange).chain().after(super::lobby::setup),
        )
        .add_systems(
            Update,
            (furnish, follow_lobby, arrange, add_seen, refresh, show_own)
                .chain()
                .in_set(super::LookSet::Build),
        );
}

#[cfg(test)]
mod tests;
