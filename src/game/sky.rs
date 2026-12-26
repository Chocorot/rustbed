//! It is always day, and it never rains. Clients run a clock of their own until
//! they are told that time stands still, and start it again in every new world.

use valence::prelude::*;
use valence::protocol::packets::play::WorldTimeUpdateS2c;
use valence::protocol::WritePacket;

use super::LookSet;

/// Noon, below zero because that is how a time that stands still is written.
const NOON: i64 = -6000;

/// The world whose time a client was last told.
#[derive(Component)]
struct Sky {
    world: Entity,
    told: bool,
}

/// Tells the time a tick after a change of world, because Valence sends the
/// packet for the change after everything else of its tick.
fn stop_clocks(
    mut commands: Commands,
    mut players: Query<
        (Entity, &mut Client, &VisibleChunkLayer, Option<&mut Sky>),
        Without<Despawned>,
    >,
) {
    for (player, mut client, layer, sky) in &mut players {
        let Some(mut sky) = sky else {
            let world = layer.0;
            commands.entity(player).insert(Sky { world, told: false });
            continue;
        };
        if sky.world != layer.0 {
            sky.world = layer.0;
            sky.told = false;
        } else if !sky.told {
            sky.told = true;
            client.write_packet(&WorldTimeUpdateS2c {
                world_age: 0,
                time_of_day: NOON,
            });
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, stop_clocks.in_set(LookSet::Show));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::support::*;
    use valence::protocol::packets::play::PlayerRespawnS2c;

    #[test]
    fn it_is_noon_in_every_world() {
        let mut app = setup(true);
        let (_, mut first) = connect(&mut app, "First");
        let (_, mut second) = connect(&mut app, "Second");
        let mut times = |app: &mut App, ticks| {
            tick(app, ticks);
            let frames = first.collect_received().0;
            first.clear_received();
            let last = |id| frames.iter().rposition(|frame| frame.id == id);
            let time = last(WorldTimeUpdateS2c::ID).expect("the client is told the time");
            let packet = frames[time].decode::<WorldTimeUpdateS2c>().unwrap();
            assert_eq!(packet.time_of_day, NOON);
            assert!(last(PlayerRespawnS2c::ID).is_none_or(|respawn| respawn < time));
            queue(&mut first, Mode::Solo);
        };
        times(&mut app, 5);
        queue(&mut second, Mode::Solo);
        times(&mut app, 5);
    }
}
