//! Waits before it shows an entity again to a client before 1.14.
//!
//! Such a client keeps a list of what was in the chunks that it unloads, and
//! takes those entities out of its world on its next tick. It compares them by
//! their numbers. When a player leaves a chunk that goes away and is shown in a
//! new world, all within one tick, the client takes out the new one: nobody
//! sees that player until they are shown once more. It happens when two players
//! change worlds together, as a party does and everyone after a match.
//!
//! So an entity that was there a moment ago is held back until the client has
//! done a tick without it: it answers a question, and then it moves.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::Result;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::*;
use valence::protocol::{Encode, Packet, PacketEncoder};

use super::order::{about, About, Sent};
use super::{write, Version};

/// After this long a client has surely done a tick.
const LONG_AGO: Duration = Duration::from_secs(10);
/// A client that does not answer sees the entity after this time all the same.
const PATIENCE: Duration = Duration::from_secs(3);

/// The numbers of the packets that are needed, in the client's release.
struct Ids {
    question: i32,
    answer: i32,
    /// On the ground, position, and look: only sent from a tick.
    moves: [i32; 3],
    /// Both. It also answers a teleport, between two ticks.
    both: i32,
}

struct Question {
    number: i16,
    asked: Instant,
    answered: bool,
    /// The moves after the answer that may also answer a teleport.
    unsure: u8,
}

pub(super) struct Again {
    /// None for a release that does not need this.
    ids: Option<Ids>,
    gone: HashMap<i32, Instant>,
    unloaded: Option<Instant>,
    /// What is held back, in order.
    held: Vec<(i32, Sent)>,
    question: Option<Question>,
    last: i16,
}

impl Again {
    pub fn new(version: Version) -> Self {
        let ids = match version {
            Version::Modern => None,
            Version::Legacy => Some(Ids {
                question: 0x32,
                answer: 0x0f,
                moves: [3, 4, 5],
                both: 6,
            }),
            Version::Translated(table) => {
                let old = table.ticks();
                old.map(|(question, answer, moves, both)| Ids {
                    question,
                    answer,
                    moves,
                    both,
                })
            }
        };
        Self {
            ids,
            gone: HashMap::new(),
            unloaded: None,
            held: Vec::new(),
            question: None,
            last: i16::MIN,
        }
    }

    /// Takes out of a batch what the client must not get yet, and asks it.
    pub fn hold(
        &mut self,
        batch: Vec<Sent>,
        now: Instant,
        encoder: &mut PacketEncoder,
    ) -> Result<Vec<Sent>> {
        let Some(packet_id) = self.ids.as_ref().map(|ids| ids.question) else {
            return Ok(batch);
        };
        let recent = |then: &Instant| now.duration_since(*then) < LONG_AGO;
        self.gone.retain(|_, then| recent(then));
        let late = |question: &Question| now.duration_since(question.asked) >= PATIENCE;
        let mut out = if self.question.as_ref().is_some_and(late) {
            self.release()
        } else {
            Vec::new()
        };
        let mut ask = false;
        for packet in batch {
            match packet.frame.id {
                UnloadChunkS2c::ID => self.unloaded = Some(now),
                EntitiesDestroyS2c::ID => {
                    let destroyed = packet.frame.decode::<EntitiesDestroyS2c<'_>>()?;
                    for id in destroyed.entity_ids.iter() {
                        self.held.retain(|(held, _)| *held != id.0);
                        self.gone.insert(id.0, now);
                    }
                }
                _ => {}
            }
            match about(&packet.frame)? {
                Some(About::Shows(id))
                    if self.gone.contains_key(&id) && self.unloaded.is_some_and(|t| recent(&t)) =>
                {
                    ask = true;
                    self.held.push((id, packet));
                }
                Some(About::Shows(id) | About::Changes(id))
                    if self.held.iter().any(|(held, _)| *held == id) =>
                {
                    self.held.push((id, packet));
                }
                _ => out.push(packet),
            }
        }
        if ask {
            self.last = self.last.checked_add(1).unwrap_or(i16::MIN);
            // Refusing a click that never was: the client confirms that it saw it.
            write(encoder, packet_id, |out| {
                0i8.encode(&mut *out)?;
                self.last.encode(&mut *out)?;
                false.encode(out)
            })?;
            self.question = Some(Question {
                number: self.last,
                asked: now,
                answered: false,
                unsure: 0,
            });
        }
        Ok(out)
    }

    /// Looks at a packet of the client. Returns what it may get now.
    pub fn heard(&mut self, frame: &PacketFrame) -> Vec<Sent> {
        let (Some(ids), Some(question)) = (&self.ids, &mut self.question) else {
            return Vec::new();
        };
        if frame.id == ids.answer {
            // A window, the number, and whether it is fine.
            let number = question.number.to_be_bytes();
            question.answered |= frame.body.get(1..3) == Some(&number[..]);
        } else if question.answered {
            question.unsure += u8::from(frame.id == ids.both);
            if ids.moves.contains(&frame.id) || question.unsure >= 3 {
                return self.release();
            }
        }
        Vec::new()
    }

    fn release(&mut self) -> Vec<Sent> {
        if let Some(question) = self.question.take() {
            // What went away since then is not proven yet.
            self.gone.retain(|_, then| *then > question.asked);
        }
        self.held.drain(..).map(|(_, packet)| packet).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::order::Order;
    use crate::net::versions::Table;
    use valence::prelude::*;
    use valence::protocol::{ByteAngle, PacketDecoder, VarInt, WritePacket};

    const SHOWS: i32 = PlayerSpawnS2c::ID;
    const PLACES: i32 = EntityPositionS2c::ID;

    struct Client {
        again: Again,
        order: Order,
        now: Instant,
    }

    impl Client {
        fn new(version: Version) -> Self {
            Self {
                again: Again::new(version),
                order: Order::default(),
                now: Instant::now(),
            }
        }

        /// What passes of one batch of the game, and the question.
        fn batch(&mut self, write: impl FnOnce(&mut PacketEncoder)) -> (Vec<i32>, Option<i16>) {
            let mut encoder = PacketEncoder::new();
            write(&mut encoder);
            let sent = self
                .order
                .arrange(encoder.take(), &mut PacketDecoder::new());
            let mut asked = PacketEncoder::new();
            let sent = self.again.hold(sent.unwrap(), self.now, &mut asked);
            let mut decoder = PacketDecoder::new();
            decoder.queue_bytes(asked.take());
            let question = decoder.try_next_packet().unwrap();
            let number = question.map(|packet| {
                assert_eq!((packet.body[0], packet.body[3]), (0, 0));
                i16::from_be_bytes([packet.body[1], packet.body[2]])
            });
            (ids(&sent.unwrap()), number)
        }

        fn hear(&mut self, id: i32, body: &[u8]) -> Vec<i32> {
            let body = body.into();
            ids(&self.again.heard(&PacketFrame { id, body }))
        }

        /// The others leave and a new world begins, all at once.
        fn change_world(&mut self) -> (Vec<i32>, Option<i16>) {
            self.batch(|out| {
                out.write_packet(&UnloadChunkS2c {
                    pos: ChunkPos::new(0, 0),
                });
                leave(out);
                show(out, 5);
                show(out, 6);
                place(out);
            })
        }
    }

    fn ids(sent: &[Sent]) -> Vec<i32> {
        sent.iter().map(|packet| packet.frame.id).collect()
    }

    fn show(out: &mut PacketEncoder, id: i32) {
        out.write_packet(&PlayerSpawnS2c {
            entity_id: VarInt(id),
            player_uuid: Uuid::from_u128(7),
            position: DVec3::ZERO,
            yaw: ByteAngle(0),
            pitch: ByteAngle(0),
        });
    }

    fn leave(out: &mut PacketEncoder) {
        out.write_packet(&EntitiesDestroyS2c {
            entity_ids: vec![VarInt(5)].into(),
        });
    }

    fn place(out: &mut PacketEncoder) {
        out.write_packet(&EntityPositionS2c {
            entity_id: VarInt(5),
            position: DVec3::ONE,
            yaw: ByteAngle(0),
            pitch: ByteAngle(0),
            on_ground: true,
        });
    }

    #[test]
    fn a_player_who_was_just_there_is_shown_after_a_tick_of_the_client() {
        let mut client = Client::new(Version::Legacy);
        client.batch(|out| show(out, 5));
        let (passed, question) = client.change_world();
        // The other one, who is new, does not wait.
        assert_eq!(passed, [UnloadChunkS2c::ID, EntitiesDestroyS2c::ID, SHOWS]);
        let number = question.expect("a question").to_be_bytes();
        // Moves until then, and answers to other questions, say nothing.
        assert!(client.hear(3, &[1]).is_empty());
        assert!(client.hear(0x0f, &[0, 1, 1, 1]).is_empty());
        assert!(client.hear(3, &[1]).is_empty());
        // What happens to them meanwhile waits too.
        assert!(client.batch(place).0.is_empty());
        assert!(client.hear(0x0f, &[0, number[0], number[1], 1]).is_empty());
        // The first of these may answer a teleport.
        assert!(client.hear(6, &[]).is_empty());
        assert_eq!(client.hear(3, &[1]), [SHOWS, PLACES, PLACES]);
        assert_eq!(client.batch(place).0, [PLACES]);
    }

    #[test]
    fn who_leaves_again_meanwhile_is_not_shown() {
        let mut client = Client::new(Version::Legacy);
        client.batch(|out| show(out, 5));
        let number = client.change_world().1.unwrap().to_be_bytes();
        client.batch(leave);
        client.hear(0x0f, &[0, number[0], number[1], 1]);
        assert!(client.hear(3, &[1]).is_empty());
    }

    #[test]
    fn a_client_that_never_answers_sees_them_in_the_end() {
        let mut client = Client::new(Version::Legacy);
        client.batch(|out| show(out, 5));
        client.change_world();
        client.now += PATIENCE;
        assert_eq!(client.batch(|_| {}).0, [SHOWS, PLACES]);
    }

    #[test]
    fn nobody_waits_without_a_reason() {
        // No chunk went away.
        let mut client = Client::new(Version::Legacy);
        client.batch(|out| show(out, 5));
        let (passed, question) = client.batch(|out| {
            leave(out);
            show(out, 5);
        });
        assert_eq!((passed.len(), question), (2, None));
        // Releases since 1.14 do not need it.
        let translated = Table::all().iter().map(Version::Translated);
        for version in translated.chain([Version::Modern]) {
            let mut client = Client::new(version);
            client.batch(|out| show(out, 5));
            let new = match version {
                Version::Translated(table) => table.protocol >= 477,
                _ => true,
            };
            assert_eq!(client.change_world().1.is_none(), new);
        }
    }
}
