//! The tab list. Each client lists only the players of the world it is in: the
//! lobby or its match. Characters that are not players are listed too, unseen,
//! because clients draw nobody that they have no entry for.
//!
//! The entries are written in `Update`, so they always reach a client before
//! the entity does, which is sent after it.

use std::borrow::Cow;
use std::collections::HashMap;

use valence::client::Properties;
use valence::keepalive::Ping;
use valence::player_list::PlayerList;
use valence::prelude::bevy_ecs::query::QueryData;
use valence::prelude::*;
use valence::protocol::packets::play::player_list_s2c::{PlayerListActions, PlayerListEntry};
use valence::protocol::packets::play::{PlayerListHeaderS2c, PlayerListS2c, PlayerRemoveS2c};
use valence::protocol::profile::Property;
use valence::protocol::WritePacket;

use super::format;
use super::matches::Match;
use super::npc::Npc;
use super::player::Player;
use super::records::MatchLog;
use super::stats::Profile;
use crate::bot::Bot;
use crate::config::{Rewards, Say, Texts, Values};

/// How often pings are refreshed, in ticks.
const PING_TICKS: i64 = 100;

#[derive(Clone, PartialEq)]
struct Entry {
    name: String,
    display: Option<String>,
    mode: GameMode,
    ping: i32,
    listed: bool,
    /// The skin, from the player's profile.
    skin: Vec<Property>,
}

/// What a client's tab list holds.
#[derive(Component, Default)]
pub struct TabList {
    entries: HashMap<Uuid, Entry>,
    header: (String, String),
}

impl TabList {
    /// The names a client lists, with what it shows for them.
    #[cfg(test)]
    pub fn listed(&self) -> Vec<(String, String)> {
        let mut all: Vec<_> = self
            .entries
            .values()
            .filter(|entry| entry.listed)
            .map(|e| (e.name.clone(), e.display.clone().unwrap_or_default()))
            .collect();
        all.sort();
        all
    }

    /// All entries, hidden ones too.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

#[derive(QueryData)]
struct Someone {
    /// Not the entity layer: the dead have one of their own in the same world.
    layer: &'static VisibleChunkLayer,
    uuid: &'static UniqueId,
    name: &'static Username,
    mode: &'static GameMode,
    ping: &'static Ping,
    skin: Option<&'static Properties>,
    player: Option<&'static Player>,
    profile: Option<&'static Profile>,
    bot: Has<Bot>,
}

fn display(who: &SomeoneItem, matches: &Query<&Match>, texts: &Texts, rewards: &Rewards) -> String {
    let team = who.player.and_then(|player| {
        let game = matches.get(player.match_id?).ok()?;
        Some(game.base(player.team?).color)
    });
    let player = &who.name.0;
    match team {
        Some(color) => {
            let title = who
                .profile
                .and_then(|profile| profile.title(rewards))
                .map_or_else(String::new, |title| format!("{}§r ", title.shown));
            let title = if who.bot {
                format!("{}§r ", texts.say(Say::NameBot, &[]))
            } else {
                title
            };
            let values: Values = &[
                ("color", &format::color(color)),
                ("letter", &&color.name()[..1]),
                ("title", &title),
                ("player", player),
            ];
            texts.say(Say::NameTabTeam, values)
        }
        None => {
            let prefix = who.profile.map(|profile| profile.prefix(texts, rewards));
            let prefix = prefix.unwrap_or_default();
            texts.say(Say::NameLobby, &[("prefix", &prefix), ("player", player)])
        }
    }
}

fn add_lists(mut commands: Commands, clients: Query<Entity, Added<Client>>) {
    for client in &clients {
        commands.entity(client).insert(TabList::default());
    }
}

/// Keeps each client's entries equal to who is in its world.
fn entries(
    server: Res<Server>,
    texts: Res<Texts>,
    rewards: Res<Rewards>,
    matches: Query<&Match>,
    people: Query<Someone, Without<Despawned>>,
    npcs: Query<(&EntityLayerId, &UniqueId, &Npc), Without<Despawned>>,
    mut viewers: Query<(&mut Client, &VisibleChunkLayer, &mut TabList), Without<Despawned>>,
) {
    let refresh = server.current_tick() % PING_TICKS == 0;
    // Who is in each world, worked out once for all its viewers.
    let mut worlds: HashMap<Entity, Vec<(Uuid, Entry)>> = HashMap::new();
    for who in &people {
        let entry = Entry {
            name: who.name.0.clone(),
            display: Some(display(&who, &matches, &texts, &rewards)),
            mode: *who.mode,
            ping: who.ping.0.max(0),
            listed: true,
            skin: who.skin.map_or_else(Vec::new, |skin| skin.0.clone()),
        };
        worlds
            .entry(who.layer.0)
            .or_default()
            .push((who.uuid.0, entry));
    }
    for (layer, uuid, npc) in &npcs {
        let entry = Entry {
            name: npc.profile_name(),
            display: None,
            mode: GameMode::Survival,
            ping: 0,
            listed: false,
            skin: npc.skin.clone(),
        };
        worlds.entry(layer.0).or_default().push((uuid.0, entry));
    }
    for (mut client, layer, mut tab) in &mut viewers {
        let here = worlds.get(&layer.0).map_or(&[][..], Vec::as_slice);
        let gone: Vec<Uuid> = tab
            .entries
            .keys()
            .filter(|uuid| !here.iter().any(|(id, _)| id == *uuid))
            .copied()
            .collect();
        if !gone.is_empty() {
            for uuid in &gone {
                tab.entries.remove(uuid);
            }
            client.write_packet(&PlayerRemoveS2c {
                uuids: Cow::Borrowed(&gone),
            });
        }
        for (uuid, entry) in here {
            let old = tab.entries.get(uuid);
            let same = old.is_some_and(|old| {
                (!refresh || old.ping == entry.ping)
                    && Entry {
                        ping: entry.ping,
                        ..old.clone()
                    } == *entry
            });
            if same {
                continue;
            }
            let actions = match old {
                None => PlayerListActions::new()
                    .with_add_player(true)
                    .with_update_game_mode(true)
                    .with_update_listed(true)
                    .with_update_latency(true)
                    .with_update_display_name(true),
                Some(old) => PlayerListActions::new()
                    .with_update_game_mode(old.mode != entry.mode)
                    .with_update_latency(old.ping != entry.ping)
                    .with_update_display_name(old.display != entry.display),
            };
            let display = entry.display.clone().map(|d| Cow::Owned(d.into_text()));
            client.write_packet(&PlayerListS2c {
                actions,
                entries: Cow::Borrowed(&[PlayerListEntry {
                    player_uuid: *uuid,
                    username: &entry.name,
                    properties: Cow::Borrowed(&entry.skin),
                    chat_data: None,
                    listed: entry.listed,
                    ping: entry.ping,
                    game_mode: entry.mode,
                    display_name: display,
                }]),
            });
            tab.entries.insert(*uuid, entry.clone());
        }
    }
}

fn headers(
    texts: Res<Texts>,
    matches: Query<(&Match, Option<&MatchLog>)>,
    online: Query<(), With<Client>>,
    mut viewers: Query<(Entity, &mut Client, &Username, &Player, &mut TabList), Without<Despawned>>,
) {
    let online = online.iter().count();
    for (entity, mut client, name, player, mut tab) in &mut viewers {
        let game = player.match_id.and_then(|id| matches.get(id).ok());
        let text = match game {
            None => {
                let values: Values = &[("online", &online), ("player", &name.0)];
                let text = |say| texts.say(say, values);
                (text(Say::TabLobbyHeader), text(Say::TabLobbyFooter))
            }
            Some((game, log)) => {
                let values: Values = &[
                    ("online", &online),
                    ("player", &name.0),
                    ("mode", &game.mode.name()),
                    ("map", &game.map.title),
                    ("players", &game.roster.len()),
                ];
                let footer = match log.and_then(|log| log.of(entity)) {
                    Some(t) => {
                        let tally: Values = &[
                            ("kills", &t.kills),
                            ("final_kills", &t.final_kills),
                            ("beds", &t.beds),
                        ];
                        texts.say(Say::TabMatchFooter, &[values, tally].concat())
                    }
                    None => texts.say(Say::TabWaitingFooter, values),
                };
                (texts.say(Say::TabMatchHeader, values), footer)
            }
        };
        if tab.header != text {
            client.write_packet(&PlayerListHeaderS2c {
                header: text.0.clone().into_cow_text(),
                footer: text.1.clone().into_cow_text(),
            });
            tab.header = text;
        }
    }
}

/// Valence would list everyone for everyone.
fn take_over(list: Option<ResMut<PlayerList>>) {
    if let Some(mut list) = list {
        list.manage_clients = false;
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(PreStartup, take_over).add_systems(
        Update,
        (add_lists, entries, headers)
            .chain()
            .in_set(super::LookSet::Show),
    );
}

#[cfg(test)]
mod tests;
