//! The commands that change a lobby or a map in game: characters, texts, boards,
//! where players arrive, and which map is the lobby.
//!
//! A command changes the text of the `places.toml` and reads it as a reload
//! would. Only if it is right is it saved and shown.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use toml_edit::DocumentMut;
use valence::prelude::*;
use valence::protocol::profile::Property;

use super::folder::{DataDir, SETTINGS_NAME};
use super::save::Saver;
use crate::arena::Mode;
use crate::config::{Gameplay, Settings};
use crate::game::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply, Sender,
};
use crate::game::lobby::NewLobby;
use crate::game::matches::{Maps, Match};
use crate::game::player::Player;
use crate::game::scenery::Scenery;
use crate::game::signals::Reloaded;
use crate::game::GameSet;
use crate::maps::places::{self, Places, Shows, Skin, Spot, KEEPERS};
use crate::maps::{self, Draft, Lobby, MapsDir};
use crate::net::skin_of;

/// How far above the feet of an admin the lowest line of a text or board starts.
const TEXT_LIFT: f64 = 1.5;

/// What a lookup found: a signed skin, nobody of that name, or why it failed.
type Found = Result<Option<Property>, String>;

struct Question {
    map: String,
    id: String,
    name: String,
    /// Who hears of it. Without one it is from a file.
    asker: Option<Sender>,
}

/// Asks for the skins of players on a thread of its own.
#[derive(Resource)]
pub struct Skins {
    questions: mpsc::Sender<Question>,
    answers: Mutex<Receiver<(Question, Found)>>,
    /// Those that the files named, so that each is asked for once.
    asked: HashSet<(String, String, String)>,
}

impl Skins {
    pub fn new(lookup: impl Fn(&str) -> Found + Send + 'static) -> Self {
        let (questions, wanted) = mpsc::channel::<Question>();
        let (answer, answers) = mpsc::channel();
        std::thread::spawn(move || {
            for question in wanted {
                let found = lookup(&question.name);
                if answer.send((question, found)).is_err() {
                    return;
                }
            }
        });
        Self {
            questions,
            answers: Mutex::new(answers),
            asked: HashSet::new(),
        }
    }
}

/// All that a change of a world touches.
#[derive(bevy_ecs::system::SystemParam)]
struct Worlds<'w, 's> {
    dir: Option<Res<'w, MapsDir>>,
    saver: Res<'w, Saver>,
    lobby: ResMut<'w, Lobby>,
    maps: ResMut<'w, Maps>,
    matches: Query<'w, 's, (&'static Match, &'static mut Scenery), Without<Despawned>>,
}

impl Worlds<'_, '_> {
    /// What stands in the lobby or in a match map.
    fn places(&self, map: &str) -> Option<&Places> {
        if self.lobby.name == map {
            return Some(&self.lobby.places);
        }
        let found = self.maps.0.iter().find(|one| one.name == map);
        found.map(|map| &map.places)
    }

    /// Changes the file of a map, saves it and shows what is new.
    fn change(
        &mut self,
        map: &str,
        change: impl FnOnce(&mut Draft) -> Result<(), String>,
    ) -> Result<(), String> {
        let dir = self.dir.as_ref().ok_or("There is no maps folder.")?;
        let path = maps::folder_of(dir, map)?.join(places::NAME);
        self.saver.flush();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.places(map).cloned().unwrap_or_default().write()
            }
            Err(error) => return Err(format!("Cannot read {}: {error}.", path.display())),
        };
        let mut draft = Draft::open(&text).map_err(|wrong| {
            let wrong = wrong.join("\n");
            format!("maps/{map}/{wrong}\nCorrect this and use /reload first.")
        })?;
        change(&mut draft).map_err(sentence)?;
        let (text, places) = draft.close().map_err(sentence)?;
        self.saver.save(path, text.into_bytes());
        if self.lobby.name == map {
            self.lobby.set_places(places);
            return Ok(());
        }
        for one in self.maps.0.iter_mut().filter(|one| one.name == map) {
            Arc::make_mut(one).places = places.clone();
        }
        for (game, mut scenery) in &mut self.matches {
            if game.map.name == map {
                scenery.0 = places.clone();
            }
        }
        Ok(())
    }
}

fn sentence(what: String) -> String {
    let mut letters = what.chars();
    let first = letters.next().map(|c| c.to_ascii_uppercase());
    let what: String = first.into_iter().chain(letters).collect();
    format!("{}.", what.trim_end_matches('.'))
}

/// The middle of the block that someone stands in.
fn middle(at: DVec3) -> DVec3 {
    let height = (at.y * 100.0).round() / 100.0;
    DVec3::new(at.x.floor() + 0.5, height, at.z.floor() + 0.5)
}

fn short(at: DVec3) -> String {
    format!("{} {} {}", at.x, at.y, at.z)
}

/// What a click does, as TOML, from the words of a command.
fn click(words: &[String]) -> Option<String> {
    let rest = words.get(1..).unwrap_or_default().join(" ");
    match words.first()?.to_ascii_lowercase().as_str() {
        "none" => None,
        word @ ("shop" | "upgrades") => Some(format!("\"{word}\"")),
        word => Some(format!("{{ {word} = {} }}", toml_edit::Value::from(rest))),
    }
}

fn list(kind: &str, places: &Places) -> Vec<String> {
    let lines: Vec<_> = match kind {
        "npc" => places
            .npcs
            .iter()
            .map(|npc| {
                let click = npc.click.toml().unwrap_or_else(|| "nothing".into());
                let (at, skin) = (short(npc.spot.at), npc.skin.word());
                format!("§e{} §7at {at}, skin {skin}, click: {click}", npc.id)
            })
            .collect(),
        "text" => places
            .texts
            .iter()
            .map(|text| {
                let first = text.lines.first().map_or("", |line| line.source());
                format!("§e{} §7at {}: {first}", text.id, short(text.at))
            })
            .collect(),
        _ => places
            .boards
            .iter()
            .map(|board| {
                let (at, shows) = (short(board.at), board.shows.word());
                format!("§e{} §7at {at}: {shows}", board.id)
            })
            .collect(),
    };
    if lines.is_empty() {
        return vec![format!("There is no {kind} here. Try /{kind} create.")];
    }
    lines
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn edit(
    mut invoked: EventReader<CommandInvoked>,
    mut worlds: Worlds,
    skins: Res<Skins>,
    players: Query<(&Player, &Position, &Look), Without<Despawned>>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read() {
        let kind = command.name;
        if !["npc", "text", "board", "setspawn"].contains(&kind) {
            continue;
        }
        let sender = command.sender;
        let who = sender.player().and_then(|player| players.get(player).ok());
        // The console works on the lobby.
        let game = who.and_then(|(player, ..)| player.match_id);
        let game = game.and_then(|id| worlds.matches.get(id).ok());
        let map = match game {
            Some((game, _)) => game.map.name.clone(),
            None => worlds.lobby.name.clone(),
        };
        let words = &command.args;
        let part = |index: usize| words.get(index).map_or("", String::as_str);
        let (action, id) = (part(0), part(1).to_ascii_lowercase());
        let id = id.as_str();
        if action == "list" {
            let none = Places::default();
            let lines = list(kind, worlds.places(&map).unwrap_or(&none));
            replies.send_batch(lines.into_iter().map(|line| Reply::new(sender, line)));
            continue;
        }
        let here = who.map(|(_, at, look)| Spot {
            at: middle(at.0),
            yaw: look.yaw.rem_euclid(360.0).round() % 360.0,
        });
        let placing = matches!(action, "create" | "move") || kind == "setspawn";
        let Some(here) = here.or((!placing).then_some(Spot {
            at: DVec3::ZERO,
            yaw: 0.0,
        })) else {
            let text = "Only a player can do this, as it uses the place where you stand.";
            replies.send(Reply::error(sender, text));
            continue;
        };
        let above = here.at + DVec3::Y * if kind == "npc" { 0.0 } else { TEXT_LIFT };
        let keeper = KEEPERS.iter().position(|one| *one == id);
        let keeper = keeper.filter(|_| kind == "npc" && game.is_some());
        if keeper.is_some() && matches!(action, "create" | "move" | "click") {
            let text = "The signs of the map place the shopkeepers. Only their skin and lines \
                        can be changed.";
            replies.send(Reply::error(sender, text));
            continue;
        }
        let present: Vec<String> = match keeper {
            Some(index) => {
                let looks = worlds
                    .places(&map)
                    .map(|places| places.keepers[index].clone());
                let lines = looks.unwrap_or_default().lines(index == 1);
                lines.iter().map(|line| line.source().to_owned()).collect()
            }
            None => Vec::new(),
        };
        // The keepers have an entry only once their look was changed.
        let entry = |draft: &mut Draft| match keeper.is_some() && !draft.has(kind, id)? {
            true => draft.add(kind, id),
            false => Ok(()),
        };
        let done = match (kind, action) {
            ("setspawn", _) if game.is_some() => {
                Err("Players arrive in the lobby. Use this there.".into())
            }
            ("setspawn", _) => worlds
                .change(&map, |draft| {
                    draft.spawn(here);
                    Ok(())
                })
                .map(|()| format!("Players now arrive at {}.", short(here.at))),
            (_, "create") => worlds
                .change(&map, |draft| {
                    draft.add(kind, id)?;
                    draft.put(kind, id, above)?;
                    match kind {
                        "npc" => {
                            draft.turn(id, here.yaw)?;
                            draft.word(kind, id, "skin", "default:0")?;
                            draft.line(kind, id, 1, Some(&format!("&e{id}")), &[])
                        }
                        "text" => draft.line(kind, id, 1, Some(&words[2..].join(" ")), &[]),
                        _ => draft.word(kind, id, "shows", &part(2).to_ascii_lowercase()),
                    }
                })
                .map(|()| match kind {
                    "npc" => format!(
                        "Made the npc {id}. Next: /npc skin {id} <player>, /npc line {id} 1 <text>, \
                         /npc click {id} <action>."
                    ),
                    _ => format!("Made the {kind} {id}."),
                }),
            (_, "remove") => worlds
                .change(&map, |draft| draft.remove(kind, id))
                .map(|()| format!("Removed the {kind} {id}.")),
            (_, "move") => worlds
                .change(&map, |draft| {
                    draft.put(kind, id, above)?;
                    match kind {
                        "npc" => draft.turn(id, here.yaw),
                        _ => Ok(()),
                    }
                })
                .map(|()| format!("Moved the {kind} {id} to {}.", short(above))),
            (_, "line") => {
                let text = words[3..].join(" ");
                let text = (text != "-").then_some(text.as_str());
                let number = part(2).parse().unwrap_or(0);
                worlds
                    .change(&map, |draft| {
                        entry(draft)?;
                        draft.line(kind, id, number, text, &present)
                    })
                    .map(|()| format!("Changed the {kind} {id}."))
            }
            ("npc", "click") => {
                let click = click(&words[2..]);
                worlds
                    .change(&map, |draft| draft.click(id, click.as_deref()))
                    .map(|()| format!("Changed what a click on {id} does."))
            }
            ("npc", "skin") => match places::parse_skin(part(2), None) {
                Err(wrong) => Err(sentence(wrong)),
                Ok(Skin::Default(_)) => worlds
                    .change(&map, |draft| {
                        entry(draft)?;
                        draft.skin(id, part(2), None)
                    })
                    .map(|()| format!("Changed the skin of {id}.")),
                Ok(Skin::Player { name, .. }) => {
                    let known = |places: &Places| places.npcs.iter().any(|npc| npc.id == id);
                    if keeper.is_some() || worlds.places(&map).is_some_and(known) {
                        let text = format!("Looking up the skin of {name}.");
                        let _ = skins.questions.send(Question {
                            map,
                            id: id.to_owned(),
                            name,
                            asker: Some(sender),
                        });
                        Ok(text)
                    } else {
                        Err(format!("There is no npc {id} here. See /npc list."))
                    }
                }
            },
            _ => continue,
        };
        replies.send(match done {
            Ok(text) => Reply::new(sender, text),
            Err(text) => Reply::error(sender, text),
        });
    }
}

/// Asks for the skins that a file names but does not have yet.
fn ask_for_skins(
    mut skins: ResMut<Skins>,
    mut reloaded: EventReader<Reloaded>,
    lobby: Res<Lobby>,
    maps: Res<Maps>,
) {
    if reloaded.read().count() > 0 {
        // The host may have waited for Mojang to answer again.
        skins.asked.clear();
    } else if !lobby.is_changed() && !maps.is_changed() {
        return;
    }
    let all = maps.0.iter().map(|map| (&map.name, &map.places));
    for (map, places) in all.chain([(&lobby.name, &lobby.places)]) {
        let npcs = places.npcs.iter().map(|npc| (npc.id.as_str(), &npc.skin));
        let keepers = KEEPERS.into_iter().zip(&places.keepers);
        let keepers = keepers.filter_map(|(id, keeper)| Some((id, keeper.skin.as_ref()?)));
        for (id, skin) in npcs.chain(keepers) {
            let Skin::Player {
                name,
                texture: None,
            } = skin
            else {
                continue;
            };
            let key = (map.clone(), id.to_owned(), name.clone());
            if skins.asked.insert(key) {
                let _ = skins.questions.send(Question {
                    map: map.clone(),
                    id: id.to_owned(),
                    name: name.clone(),
                    asker: None,
                });
            }
        }
    }
}

/// Puts a skin that was found into the file.
fn dress(skins: Res<Skins>, mut worlds: Worlds, mut replies: EventWriter<Reply>) {
    let answers: Vec<_> = skins.answers.lock().unwrap().try_iter().collect();
    for (question, found) in answers {
        let Question {
            map,
            id,
            name,
            asker,
        } = question;
        let texture = match found {
            Ok(Some(texture)) => Ok(texture),
            Ok(None) => Err(format!("There is no player called {name}.")),
            Err(why) => Err(format!("Could not get the skin of {name}: {why}.")),
        };
        let done = texture.and_then(|texture| {
            worlds.change(&map, |draft| {
                if KEEPERS.contains(&id.as_str()) && !draft.has("npc", &id)? {
                    draft.add("npc", &id)?;
                }
                draft.skin(&id, &name, Some(&texture))
            })
        });
        match (done, asker) {
            (Ok(()), Some(asker)) => {
                replies.send(Reply::new(asker, format!("{id} now looks like {name}.")));
            }
            (Ok(()), None) => tracing::info!("{id} in {map} now looks like {name}"),
            (Err(why), Some(asker)) => {
                let text = format!("{why} {id} keeps the skin it had.");
                replies.send(Reply::error(asker, text));
            }
            (Err(why), None) => {
                tracing::warn!("{why} {id} in {map} has a default skin. Use reload to try again.");
            }
        }
    }
}

/// Writes the name of the lobby into `config.toml`, whose comments stay.
fn save_choice(dir: &DataDir, saver: &Saver, name: &str) -> Result<(), String> {
    let path = dir.file(SETTINGS_NAME);
    let cannot = |why: String| format!("Cannot save this in {SETTINGS_NAME}: {why}.");
    let text = std::fs::read_to_string(&path).map_err(|error| cannot(error.to_string()))?;
    let mut document: DocumentMut = text
        .parse()
        .map_err(|_| cannot("it has a mistake. See /reload".into()))?;
    let mut new = toml_edit::Value::from(name);
    if let Some(old) = document.get("lobby").and_then(|old| old.as_value()) {
        *new.decor_mut() = old.decor().clone();
    }
    document["lobby"] = toml_edit::Item::Value(new);
    saver.save(path, document.to_string().into_bytes());
    Ok(())
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn choose_lobby(
    mut invoked: EventReader<CommandInvoked>,
    maps_dir: Option<Res<MapsDir>>,
    dir: Res<DataDir>,
    saver: Res<Saver>,
    gameplay: Res<Gameplay>,
    lobby: Res<Lobby>,
    mut settings: ResMut<Settings>,
    mut maps: ResMut<Maps>,
    mut lobbies: EventWriter<NewLobby>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|c| c.name == "setlobby") {
        let name = command.args.first().map_or("", String::as_str);
        let rates = &gameplay.generators;
        let done = (|| {
            let maps_dir = maps_dir.as_ref().ok_or("There is no maps folder.")?;
            if name == lobby.name {
                return Err(format!("{name} is the lobby already."));
            }
            let report = maps::load_one(maps_dir, name, rates, name)?;
            let lines = report.lines().join("\n");
            let new = report.lobby.ok_or(lines)?;
            save_choice(&dir, &saver, name)?;
            settings.lobby = name.to_owned();
            // One that was a match map can be played again, the new one cannot.
            maps.0.retain(|map| map.name != name);
            if let Ok(old) = maps::load_one(maps_dir, &lobby.name, rates, name) {
                maps.0.extend(old.map);
            }
            lobbies.send(NewLobby(new));
            Ok(format!(
                "{name} is the lobby now. Stand where players should arrive and use /setspawn."
            ))
        })();
        replies.send(match done {
            Ok(text) => Reply::new(command.sender, text),
            Err(text) => Reply::error(command.sender, text),
        });
    }
}

fn register(app: &mut App) {
    let admin = |name, args| CommandSpec::new(name, Permission::Admin, args);
    let id = |rest| Args::Then("id", Box::new(rest));
    let line = || id(Args::Then("number", Box::new(Args::Text("text or -"))));
    let modes = || {
        Args::OneOf(
            "mode",
            Mode::all().iter().map(|mode| mode.short()).collect(),
        )
    };
    let alone = Mode::all().iter().filter(|mode| mode.team_size() == 1);
    let alone = Args::OneOf("mode", alone.map(|mode| mode.short()).collect());
    let clicks = Args::Words(
        vec![
            ("none", Args::Nothing),
            ("play", modes()),
            ("maps", modes()),
            ("bots", alone),
            ("command", Args::Text("command")),
            ("message", Args::Text("message")),
            ("shop", Args::Nothing),
            ("upgrades", Args::Nothing),
        ],
        None,
    );
    let boards = Shows::ALL.iter().map(|(word, _)| *word).collect();
    let common = |create: Args| {
        vec![
            ("create", create),
            ("remove", Args::Word("id")),
            ("move", Args::Word("id")),
            ("list", Args::Nothing),
        ]
    };
    let mut npc = common(Args::Word("id"));
    npc.push(("skin", id(Args::Word("player"))));
    npc.push(("line", line()));
    npc.push(("click", id(clicks)));
    let mut text = common(id(Args::Text("text")));
    text.push(("line", line()));
    let board = common(id(Args::OneOf("what", boards)));
    for spec in [
        admin("npc", Args::Words(npc, None)),
        admin("text", Args::Words(text, None)),
        admin("board", Args::Words(board, None)),
        admin("setspawn", Args::Nothing),
        admin("setlobby", Args::Word("map")),
    ] {
        app.add_command(spec);
    }
}

pub(super) fn plugin(app: &mut App) {
    register(app);
    let lookup = |name: &str| skin_of(name).map_err(|_| "Mojang did not answer".to_owned());
    app.insert_resource(Skins::new(lookup)).add_systems(
        Update,
        (ask_for_skins, dress, edit, choose_lobby)
            .chain()
            .in_set(GameSet::Act),
    );
}

#[cfg(test)]
mod tests;
