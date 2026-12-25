use std::borrow::Cow;

use valence::event_loop::PacketEvent;
use valence::protocol::packets::play::command_tree_s2c::{Node, NodeData, Parser, StringArg};
use valence::protocol::packets::play::scoreboard_display_s2c::ScoreboardPosition;
use valence::protocol::packets::play::scoreboard_objective_update_s2c::{
    ObjectiveMode, ObjectiveRenderType,
};
use valence::protocol::packets::play::scoreboard_player_update_s2c::ScoreboardPlayerUpdateAction;
use valence::protocol::packets::play::{
    CommandExecutionC2s, CommandTreeS2c, ScoreboardDisplayS2c, ScoreboardObjectiveUpdateS2c,
    ScoreboardPlayerUpdateS2c,
};

use super::*;

const OBJECTIVE: &str = "skyforge";

pub(super) fn advertise(client: &mut Client) {
    let literal = |name: &str, executable, children| Node {
        data: NodeData::Literal { name: name.into() },
        executable,
        children,
        redirect_node: None,
    };
    let mut nodes = vec![
        Node {
            data: NodeData::Root,
            executable: false,
            children: (1..=4).map(VarInt).collect(),
            redirect_node: None,
        },
        literal("shop", true, vec![]),
        literal("buy", false, vec![VarInt(5)]),
        literal("play", true, (6..=10).map(VarInt).collect()),
        literal("lobby", true, vec![]),
        Node {
            data: NodeData::Argument {
                name: "item".into(),
                parser: Parser::String(StringArg::SingleWord),
                suggestion: None,
            },
            executable: true,
            children: vec![],
            redirect_node: None,
        },
    ];
    nodes.extend(Mode::ALL.map(|mode| literal(mode.command(), true, vec![])));
    client.write_packet(&CommandTreeS2c {
        commands: nodes,
        root_index: VarInt(0),
    });
}

pub(super) fn dispatch(
    mut commands: Commands,
    mut packets: EventReader<PacketEvent>,
    server: Res<Server>,
    layers: Res<Layers>,
    menus: Res<shop::Menus>,
    mut matches: ResMut<Matches>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for event in packets.read() {
        let Some(packet) = event.decode::<CommandExecutionC2s>() else {
            continue;
        };
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let mut args = packet.command.0.split_whitespace();
        match (args.next(), args.next(), args.next()) {
            (Some("play"), Some(name), None) => {
                if let Some(mode) = Mode::ALL.into_iter().find(|mode| mode.command() == name) {
                    queue(&mut matches, event.client, &mut entry, mode);
                } else {
                    play_help(&mut entry.client);
                }
            }
            (Some("play"), _, _) => play_help(&mut entry.client),
            (Some("lobby"), None, None) => {
                matches.leave_queue(event.client);
                return_to_lobby(
                    &mut commands,
                    event.client,
                    &mut entry,
                    layers.lobby,
                    server.current_tick(),
                );
                entry
                    .client
                    .send_chat_message("Returned to the Bed Wars lobby.");
            }
            (Some("shop"), None, None) => {
                if shop::at_shop(&entry, &matches, false).is_some() {
                    shop::open(&mut commands, event.client, &mut entry, menus.items);
                } else {
                    entry
                        .client
                        .send_chat_message("Use /shop at your base's item shop.");
                }
            }
            (Some("buy"), Some("sword"), None) => {
                shop::buy(&mut matches, &mut entry, "stone_sword");
            }
            (Some("buy"), Some(item), None) => shop::buy(&mut matches, &mut entry, item),
            _ => entry
                .client
                .send_chat_message("Commands: /play, /lobby, /shop, /buy <item>."),
        }
    }
}

fn play_help(client: &mut Client) {
    for mode in Mode::ALL {
        client.send_chat_message(format!("{}: /play {}", mode.name(), mode.command()));
    }
}

pub(super) fn queue(
    matches: &mut Matches,
    entity: Entity,
    entry: &mut PlayerQueryItem,
    mode: Mode,
) {
    if entry.player.seat.is_some() {
        entry
            .client
            .send_chat_message("Use /lobby to leave your match first.");
        return;
    }
    let target = matches.round(mode);
    if target.queue.contains(&entity) {
        entry
            .client
            .send_chat_message("You are already in this queue.");
        return;
    }
    if target.queue.len() >= mode.capacity() {
        entry
            .client
            .send_chat_message("This queue is full. Try again once it starts.");
        return;
    }
    matches.leave_queue(entity);
    let round = matches.round_mut(mode);
    round.queue.push_back(entity);
    entry.client.send_chat_message(format!(
        "Queued for {} ({}/{}). Use /lobby to leave.",
        mode.name(),
        round.queue.len(),
        mode.capacity()
    ));
}

pub(super) fn sidebar(
    entry: &mut PlayerQueryItem,
    mode: Mode,
    round: &Round,
    alive: &[bool; 8],
    elapsed: i64,
) {
    let seconds = (PLAY_TIMEOUT - elapsed + 19) / 20;
    let mut lines = vec![format!(
        "{} | {:02}:{:02}",
        mode.name(),
        seconds / 60,
        seconds % 60
    )];
    lines.extend(mode.bases().map(|base| {
        let state = if !alive[base.index] {
            "Out"
        } else if round.teams[base.index].bed {
            "Bed intact"
        } else {
            "Bed gone"
        };
        format!("{}: {state}", base.name())
    }));
    if entry.player.sidebar.is_empty() {
        entry.client.write_packet(&ScoreboardObjectiveUpdateS2c {
            objective_name: OBJECTIVE,
            mode: ObjectiveMode::Create {
                objective_display_name: Cow::Owned("BED WARS".into_text()),
                render_type: ObjectiveRenderType::Integer,
            },
        });
        entry.client.write_packet(&ScoreboardDisplayS2c {
            position: ScoreboardPosition::Sidebar,
            score_name: OBJECTIVE,
        });
    }
    for (index, line) in lines.iter().enumerate() {
        if let Some(old) = entry.player.sidebar.get(index) {
            if old == line {
                continue;
            }
            entry.client.write_packet(&ScoreboardPlayerUpdateS2c {
                entity_name: old,
                action: ScoreboardPlayerUpdateAction::Remove {
                    objective_name: OBJECTIVE,
                },
            });
        }
        entry.client.write_packet(&ScoreboardPlayerUpdateS2c {
            entity_name: line,
            action: ScoreboardPlayerUpdateAction::Update {
                objective_name: OBJECTIVE,
                objective_score: VarInt((lines.len() - index) as i32),
            },
        });
    }
    entry.player.sidebar = lines;
}

pub(super) fn clear_sidebar(entry: &mut PlayerQueryItem) {
    if !entry.player.sidebar.is_empty() {
        entry.client.write_packet(&ScoreboardObjectiveUpdateS2c {
            objective_name: OBJECTIVE,
            mode: ObjectiveMode::Remove,
        });
    }
}
