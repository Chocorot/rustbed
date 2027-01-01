//! What a click on a character does: the guides in the lobby, the keepers at each
//! base, and those that a host adds. `scenery` puts them up.

use valence::prelude::*;

use super::commands::{ConsoleCommand, Reply, Sender};
use super::map_menu::{ChooseMap, Purpose};
use super::player::Player;
use super::shop::OpenShop;
use super::{bots, GameSet};
use crate::config::Settings;
use crate::maps::places::{Click, Skin, Spot};

pub use rustgate_sdk::npc::{skin_uuid, Npc, NpcClicked, Numbers};

/// What a click on this character does.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct OnClick(pub Click);

/// Puts a character into a world. `scenery` does it for those of `places.toml`.
pub fn spawn(
    commands: &mut Commands,
    numbers: &mut Numbers,
    layer: Entity,
    spot: Spot,
    skin: &Skin,
    click: Click,
) -> Entity {
    let npc = rustgate_sdk::npc::spawn(commands, numbers, layer, spot, skin);
    commands.entity(npc).insert(OnClick(click));
    npc
}

/// What a click can lead to.
#[derive(bevy_ecs::system::SystemParam)]
struct Answers<'w> {
    menus: EventWriter<'w, ChooseMap>,
    shops: EventWriter<'w, OpenShop>,
    commands: EventWriter<'w, ConsoleCommand>,
    replies: EventWriter<'w, Reply>,
}

fn interact(
    settings: Res<Settings>,
    crew: Res<bots::Crew>,
    mut events: EventReader<NpcClicked>,
    npcs: Query<&OnClick, Without<Despawned>>,
    players: Query<&Username, (With<Player>, Without<Despawned>)>,
    mut answers: Answers,
) {
    for &NpcClicked { player, npc } in events.read() {
        let (Ok(OnClick(click)), Ok(name)) = (npcs.get(npc), players.get(player)) else {
            continue;
        };
        let name = |_: &str| name.0.clone();
        match click {
            Click::Nothing => {}
            Click::Bots(mode) if !bots::possible(&settings, *crew, *mode) => {
                let text = "There are no bots here.";
                let to = Sender::Player(player);
                answers.replies.send(Reply::error(to, text));
            }
            Click::Play(mode) | Click::Maps(mode) | Click::Bots(mode) => {
                let purpose = match click {
                    Click::Play(_) => Purpose::Guide,
                    Click::Bots(_) => Purpose::Bots,
                    _ => Purpose::Select,
                };
                let mode = *mode;
                answers.menus.send(ChooseMap {
                    player,
                    mode,
                    purpose,
                    trail: Vec::new(),
                });
            }
            // As if they had typed it, so with their rights and no others.
            Click::Command(line) => {
                answers.commands.send(ConsoleCommand {
                    sender: Sender::Player(player),
                    text: line.fill(name),
                });
            }
            Click::Message(line) => {
                let text = line.fill(name);
                answers.replies.send(Reply::to_player(player, text));
            }
            // Every keeper serves every team.
            Click::Shop | Click::Upgrades => {
                let upgrades = *click == Click::Upgrades;
                answers.shops.send(OpenShop { player, upgrades });
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    let after = rustgate_sdk::npc::click;
    app.add_systems(Update, interact.in_set(GameSet::Input).after(after));
}

#[cfg(test)]
mod tests;
