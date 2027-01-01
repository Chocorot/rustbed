//! Bots that stand where they are put: the smallest program that plays them. Build it with
//! `cargo build -p rustbed-feed --example statues`, put it into `extensions/`, and type
//! `/playbots noob`. See `docs/feed.md`.

use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use rustbed_feed::{Acts, Answer, Bot, FromBots, Packet, ToBots, Told, SERVICE};
use rustgate_sdk::link::message::ToExtension;
use rustgate_sdk::service::{Heard, Visit};
use rustgate_sdk::valence::protocol::packets::play::{FullC2s, TeleportConfirmC2s};
use rustgate_sdk::valence::protocol::{self, Encode, VarInt};
use rustgate_sdk::{Extension, Helper};

fn main() -> ExitCode {
    Extension::new("statues", "Statues")
        .about("Bots that only stand there")
        .needs("rustbed")
        .help(play)
}

fn play(mut helper: Helper) -> Result<(), String> {
    let mut line: Option<Visit<ToBots, FromBots>> = None;
    loop {
        while let Some(message) = helper.poll() {
            if let ToExtension::Stop { .. } = message {
                return Ok(());
            }
        }
        let Some(rustbed) = &line else {
            line = helper.visit(SERVICE);
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        match rustbed.wait(Duration::from_millis(100)) {
            Heard::Said(ToBots::Frame(frame)) => {
                let answer = Answer {
                    tick: frame.tick,
                    bots: frame.bots.iter().map(think).collect(),
                };
                rustbed.tell(&FromBots::Answer(answer));
            }
            // The rules, a map or a shop, which statues do not need.
            Heard::Said(_) | Heard::Nothing => {}
            // Rustbed has gone. Look for it again.
            Heard::Over => line = None,
        }
    }
}

/// What a bot does in this tick: it accepts where it is put.
fn think(bot: &Bot) -> Acts {
    let mut packets = Vec::new();
    for told in &bot.told {
        // `relative` is for a place that is added to the last one. Statues have none.
        if let Told::Teleport {
            position,
            yaw,
            pitch,
            id,
            ..
        } = *told
        {
            packets.extend(packet(&TeleportConfirmC2s {
                teleport_id: VarInt(id),
            }));
            packets.extend(packet(&FullC2s {
                position: position.into(),
                yaw,
                pitch,
                on_ground: true,
            }));
        }
    }
    Acts {
        id: bot.id,
        ping: 50,
        packets,
    }
}

fn packet<P: protocol::Packet + Encode>(packet: &P) -> Option<Packet> {
    let mut body = Vec::new();
    packet.encode(&mut body).ok()?;
    Some(Packet { id: P::ID, body })
}
