//! The guides in the lobby and the keepers at each base.

use valence::entity::{entity, villager::VillagerEntityBundle, HeadYaw};
use valence::prelude::*;

use super::map_menu::ChooseMap;
use super::matches::Match;
use super::player::Player;
use super::shop::OpenShop;
use super::signals::MatchCreated;
use super::{GameSet, Layers};
use crate::arena::{self, Mode};
use crate::maps::Lobby;

#[derive(Clone, Copy, Component)]
pub enum Npc {
    Queue(Mode),
    Shop { team: usize, upgrades: bool },
}

/// A guide or keeper, standing at `pos` and looking towards `yaw`.
fn spawn(commands: &mut Commands, layer: Entity, pos: BlockPos, yaw: f32, name: &str, npc: Npc) {
    commands.spawn((
        VillagerEntityBundle {
            position: Position::new(arena::feet(pos)),
            look: Look::new(yaw, 0.0),
            head_yaw: HeadYaw(yaw),
            layer: EntityLayerId(layer),
            entity_custom_name: entity::CustomName(Some(name.to_owned().into_text())),
            entity_name_visible: entity::NameVisible(true),
            entity_silent: entity::Silent(true),
            ..Default::default()
        },
        npc,
    ));
}

fn lobby(mut commands: Commands, layers: Res<Layers>, lobby: Res<Lobby>) {
    for &(mode, pos, yaw) in &lobby.guides {
        spawn(
            &mut commands,
            layers.lobby,
            pos,
            yaw,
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
            for (upgrades, name, yaw) in [
                (false, "Item Shop", base.shop_yaw),
                (true, "Team Upgrades", base.upgrades_yaw),
            ] {
                spawn(
                    &mut commands,
                    event.id,
                    base.keeper(upgrades),
                    yaw,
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
    mut choose: EventWriter<ChooseMap>,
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
                choose.send(ChooseMap {
                    player: event.client,
                    mode,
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
