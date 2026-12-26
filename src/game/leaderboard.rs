//! The leaderboards: the best players, and each viewer's own numbers.

use valence::prelude::*;

use super::hologram::{self, Hologram};
use super::stats::{Standing, Standings};
use crate::config::{Rewards, Say, Texts, Values};
use crate::maps::places::Shows;

/// How often the boards are worked out again, in ticks.
const UPDATE_TICKS: i64 = 100;

#[derive(Clone, Copy, Component)]
struct Board {
    shows: Shows,
    places: usize,
}

impl Board {
    fn title(self, texts: &Texts) -> String {
        let title = match self.shows {
            Shows::Wins => Say::BoardWins,
            Shows::FinalKills => Say::BoardFinalKills,
            Shows::Level => Say::BoardLevel,
            Shows::Beds => Say::BoardBeds,
            Shows::Kills => Say::BoardKills,
            Shows::Own => return String::new(),
        };
        texts.say(title, &[])
    }

    fn value(self, standing: &Standing) -> u64 {
        match self.shows {
            Shows::Wins => standing.wins.into(),
            Shows::FinalKills => standing.final_kills.into(),
            Shows::Level => standing.xp,
            Shows::Beds => standing.beds.into(),
            Shows::Kills => standing.kills.into(),
            Shows::Own => 0,
        }
    }
}

fn lines(board: Board, standings: &Standings, texts: &Texts, rewards: &Rewards) -> Vec<String> {
    let mut best: Vec<_> = standings
        .0
        .values()
        .filter(|s| board.value(s) > 0)
        .collect();
    let order = |s: &&Standing| (std::cmp::Reverse(board.value(s)), s.name.clone());
    if best.len() > board.places {
        best.select_nth_unstable_by_key(board.places, order);
        best.truncate(board.places);
    }
    best.sort_by_key(order);
    let mut lines = vec![board.title(texts)];
    for place in 0..board.places {
        lines.push(match best.get(place) {
            Some(s) => {
                let value = match board.shows {
                    Shows::Level => u64::from(rewards.level(s.xp).0),
                    _ => board.value(s),
                };
                let place = place + 1;
                let values: Values = &[("place", &place), ("player", &s.name), ("value", &value)];
                texts.say(Say::BoardPlace, values)
            }
            None => texts.say(Say::BoardEmptyPlace, &[("place", &(place + 1))]),
        });
    }
    lines
}

/// Puts a board into a world, with its lowest line at `bottom`.
pub fn spawn(
    commands: &mut Commands,
    world: Entity,
    bottom: DVec3,
    shows: Shows,
    places: usize,
) -> Entity {
    let board = Board { shows, places };
    // `update` fills the lines in before anyone sees them.
    let entity = hologram::spawn(commands, world, bottom, vec![String::new(); places + 1]);
    commands.entity(entity).insert(board);
    entity
}

fn update(
    server: Res<Server>,
    standings: Res<Standings>,
    texts: Res<Texts>,
    rewards: Res<Rewards>,
    mut stale: Local<bool>,
    mut boards: Query<(Ref<Board>, &mut Hologram)>,
) {
    // A change is seen on its own tick only, so it is remembered until then.
    *stale |= standings.is_changed() || texts.is_changed() || rewards.is_changed();
    let due = server.current_tick() % UPDATE_TICKS == 0 && std::mem::take(&mut *stale);
    for (board, mut hologram) in &mut boards {
        if !due && !board.is_added() {
            continue;
        }
        let new = lines(*board, &standings, &texts, &rewards);
        if hologram.lines != new {
            hologram.lines = new;
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    // After `scenery`, whose new boards are filled in at once.
    app.add_systems(
        Update,
        update
            .in_set(super::LookSet::Build)
            .after(super::scenery::arrange),
    );
}

#[cfg(test)]
mod tests {
    use valence::protocol::packets::play::EntitiesDestroyS2c;

    use crate::game::hologram::personal;
    use crate::game::support::*;

    #[test]
    fn a_players_own_lines_go_when_they_leave_the_lobby() {
        let mut app = setup(true);
        app.update();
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
