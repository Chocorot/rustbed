//! What the tab list shows for each player, and the texts around it. The SDK lists
//! for each client only the players of the world it is in: the lobby or its match.

use valence::prelude::bevy_ecs::query::QueryData;
use valence::prelude::*;

use super::bots::Bot;
use super::format;
use super::matches::Match;
use super::player::{Life, Player};
use super::records::MatchLog;
use super::stats::Profile;
use super::LookSet;
use crate::config::{Rewards, Say, Texts, Values};

pub use rustgate_sdk::tab::*;

#[derive(QueryData)]
#[query_data(mutable)]
struct Someone {
    name: &'static Username,
    player: Option<&'static Player>,
    profile: Option<&'static Profile>,
    bot: Has<Bot>,
    shown: &'static mut TabName,
}

fn display(who: &SomeoneItem, matches: &Query<&Match>, texts: &Texts, rewards: &Rewards) -> String {
    let team = who.player.and_then(|player| {
        let game = matches.get(player.match_id?).ok()?;
        Some(game.base(player.team?).color)
    });
    let player = &who.name.0;
    let out = who.player.is_some_and(|p| p.life == Life::Eliminated);
    if out {
        return texts.say(Say::NameTabOut, &[("player", player)]);
    }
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

fn add(mut commands: Commands, clients: Query<Entity, Added<Client>>) {
    for client in &clients {
        let shown = (TabName(String::new()), TabTexts::default());
        commands.entity(client).insert(shown);
    }
}

fn names(
    texts: Res<Texts>,
    rewards: Res<Rewards>,
    matches: Query<&Match>,
    mut people: Query<Someone, Without<Despawned>>,
) {
    for mut who in &mut people {
        let shown = TabName(display(&who, &matches, &texts, &rewards));
        who.shown.set_if_neq(shown);
    }
}

type Viewer<'a> = (Entity, &'a Username, &'a Player, &'a mut TabTexts);

fn headers(
    texts: Res<Texts>,
    matches: Query<(&Match, Option<&MatchLog>)>,
    online: Query<(), With<Client>>,
    mut viewers: Query<Viewer, (With<Client>, Without<Despawned>)>,
) {
    let online = online.iter().count();
    for (entity, name, player, mut shown) in &mut viewers {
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
        let (header, footer) = text;
        shown.set_if_neq(TabTexts { header, footer });
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (add, names, headers)
            .chain()
            .before(TabSet)
            .in_set(LookSet::Show),
    );
}

#[cfg(test)]
mod tests;
