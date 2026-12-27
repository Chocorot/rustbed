//! Hears the moves of a client less often while it stands in a crowd. Everyone
//! in a world is told of every move, so without this a full lobby costs the
//! square of its players. No move is lost: the newest waits, never for long, and
//! goes before anything else that the client does.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use valence::client::ReceivedPacket;
use valence::prelude::*;
use valence::protocol::packets::play::{
    FullC2s, LookAndOnGroundC2s, OnGroundOnlyC2s, PositionAndOnGroundC2s,
};
use valence::protocol::{Decode, Packet};

const TICK: Duration = Duration::from_millis(50);

/// How often the game hears a client move: each so many ticks.
#[derive(Component, Clone, Debug)]
pub struct Pace(Arc<AtomicU8>);

impl Default for Pace {
    fn default() -> Self {
        Self(Arc::new(AtomicU8::new(1)))
    }
}

impl Pace {
    pub fn set(&self, ticks: u8) {
        self.0.store(ticks, Ordering::Relaxed);
    }

    pub fn get(&self) -> u8 {
        self.0.load(Ordering::Relaxed)
    }
}

/// What several moves come to.
struct Move {
    position: Option<DVec3>,
    look: Option<(f32, f32)>,
    on_ground: bool,
}

fn decode<'a, P: Packet + Decode<'a>>(packet: &'a ReceivedPacket) -> Option<P> {
    let mut body = &packet.body[..];
    (packet.id == P::ID)
        .then(|| P::decode(&mut body).ok())
        .flatten()
        .filter(|_| body.is_empty())
}

impl Move {
    fn read(packet: &ReceivedPacket) -> Option<Self> {
        let (position, look, on_ground) = if let Some(p) = decode::<FullC2s>(packet) {
            (Some(p.position), Some((p.yaw, p.pitch)), p.on_ground)
        } else if let Some(p) = decode::<PositionAndOnGroundC2s>(packet) {
            (Some(p.position), None, p.on_ground)
        } else if let Some(p) = decode::<LookAndOnGroundC2s>(packet) {
            (None, Some((p.yaw, p.pitch)), p.on_ground)
        } else {
            (None, None, decode::<OnGroundOnlyC2s>(packet)?.on_ground)
        };
        Some(Self {
            position,
            look,
            on_ground,
        })
    }

    fn after(self, earlier: Option<Self>) -> Self {
        let (position, look) = earlier.map_or((None, None), |m| (m.position, m.look));
        Self {
            position: self.position.or(position),
            look: self.look.or(look),
            on_ground: self.on_ground,
        }
    }

    fn write(&self) -> Result<ReceivedPacket> {
        let on_ground = self.on_ground;
        match (self.position, self.look) {
            (Some(position), Some((yaw, pitch))) => super::received(&FullC2s {
                position,
                yaw,
                pitch,
                on_ground,
            }),
            (Some(position), None) => super::received(&PositionAndOnGroundC2s {
                position,
                on_ground,
            }),
            (None, Some((yaw, pitch))) => super::received(&LookAndOnGroundC2s {
                yaw,
                pitch,
                on_ground,
            }),
            (None, None) => super::received(&OnGroundOnlyC2s { on_ground }),
        }
    }
}

/// What waits between a client and the game.
#[derive(Default)]
pub(super) struct Waiting {
    pace: Pace,
    moved: Option<Move>,
    /// Came after the move that had to go first.
    next: Option<ReceivedPacket>,
    heard: Option<Instant>,
}

impl Waiting {
    pub fn new(pace: Pace) -> Self {
        Self {
            pace,
            ..Self::default()
        }
    }

    /// Packets that are due whatever the pace.
    pub fn len(&self) -> usize {
        usize::from(self.next.is_some())
    }

    /// The next packet for the game. `receive` gives what the client sent.
    pub fn take(
        &mut self,
        now: Instant,
        mut receive: impl FnMut() -> Result<Option<ReceivedPacket>>,
    ) -> Result<Option<ReceivedPacket>> {
        if let Some(packet) = self.next.take() {
            return Ok(Some(packet));
        }
        let pace = self.pace.get();
        if pace <= 1 && self.moved.is_none() {
            return receive();
        }
        while let Some(packet) = receive()? {
            match Move::read(&packet) {
                Some(new) => self.moved = Some(new.after(self.moved.take())),
                None if self.moved.is_some() => {
                    self.next = Some(packet);
                    return self.moved(now);
                }
                None => return Ok(Some(packet)),
            }
        }
        // Half a tick early, as ticks are not exactly as long as they should be.
        let wait = TICK * u32::from(pace) - TICK / 2;
        let due = self.heard.is_none_or(|heard| now >= heard + wait);
        if due || pace <= 1 {
            return self.moved(now);
        }
        Ok(None)
    }

    fn moved(&mut self, now: Instant) -> Result<Option<ReceivedPacket>> {
        let Some(moved) = self.moved.take() else {
            return Ok(None);
        };
        self.heard = Some(now);
        moved.write().map(Some)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use valence::protocol::packets::play::HandSwingC2s;
    use valence::protocol::Hand;

    use super::*;
    use crate::net::received;

    fn step(x: f64) -> ReceivedPacket {
        received(&PositionAndOnGroundC2s {
            position: DVec3::new(x, 65.0, 0.0),
            on_ground: true,
        })
        .unwrap()
    }

    fn turn(yaw: f32) -> ReceivedPacket {
        received(&LookAndOnGroundC2s {
            yaw,
            pitch: 0.0,
            on_ground: true,
        })
        .unwrap()
    }

    fn all(
        waiting: &mut Waiting,
        now: Instant,
        sent: impl IntoIterator<Item = ReceivedPacket>,
    ) -> Vec<ReceivedPacket> {
        let mut sent: VecDeque<_> = sent.into_iter().collect();
        std::iter::from_fn(|| waiting.take(now, || Ok(sent.pop_front())).unwrap()).collect()
    }

    #[test]
    fn a_client_alone_is_heard_as_it_speaks() {
        let mut waiting = Waiting::default();
        let now = Instant::now();
        assert_eq!(all(&mut waiting, now, [step(1.0), step(2.0)]).len(), 2);
        assert_eq!(all(&mut waiting, now, [step(3.0)]).len(), 1);
    }

    #[test]
    fn in_a_crowd_only_the_newest_move_arrives_and_none_is_lost() {
        let pace = Pace::default();
        pace.set(3);
        let mut waiting = Waiting::new(pace.clone());
        let start = Instant::now();
        assert_eq!(all(&mut waiting, start, [step(0.0)]).len(), 1);
        assert!(all(&mut waiting, start + TICK, [step(1.0), turn(90.0)]).is_empty());
        assert!(all(&mut waiting, start + TICK * 2, [step(2.0)]).is_empty());
        // Nothing new came, but what waited does.
        let heard = all(&mut waiting, start + TICK * 3, []);
        assert_eq!(heard.len(), 1);
        let moved = decode::<FullC2s>(&heard[0]).unwrap();
        assert_eq!((moved.position.x, moved.yaw), (2.0, 90.0));
        assert!(all(&mut waiting, start + TICK * 9, []).is_empty());

        // The crowd left: what waited goes at once.
        assert_eq!(all(&mut waiting, start + TICK * 10, [step(3.0)]).len(), 1);
        assert!(all(&mut waiting, start + TICK * 11, [step(4.0)]).is_empty());
        pace.set(1);
        assert_eq!(all(&mut waiting, start + TICK * 11, []).len(), 1);
    }

    #[test]
    fn a_move_goes_before_what_the_client_did_after_it() {
        let pace = Pace::default();
        pace.set(6);
        let mut waiting = Waiting::new(pace);
        let now = Instant::now();
        all(&mut waiting, now, [step(0.0)]);
        let swing = received(&HandSwingC2s { hand: Hand::Main }).unwrap();
        let heard = all(&mut waiting, now, [step(1.0), swing, step(2.0)]);
        let ids: Vec<_> = heard.iter().map(|packet| packet.id).collect();
        assert_eq!(ids, [PositionAndOnGroundC2s::ID, HandSwingC2s::ID]);
        assert!(waiting.moved.is_some());
    }

    #[test]
    fn the_queue_says_that_a_packet_is_still_to_come() {
        let pace = Pace::default();
        pace.set(6);
        let mut waiting = Waiting::new(pace);
        let swing = received(&HandSwingC2s { hand: Hand::Main }).unwrap();
        let mut sent = VecDeque::from([step(1.0), swing]);
        let now = Instant::now();
        waiting.take(now, || Ok(sent.pop_front())).unwrap().unwrap();
        assert_eq!(waiting.len(), 1);
    }
}
