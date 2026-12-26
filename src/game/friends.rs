//! Friends: kept in `data/friends.json`, asked with a request to click on, and
//! told when a friend comes or goes.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use valence::prelude::*;

use super::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply, Sender,
};
use super::format;
use super::matches::Match;
use super::player::Player;
use super::timer::Timer;
use super::GameSet;
use crate::server::save::{load_json, Saver};
use crate::server::DataDir;

/// How long a request can be accepted.
const REQUEST_TICKS: i64 = 5 * 60 * 20;
const MOST_FRIENDS: usize = 200;
/// Requests that one player may have open.
const MOST_REQUESTS: usize = 10;
const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Person {
    name: String,
    friends: BTreeSet<Uuid>,
}

/// Who is whose friend. Each friendship is noted at both.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    version: u32,
    people: BTreeMap<Uuid, Person>,
}

struct Request {
    from: (Uuid, String),
    to: (Uuid, String),
    until: Timer,
    /// Kept until its time is up, so that nobody is asked again and again.
    denied: bool,
}

#[derive(Resource, Default)]
pub struct Friends {
    book: Book,
    requests: Vec<Request>,
    /// The file could not be read, so it is not written over.
    unsaved: bool,
}

impl Friends {
    fn of(&self, player: Uuid) -> impl Iterator<Item = (Uuid, &str)> + '_ {
        let person = self.book.people.get(&player);
        let friends = person.into_iter().flat_map(|person| &person.friends);
        friends.filter_map(|id| Some((*id, self.book.people.get(id)?.name.as_str())))
    }

    pub fn are(&self, one: Uuid, other: Uuid) -> bool {
        let person = self.book.people.get(&one);
        person.is_some_and(|person| person.friends.contains(&other))
    }

    fn join(&mut self, one: &(Uuid, String), other: &(Uuid, String)) {
        for (own, friend) in [(one, other), (other, one)] {
            let person = self.book.people.entry(own.0).or_default();
            person.name.clone_from(&own.1);
            person.friends.insert(friend.0);
        }
    }

    fn part(&mut self, one: Uuid, other: Uuid) {
        for (own, friend) in [(one, other), (other, one)] {
            if let Some(person) = self.book.people.get_mut(&own) {
                person.friends.remove(&friend);
            }
        }
        self.book.people.retain(|_, p| !p.friends.is_empty());
    }

    /// Takes everyone of a name out of every list. Whether there was anyone.
    fn forget(&mut self, name: &str) -> bool {
        let people = self.book.people.iter();
        let ids: Vec<_> = people
            .filter(|(_, person)| person.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            self.book.people.remove(id);
        }
        for person in self.book.people.values_mut() {
            person.friends.retain(|friend| !ids.contains(friend));
        }
        self.book.people.retain(|_, p| !p.friends.is_empty());
        self.requests.retain(|request| {
            let (from, to) = (&request.from.1, &request.to.1);
            !from.eq_ignore_ascii_case(name) && !to.eq_ignore_ascii_case(name)
        });
        !ids.is_empty()
    }
}

fn load(mut friends: ResMut<Friends>, dir: Option<Res<DataDir>>) {
    let Some(dir) = dir else {
        return;
    };
    let path = dir.friends();
    match load_json::<Book>(&path) {
        Ok(Some(book)) if book.version > VERSION => {
            friends.unsaved = true;
            let path = path.display();
            tracing::error!("{path} comes from a newer version. Friends will not be saved.");
        }
        Ok(book) => friends.book = book.unwrap_or_default(),
        Err(error) => {
            friends.unsaved = true;
            let path = path.display();
            tracing::error!("Could not read {path}: {error}. Friends will not be saved.");
        }
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Disk<'w> {
    saver: Option<Res<'w, Saver>>,
    dir: Option<Res<'w, DataDir>>,
}

impl Disk<'_> {
    fn save(&self, friends: &mut Friends) {
        friends.book.version = VERSION;
        if let (Some(saver), Some(dir), false) = (&self.saver, &self.dir, friends.unsaved) {
            saver.save_json(dir.friends(), &friends.book);
        }
    }
}

/// Everyone who is connected.
#[derive(bevy_ecs::system::SystemParam)]
struct People<'w, 's> {
    all: Query<
        'w,
        's,
        (
            Entity,
            &'static Username,
            &'static UniqueId,
            &'static Player,
        ),
        Without<Despawned>,
    >,
    matches: Query<'w, 's, &'static Match>,
}

impl People<'_, '_> {
    fn with(&self, id: Uuid) -> Option<(Entity, &Player)> {
        let mut all = self.all.iter();
        let found = all.find(|(_, _, uuid, _)| uuid.0 == id);
        found.map(|(entity, _, _, player)| (entity, player))
    }

    fn place(&self, player: &Player) -> String {
        let game = player.match_id.and_then(|id| self.matches.get(id).ok());
        match game {
            None => "in the lobby".into(),
            Some(game) if game.waiting() => format!("waiting for {}", game.mode.name()),
            Some(game) => format!("playing {}", game.mode.name()),
        }
    }
}

/// Tells friends who comes and goes, unless a line of the place they share does.
fn news(
    joined: Query<(&Username, &UniqueId, &Player), Added<Player>>,
    quit: Query<(&Username, &UniqueId, &Player), Added<Despawned>>,
    people: People,
    disk: Disk,
    mut friends: ResMut<Friends>,
    mut replies: EventWriter<Reply>,
) {
    let came = joined.iter().map(|who| (who, "§ajoined"));
    let went = quit.iter().map(|who| (who, "§cleft"));
    for ((name, uuid, player), what) in came.chain(went) {
        if !friends.book.people.contains_key(&uuid.0) {
            continue;
        }
        // They may have a new name since the last time.
        let person = &friends.book.people[&uuid.0];
        if person.name != name.0 {
            let person = friends.book.people.get_mut(&uuid.0).expect("just looked");
            person.name.clone_from(&name.0);
            disk.save(&mut friends);
        }
        for (friend, _) in friends.of(uuid.0) {
            let found = people.with(friend);
            if let Some((entity, _)) = found.filter(|(_, p)| p.match_id != player.match_id) {
                let name = format::clean(&name.0, 16);
                let text = format!("§aFriend §8> §7{name} {what}§7.");
                replies.send(Reply::to_player(entity, text));
            }
        }
    }
}

/// What a command answers in red when it does not work.
type Answer = Result<(), String>;

struct Asker {
    player: Entity,
    own: (Uuid, String),
    tick: i64,
}

impl Friends {
    fn ask(
        &mut self,
        asker: &Asker,
        name: &str,
        people: &People,
        replies: &mut EventWriter<Reply>,
    ) -> Answer {
        let shown = format::clean(name, 16);
        let mut all = people.all.iter();
        let found = all.find(|(_, other, ..)| other.0.eq_ignore_ascii_case(name));
        let (target, name, uuid, _) = found.ok_or_else(|| format!("{shown} is not online."))?;
        let (own, other) = (&asker.own, (uuid.0, name.0.clone()));
        if own.0 == other.0 {
            return Err("You cannot be your own friend.".into());
        }
        if self.are(own.0, other.0) {
            return Err(format!("{} is your friend already.", other.1));
        }
        // Asked by each other, they agree.
        if self.asked(asker, Some(&other.1)).is_ok() {
            return self.accept(asker, Some(&other.1), people, replies);
        }
        let mine = self.requests.iter().filter(|r| r.from.0 == own.0);
        if mine.clone().any(|request| request.to.0 == other.0) {
            return Err(format!("You asked {} a moment ago.", other.1));
        }
        if mine.count() >= MOST_REQUESTS {
            return Err("You have asked many players. Wait until they answer.".into());
        }
        self.room(own.0, &other)?;
        replies.send(Reply::to_player(
            asker.player,
            format!("§eYou sent a friend request to §7{}§e.", other.1),
        ));
        let minutes = REQUEST_TICKS / 1200;
        let text = format!(
            "§7{} §ewants to be your friend. You have §c{minutes} §eminutes.",
            own.1
        );
        let reply = Reply::to_player(target, text)
            .button("§a§l[ACCEPT]", format!("/friend accept {}", own.1))
            .button("§c§l[DENY]", format!("/friend deny {}", own.1));
        replies.send(reply);
        self.requests.push(Request {
            from: own.clone(),
            to: other,
            until: Timer::after(asker.tick, REQUEST_TICKS),
            denied: false,
        });
        Ok(())
    }

    /// Whether both can have one more friend.
    fn room(&self, own: Uuid, other: &(Uuid, String)) -> Answer {
        if self.of(own).count() >= MOST_FRIENDS {
            return Err(format!(
                "You have {MOST_FRIENDS} friends, which is the most."
            ));
        }
        if self.of(other.0).count() >= MOST_FRIENDS {
            return Err(format!("{} cannot have more friends.", other.1));
        }
        Ok(())
    }

    /// The newest open request to a player, from someone or from anyone.
    fn asked(&self, asker: &Asker, from: Option<&str>) -> Result<usize, String> {
        let mut requests = self.requests.iter();
        let found = requests.rposition(|request| {
            let named = from.is_none_or(|from| request.from.1.eq_ignore_ascii_case(from));
            request.to.0 == asker.own.0 && !request.denied && named
        });
        found.ok_or_else(|| "There is no such friend request.".into())
    }

    fn accept(
        &mut self,
        asker: &Asker,
        from: Option<&str>,
        people: &People,
        replies: &mut EventWriter<Reply>,
    ) -> Answer {
        let index = self.asked(asker, from)?;
        let from = self.requests[index].from.clone();
        self.room(asker.own.0, &from)?;
        self.join(&asker.own, &from);
        // Also one that went the other way.
        let pair = [asker.own.0, from.0];
        self.requests
            .retain(|r| !(pair.contains(&r.from.0) && pair.contains(&r.to.0)));
        let text = |name: &str| format!("§aYou and §7{name} §aare friends now.");
        replies.send(Reply::to_player(asker.player, text(&from.1)));
        if let Some((entity, _)) = people.with(from.0) {
            replies.send(Reply::to_player(entity, text(&asker.own.1)));
        }
        Ok(())
    }

    fn deny(
        &mut self,
        asker: &Asker,
        from: Option<&str>,
        replies: &mut EventWriter<Reply>,
    ) -> Answer {
        let index = self.asked(asker, from)?;
        let request = &mut self.requests[index];
        request.denied = true;
        // The other one is not told.
        let text = format!("§eYou denied the request of §7{}§e.", request.from.1);
        replies.send(Reply::to_player(asker.player, text));
        Ok(())
    }

    fn remove(&mut self, asker: &Asker, name: &str, replies: &mut EventWriter<Reply>) -> Answer {
        let shown = format::clean(name, 16);
        let mut friends = self.of(asker.own.0);
        let found = friends.find(|(_, other)| other.eq_ignore_ascii_case(name));
        let (id, name) = found.ok_or_else(|| format!("{shown} is not your friend."))?;
        let text = format!("§eYou removed §7{name} §efrom your friends.");
        replies.send(Reply::to_player(asker.player, text));
        drop(friends);
        self.part(asker.own.0, id);
        Ok(())
    }

    fn list(&self, asker: &Asker, people: &People, replies: &mut EventWriter<Reply>) {
        let mut online = Vec::new();
        let mut offline = Vec::new();
        for (id, name) in self.of(asker.own.0) {
            match people.with(id) {
                Some((_, player)) => {
                    let place = people.place(player);
                    online.push(format!("§a● §7{name} §eis {place}"));
                }
                None => offline.push(name),
            }
        }
        if online.is_empty() && offline.is_empty() {
            let text = "§eYou have no friends here yet. /friend <player> asks one.";
            replies.send(Reply::to_player(asker.player, text));
            return;
        }
        let title = format!("§6Friends ({})", online.len() + offline.len());
        online.sort();
        offline.sort_unstable();
        let away = (!offline.is_empty()).then(|| format!("§c● §7{}", offline.join(", ")));
        let lines = [title].into_iter().chain(online).chain(away);
        replies.send_batch(lines.map(|line| Reply::to_player(asker.player, line)));
    }
}

fn run(
    server: Res<Server>,
    mut invoked: EventReader<CommandInvoked>,
    people: People,
    disk: Disk,
    mut friends: ResMut<Friends>,
    mut replies: EventWriter<Reply>,
) {
    let tick = server.current_tick();
    if friends.requests.iter().any(|r| r.until.done(tick)) {
        friends.requests.retain(|request| !request.until.done(tick));
    }
    for command in invoked.read() {
        let name = command.args.first().map_or("", String::as_str);
        if command.name == "forget" {
            let mut online = people.all.iter();
            if online.all(|(_, n, ..)| !n.0.eq_ignore_ascii_case(name)) && friends.forget(name) {
                disk.save(&mut friends);
                let text = format!("Took {name} out of every friend list.");
                replies.send(Reply::new(command.sender, text));
            }
            continue;
        }
        if command.name != "friend" {
            continue;
        }
        let player = command.sender.player();
        let Some((player, own, uuid, _)) = player.and_then(|p| people.all.get(p).ok()) else {
            continue;
        };
        let asker = Asker {
            player,
            own: (uuid.0, own.0.clone()),
            tick,
        };
        let before = friends.book.people.get(&uuid.0).cloned();
        let other = command.args.get(1).map(String::as_str);
        let answer = match (name, other) {
            ("add", Some(name)) => friends.ask(&asker, name, &people, &mut replies),
            ("accept", from) => friends.accept(&asker, from, &people, &mut replies),
            ("deny", from) => friends.deny(&asker, from, &mut replies),
            ("remove", Some(name)) => friends.remove(&asker, name, &mut replies),
            ("list", _) => {
                friends.list(&asker, &people, &mut replies);
                Ok(())
            }
            (name, _) => friends.ask(&asker, name, &people, &mut replies),
        };
        if let Err(why) = answer {
            replies.send(Reply::error(Sender::Player(player), why));
        }
        if friends.book.people.get(&uuid.0) != before.as_ref() {
            disk.save(&mut friends);
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    let words = vec![
        ("add", Args::Player),
        ("accept", Args::MaybePlayer),
        ("deny", Args::MaybePlayer),
        ("remove", Args::Player),
        ("list", Args::Nothing),
    ];
    let args = Args::Words(words, Some(Box::new(Args::Player)));
    let spec = CommandSpec::new("friend", Permission::Player, args);
    app.init_resource::<Friends>()
        .add_command(spec.aliases(&[("f", ""), ("fl", "list")]))
        .add_systems(Startup, load)
        .add_systems(Update, run.in_set(GameSet::Act))
        .add_systems(Update, news.in_set(super::LookSet::Build));
}

#[cfg(test)]
mod tests;
