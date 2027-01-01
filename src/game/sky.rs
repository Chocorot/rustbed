//! It is noon in every world.

pub use rustgate_sdk::sky::plugin;

#[cfg(test)]
mod tests {
    use crate::game::support::*;
    use rustgate_sdk::sky::NOON;
    use valence::protocol::packets::play::{PlayerRespawnS2c, WorldTimeUpdateS2c};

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
