//! The guides in the lobby and the keepers at each base.

use valence::entity::{entity, villager::VillagerEntityBundle};
use valence::prelude::*;

use super::matches::Match;
use super::player::Player;
use super::queue::JoinQueue;
use super::shop::OpenShop;
use super::signals::MatchCreated;
use super::{GameSet, Layers};
use crate::arena::{self, Mode};

#[derive(Clone, Copy, Component)]
pub enum Npc {
    Queue(Mode),
    Shop { team: usize, upgrades: bool },
}

fn spawn(commands: &mut Commands, layer: Entity, pos: BlockPos, name: &str, npc: Npc) {
    commands.spawn((
        VillagerEntityBundle {
            position: Position::new(arena::feet(pos)),
            layer: EntityLayerId(layer),
            entity_custom_name: entity::CustomName(Some(name.to_owned().into_text())),
            entity_name_visible: entity::NameVisible(true),
            entity_silent: entity::Silent(true),
            ..Default::default()
        },
        npc,
    ));
}

fn lobby(mut commands: Commands, layers: Res<Layers>) {
    for mode in Mode::ALL {
        spawn(
            &mut commands,
            layers.lobby,
            BlockPos::new((mode.index() as i32 - 2) * 4, arena::FLOOR + 1, 0),
            mode.name(),
            Npc::Queue(mode),
        );
    }
}

fn keepers(mut commands: Commands, mut created: EventReader<MatchCreated>, matches: Query<&Match>) {
    for event in created.read() {
        let Ok(game) = matches.get(event.id) else {
            continue;
        };
        for base in &game.map.bases {
            for (upgrades, name) in [(false, "Item Shop"), (true, "Team Upgrades")] {
                spawn(
                    &mut commands,
                    event.id,
                    base.keeper(upgrades),
                    name,
                    Npc::Shop {
                        team: base.index,
                        upgrades,
                    },
                );
            }
        }
    }
}

/// A right click on a guide or keeper.
fn interact(
    mut events: EventReader<InteractEntityEvent>,
    npcs: Query<(&Npc, &Position, &EntityLayerId), Without<Despawned>>,
    players: Query<(&Player, &Position, &EntityLayerId), Without<Despawned>>,
    mut queue: EventWriter<JoinQueue>,
    mut shop: EventWriter<OpenShop>,
) {
    for event in events.read() {
        if !matches!(event.interact, EntityInteraction::Interact(Hand::Main)) {
            continue;
        }
        let Ok((npc, position, layer)) = npcs.get(event.entity) else {
            continue;
        };
        let Ok((player, from, world)) = players.get(event.client) else {
            continue;
        };
        if world.0 != layer.0 || from.0.distance_squared(position.0) > 16.0 {
            continue;
        }
        match *npc {
            Npc::Queue(mode) => {
                queue.send(JoinQueue {
                    player: event.client,
                    mode,
                    map: None,
                });
            }
            Npc::Shop { team, upgrades } => {
                if player.team == Some(team) {
                    shop.send(OpenShop {
                        player: event.client,
                        upgrades,
                    });
                }
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Startup, lobby.after(super::setup_lobby))
        .add_systems(
            Update,
            (
                interact.in_set(GameSet::Input),
                keepers.in_set(GameSet::Present),
            ),
        );
}
