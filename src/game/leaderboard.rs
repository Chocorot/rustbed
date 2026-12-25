//! The boards in the lobby: the best players, and each viewer's own numbers.

use valence::prelude::*;

use super::hologram::{self, personal, Hologram, LINE};
use super::player::{Life, Player};
use super::stats::{self, Profile, Standing, Standings};
use super::Layers;
use crate::arena;
use crate::maps::Lobby;

/// How far the lowest line of a board is above its marker.
const LIFT: f64 = 0.5;
/// The places on a board.
const PLACES: usize = 10;
/// How often the boards are worked out again, in ticks.
const UPDATE_TICKS: i64 = 100;

#[derive(Clone, Copy, Component)]
enum Board {
    Wins,
    Finals,
    Level,
}

impl Board {
    fn title(self) -> &'static str {
        match self {
            Self::Wins => "§b§lTop Wins",
            Self::Finals => "§b§lTop Final Kills",
            Self::Level => "§b§lTop Level",
        }
    }

    fn value(self, standing: &Standing) -> u64 {
        match self {
            Self::Wins => standing.wins.into(),
            Self::Finals => standing.final_kills.into(),
            Self::Level => standing.xp,
        }
    }
}

fn above(marker: BlockPos) -> DVec3 {
    arena::feet(marker) + DVec3::Y * LIFT
}

fn lines(board: Board, standings: &Standings) -> Vec<String> {
    let mut best: Vec<_> = standings
        .0
        .values()
        .filter(|s| board.value(s) > 0)
        .collect();
    let order = |s: &&Standing| (std::cmp::Reverse(board.value(s)), s.name.clone());
    if best.len() > PLACES {
        best.select_nth_unstable_by_key(PLACES, order);
        best.truncate(PLACES);
    }
    best.sort_by_key(order);
    let mut lines = vec![board.title().to_owned()];
    for place in 0..PLACES {
        lines.push(match best.get(place) {
            Some(s) => {
                let value = match board {
                    Board::Level => u64::from(stats::level(s.xp).0),
                    _ => board.value(s),
                };
                format!("§e{}. §7{} §8- §a{value}", place + 1, s.name)
            }
            None => format!("§8{}. -", place + 1),
        });
    }
    lines
}

/// The first three `[board]` markers show wins, final kills and levels.
fn set_up(mut commands: Commands, layers: Res<Layers>, lobby: Res<Lobby>) {
    let boards = [Board::Wins, Board::Finals, Board::Level];
    for (board, &spot) in boards.into_iter().zip(&lobby.boards) {
        let lines = lines(board, &Standings::default());
        let entity = hologram::spawn(&mut commands, layers.lobby, above(spot), lines);
        commands.entity(entity).insert(board);
    }
}

fn update(
    server: Res<Server>,
    standings: Res<Standings>,
    mut stale: Local<bool>,
    mut boards: Query<(&Board, &mut Hologram)>,
) {
    // A change is seen on its own tick only, so it is remembered until then.
    *stale |= standings.is_changed();
    if server.current_tick() % UPDATE_TICKS != 0 || !std::mem::take(&mut *stale) {
        return;
    }
    for (&board, mut hologram) in &mut boards {
        let new = lines(board, &standings);
        if hologram.lines != new {
            hologram.lines = new;
        }
    }
}

fn own_lines(profile: &Profile) -> [String; 5] {
    let total = &profile.total;
    [
        "§6§lYour Statistics".into(),
        format!("§7Level: §e{}", stats::level(profile.xp).0),
        format!("§7Wins: §a{}", total.wins),
        format!("§7Final Kills: §a{}", total.final_kills),
        format!("§7Beds Broken: §a{}", total.beds),
    ]
}

/// The lines of a player's own board that their client has.
#[derive(Component, Default)]
struct OwnBoard(Option<[String; 5]>);

fn add_own(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for player in &players {
        commands.entity(player).insert(OwnBoard::default());
    }
}

/// Shows each player their own numbers at the first `[stats]` marker.
fn own(
    lobby: Res<Lobby>,
    mut players: Query<(&mut Client, &Player, &Profile, &mut OwnBoard), Without<Despawned>>,
) {
    let Some(&spot) = lobby.stats.first() else {
        return;
    };
    for (mut client, player, profile, mut board) in &mut players {
        if player.life != Life::Lobby {
            // Not every client forgets entities when it changes world.
            for index in 0..board.0.take().map_or(0, |lines| lines.len()) {
                personal::hide(&mut client, personal::FIRST_ID - index as i32);
            }
            continue;
        }
        let lines = own_lines(profile);
        if board.0.as_ref() == Some(&lines) {
            continue;
        }
        for (index, line) in lines.iter().enumerate() {
            let id = personal::FIRST_ID - index as i32;
            match &board.0 {
                None => {
                    let up = (lines.len() - 1 - index) as f64 * LINE;
                    let at = above(spot) + DVec3::Y * up;
                    personal::show(&mut client, id, at, line);
                }
                Some(old) if old[index] != *line => personal::rename(&mut client, id, line),
                Some(_) => {}
            }
        }
        board.0 = Some(lines);
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Startup, set_up.after(super::setup_lobby))
        .add_systems(
            Update,
            (add_own, update, own).chain().in_set(super::LookSet::Build),
        );
}

#[cfg(test)]
mod tests {
    use valence::protocol::packets::play::EntitiesDestroyS2c;

    use super::personal;
    use crate::game::support::*;

    #[test]
    fn a_players_own_lines_go_when_they_leave_the_lobby() {
        let mut app = setup(true);
        app.update();
        let spot = BlockPos::new(2, 65, 2);
        app.world_mut()
            .resource_mut::<crate::maps::Lobby>()
            .stats
            .push(spot);
        let (_, mut client) = connect(&mut app, "First");
        tick(&mut app, 3);
        hush([&mut client]);
        queue(&mut client, Mode::Solo);
        tick(&mut app, 3);
        let mut gone: Vec<i32> = Vec::new();
        for frame in client.collect_received().0 {
            if let Ok(packet) = frame.decode::<EntitiesDestroyS2c>() {
                gone.extend(packet.entity_ids.iter().map(|id| id.0));
            }
        }
        for line in 0..5 {
            assert!(gone.contains(&(personal::FIRST_ID - line)), "{gone:?}");
        }
    }
}
