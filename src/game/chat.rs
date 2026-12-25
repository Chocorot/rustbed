//! The chat lines that tell players what happens.

use valence::prelude::*;

use super::commands::{Reply, Sender};
use super::matches::{EndReason, Match};
use super::signals::*;
use super::GameSet;
use crate::config::Gameplay;

#[derive(bevy_ecs::system::SystemParam)]
struct Audience<'w, 's> {
    matches: Query<'w, 's, &'static Match>,
    clients: Query<'w, 's, &'static mut Client, Without<Despawned>>,
}

impl Audience<'_, '_> {
    fn one(&mut self, player: Entity, text: impl Into<String>) {
        if let Ok(mut client) = self.clients.get_mut(player) {
            client.send_chat_message(text.into());
        }
    }

    fn all(&mut self, id: Entity, text: &str) {
        let Ok(game) = self.matches.get(id) else {
            return;
        };
        for &player in &game.roster {
            if let Ok(mut client) = self.clients.get_mut(player) {
                client.send_chat_message(text.to_owned());
            }
        }
    }
}

fn welcome(mut clients: Query<&mut Client, Added<Client>>) {
    for mut client in &mut clients {
        client.send_chat_message(
            "Welcome to Rustbed. Choose a Bed Wars mode at a lobby guide or use /play.",
        );
    }
}

/// Answers to commands, for players and the console.
fn replies(mut replies: EventReader<Reply>, mut audience: Audience) {
    for reply in replies.read() {
        match reply.to {
            Sender::Player(player) => audience.one(player, reply.text.clone()),
            Sender::Console => tracing::info!(target: "console", "{}", reply.text),
        }
    }
}

fn queue(
    mut joined: EventReader<PlayerJoinedMatch>,
    mut started: EventReader<CountdownStarted>,
    mut cancelled: EventReader<CountdownCancelled>,
    mut audience: Audience,
) {
    for event in joined.read() {
        let text = format!(
            "Queued for {} ({}/{}). Use /lobby to leave.",
            event.mode.name(),
            event.count,
            event.capacity
        );
        audience.one(event.player, text);
    }
    for event in cancelled.read() {
        audience.all(event.id, "Countdown cancelled. Waiting for players.");
    }
    for event in started.read() {
        let text = format!("Match starts in {} seconds.", event.seconds);
        audience.all(event.id, &text);
    }
}

fn match_events(
    gameplay: Res<Gameplay>,
    mut started: EventReader<MatchStarted>,
    mut died: EventReader<PlayerDied>,
    mut beds: EventReader<BedBroken>,
    mut ended: EventReader<MatchEnded>,
    players: Query<&super::player::Player>,
    mut audience: Audience,
) {
    for event in started.read() {
        let Ok(game) = audience.matches.get(event.id) else {
            continue;
        };
        let members: Vec<_> = game
            .roster
            .iter()
            .filter_map(|&player| {
                let team = players.get(player).ok()?.team?;
                Some((player, game.base(team).name()))
            })
            .collect();
        for (player, team) in members {
            let text = format!("{} started. Team {team}.", event.mode.name());
            audience.one(player, text);
        }
    }
    for event in died.read() {
        if event.final_kill {
            audience.one(event.victim, "Final death. Your bed is gone.");
        } else {
            let seconds = gameplay.rounds.respawn_ticks / 20;
            audience.one(event.victim, format!("Respawning in {seconds} seconds."));
        }
    }
    for event in beds.read() {
        let Ok(game) = audience.matches.get(event.id) else {
            continue;
        };
        let text = format!("Team {} lost its bed!", game.base(event.team).name());
        audience.all(event.id, &text);
    }
    for event in ended.read() {
        let text = match (event.reason, event.winner) {
            (EndReason::TimeUp, _) => "Draw. Time expired.".to_owned(),
            (_, None) => "Draw. All teams were eliminated.".to_owned(),
            (_, Some(team)) => {
                let Ok(game) = audience.matches.get(event.id) else {
                    continue;
                };
                format!("Team {} wins!", game.base(team).name())
            }
        };
        for &(player, _) in &event.players {
            audience.one(player, text.clone());
        }
    }
}

fn shopping(
    mut bought: EventReader<Purchased>,
    mut upgraded: EventReader<UpgradeBought>,
    mut refused: EventReader<PurchaseRefused>,
    mut audience: Audience,
) {
    for event in refused.read() {
        let text = match &event.refusal {
            Refusal::Unknown => "Unknown item. Use /shop to see available items.".to_owned(),
            Refusal::TooFar => "Move closer to the shopkeeper at your base.".to_owned(),
            Refusal::CannotAfford(cost) => format!("You need {cost}."),
            Refusal::AlreadyOwned => "Your team already has that upgrade.".to_owned(),
            Refusal::NoRoom => "Make room in your inventory first.".to_owned(),
        };
        audience.one(event.player, text);
    }
    for event in bought.read() {
        audience.one(event.player, format!("Purchased {}.", event.name));
    }
    for event in upgraded.read() {
        audience.one(event.player, format!("Purchased {}.", event.name));
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (welcome, replies, queue, match_events, shopping)
            .chain()
            .in_set(GameSet::Present),
    );
}
