//! What players read, `texts.toml`. Every text has a name here, which says where
//! it is in the file and which values it may have. The default texts are only in
//! the file.

use std::fmt::Display;

use valence::prelude::{bevy_ecs, Resource};

use super::Mistakes;
use crate::template::Template;

/// The default texts, with comments.
pub const TEXTS_FILE: &str = include_str!("texts.toml");

/// The most lines of a text.
const LINES: usize = 20;
/// The most lines that a sidebar shows.
const SCREEN: usize = 15;
/// The longest name of the server.
const NAME: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// One line.
    One,
    /// One or more lines, which belong together.
    Lines,
    /// The lines of a sidebar.
    Screen,
    /// A title and the line under it.
    Pair,
    /// Ways to say the same, of which chance takes one.
    Any,
}

struct Entry {
    key: &'static str,
    kind: Kind,
    known: &'static [&'static str],
}

macro_rules! texts {
    ($($id:ident $key:literal $kind:ident [$($known:literal)*];)*) => {
        /// A text, by where it is in `texts.toml`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Say { $($id,)* }

        const ALL: &[Entry] = &[$(Entry {
            key: $key,
            kind: Kind::$kind,
            known: &[$($known,)*],
        },)*];
    };
}

texts! {
    Name "name" One [];
    SideTitle "sidebar.title" One [];
    SideLobby "sidebar.lobby" Screen ["date" "server" "player" "level" "xp" "xp_needed" "wins" "streak" "kills" "final_kills" "beds" "online"];
    SideWaiting "sidebar.waiting" Screen ["date" "server" "player" "map" "mode" "players" "capacity" "status"];
    SideStatusWaiting "sidebar.status_waiting" One [];
    SideStatusStarting "sidebar.status_starting" One ["seconds"];
    SideMatch "sidebar.match" Screen ["date" "server" "player" "map" "mode" "kills" "final_kills" "beds" "event" "time" "teams" "footer"];
    SideMatchMany "sidebar.match_many" Screen ["date" "server" "player" "map" "mode" "kills" "final_kills" "beds" "event" "time" "teams" "footer"];
    SideFooter "sidebar.footer" One [];
    SideSpectating "sidebar.spectating" One [];
    SideTeam "sidebar.team" One ["color" "letter" "team" "state" "you"];
    SideTeamBed "sidebar.team_bed" One [];
    SideTeamAlive "sidebar.team_alive" One ["players"];
    SideTeamOut "sidebar.team_out" One [];
    SideYou "sidebar.you" One [];
    SideResults "sidebar.results" Screen ["date" "server" "player" "map" "mode" "kills" "final_kills" "beds" "winner"];
    SideWinner "sidebar.winner" One ["team"];
    SideDraw "sidebar.draw" One [];
    StepDiamondTwo "timeline.diamond_two" One [];
    StepDiamondThree "timeline.diamond_three" One [];
    StepEmeraldTwo "timeline.emerald_two" One [];
    StepEmeraldThree "timeline.emerald_three" One [];
    StepBedsGone "timeline.beds_gone" One [];
    StepSuddenDeath "timeline.sudden_death" One [];
    StepTimeUp "timeline.time_up" One [];
    TabLobbyHeader "tab.lobby_header" Lines ["online" "player"];
    TabLobbyFooter "tab.lobby_footer" Lines ["online" "player"];
    TabMatchHeader "tab.match_header" Lines ["online" "player" "mode" "map" "players"];
    TabWaitingFooter "tab.waiting_footer" Lines ["online" "player" "mode" "map" "players"];
    TabMatchFooter "tab.match_footer" Lines ["online" "player" "mode" "map" "players" "kills" "final_kills" "beds"];
    NamePrefix "names.prefix" One ["level" "title"];
    NameLobby "names.lobby" One ["prefix" "player"];
    NameChatTeam "names.chat_team" One ["prefix" "color" "team" "player"];
    NameTabTeam "names.tab_team" One ["color" "letter" "title" "player"];
    NameTabOut "names.tab_out" One ["player"];
    NameBot "names.bot" One [];
    TitleCountdown "titles.countdown" Pair ["seconds"];
    TitleCountdownEnd "titles.countdown_end" Pair ["seconds"];
    TitleVictory "titles.victory" Pair [];
    TitleDefeat "titles.defeat" Pair [];
    TitleDraw "titles.draw" Pair [];
    TitleBedsGone "titles.beds_gone" Pair [];
    TitleSuddenDeath "titles.sudden_death" Pair [];
    TitleDied "titles.died" Pair ["seconds"];
    TitleRespawned "titles.respawned" Pair [];
    TitleDiedForGood "titles.died_for_good" Pair [];
    TitleBedDestroyed "titles.bed_destroyed" Pair [];
    TitleTrap "titles.trap" Pair ["trap"];
    HotbarTarget "hotbar.target" One ["player" "health"];
    HotbarTracking "hotbar.tracking" One ["player" "distance"];
    HotbarTrackedTeam "hotbar.tracked_team" One ["distance"];
    HotbarTrackedNobody "hotbar.tracked_nobody" One [];
    HotbarNoBuilding "hotbar.no_building" One [];
    HotbarWatching "hotbar.watching" One ["color" "team" "player" "health"];
    BossSuddenDeath "boss_bar.sudden_death" One ["time"];
    HoloTier "holograms.tier" One ["tier"];
    HoloDiamond "holograms.diamond" One [];
    HoloEmerald "holograms.emerald" One [];
    HoloSpawns "holograms.spawns" One ["seconds"];
    HoloChest "holograms.chest" Lines [];
    BoardWins "boards.wins" One [];
    BoardFinalKills "boards.final_kills" One [];
    BoardLevel "boards.level" One [];
    BoardBeds "boards.beds" One [];
    BoardKills "boards.kills" One [];
    BoardPlace "boards.place" One ["place" "player" "value"];
    BoardEmptyPlace "boards.empty_place" One ["place"];
    BoardOwn "boards.own" Lines ["player" "level" "wins" "kills" "final_kills" "beds"];
    ChatLine "chat.line" One ["tag" "name" "message"];
    ChatTagTeam "chat.tag_team" One [];
    ChatTagShout "chat.tag_shout" One [];
    ChatTagSpectator "chat.tag_spectator" One [];
    ChatParty "chat.party" One ["name" "message"];
    ChatPrivateTo "chat.private_to" One ["name" "message"];
    ChatPrivateFrom "chat.private_from" One ["name" "message"];
    ChatSaidAlready "chat.said_already" One [];
    ChatTooQuick "chat.too_quick" One [];
    ChatShoutOnlyTeams "chat.shout_only_teams" One [];
    ChatShoutWait "chat.shout_wait" One ["seconds"];
    MsgJoinedLobby "messages.joined_lobby" Lines ["player"];
    MsgLeftServer "messages.left_server" Lines ["player"];
    MsgJoinedMatch "messages.joined_match" Lines ["player" "players" "capacity"];
    MsgLeftQueue "messages.left_queue" Lines ["player"];
    MsgLeftMatch "messages.left_match" Lines ["player"];
    MsgDisconnected "messages.disconnected" Lines ["player"];
    MsgRejoined "messages.rejoined" Lines ["player"];
    MsgStartCancelled "messages.start_cancelled" Lines [];
    MsgStarting "messages.starting" Lines ["seconds"];
    MsgRejoin "messages.rejoin" Lines ["seconds"];
    MsgBedDestroyed "messages.bed_destroyed" Lines ["team" "player" "how"];
    MsgBedWays "messages.bed_ways" Any [];
    MsgTeamEliminated "messages.team_eliminated" Lines ["team"];
    MsgDiamondTwo "messages.diamond_two" Lines [];
    MsgDiamondThree "messages.diamond_three" Lines [];
    MsgEmeraldTwo "messages.emerald_two" Lines [];
    MsgEmeraldThree "messages.emerald_three" Lines [];
    MsgBedsGone "messages.beds_gone" Lines [];
    MsgSuddenDeath "messages.sudden_death" Lines [];
    MsgTimeUp "messages.time_up" Lines [];
    MsgPurchased "messages.purchased" Lines ["item"];
    MsgCannotAfford "messages.cannot_afford" Lines ["currency" "amount"];
    MsgNoSuchItem "messages.no_such_item" Lines [];
    MsgTooFar "messages.too_far" Lines [];
    MsgAlreadyOwned "messages.already_owned" Lines [];
    MsgNoRoom "messages.no_room" Lines [];
    MsgChestLocked "messages.chest_locked" Lines ["team"];
    ResultLines "results.lines" Lines ["result" "killers"];
    ResultWon "results.won" One ["team"];
    ResultAllOut "results.all_out" One [];
    ResultTimeUp "results.time_up" One [];
    ResultKiller "results.killer" One ["place" "player" "kills"];
    RewardXp "rewards.xp" Lines ["xp"];
    RewardFirstWin "rewards.first_win" Lines ["xp"];
    RewardChallenge "rewards.challenge" Lines ["challenge" "xp"];
    RewardLevel "rewards.level" Lines ["level"];
    RewardTitle "rewards.title" Lines ["title" "id"];
    DeathMeleeBy "deaths.melee_by" Any ["player" "killer"];
    DeathMelee "deaths.melee" Any ["player"];
    DeathVoidBy "deaths.void_by" Any ["player" "killer"];
    DeathVoid "deaths.void" Any ["player"];
    DeathFallBy "deaths.fall_by" Any ["player" "killer"];
    DeathFall "deaths.fall" Any ["player"];
    DeathShotBy "deaths.shot_by" Any ["player" "killer"];
    DeathShot "deaths.shot" Any ["player"];
    DeathMobBy "deaths.mob_by" Any ["player" "killer"];
    DeathMob "deaths.mob" Any ["player"];
    DeathExplosionBy "deaths.explosion_by" Any ["player" "killer"];
    DeathExplosion "deaths.explosion" Any ["player"];
    DeathFireBy "deaths.fire_by" Any ["player" "killer"];
    DeathFire "deaths.fire" Any ["player"];
    DeathSmite "deaths.smite" Any ["player"];
    DeathDragon "deaths.dragon" Any ["player"];
    DeathFinalKill "deaths.final_kill" One [];
}

/// Texts that are gone. An older file may still have them.
const RETIRED: [&str; 4] = [
    "titles.start",
    "titles.final_kill",
    "titles.team_eliminated",
    "holograms.bed",
];

/// Values for the braces of a text.
pub type Values<'a> = &'a [(&'a str, &'a dyn Display)];

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Texts(Vec<Vec<Template>>);

impl Default for Texts {
    fn default() -> Self {
        let file = TEXTS_FILE.parse().expect("the default texts can be read");
        let mut errors = Vec::new();
        let list = ALL.iter().map(|entry| {
            let value = find(&file, entry.key).expect("a default for each text");
            read(entry, value, &mut errors)
        });
        let list = list.collect();
        assert!(errors.is_empty(), "the default texts: {errors:?}");
        Self(list)
    }
}

fn find<'a>(file: &'a toml::Table, key: &str) -> Option<&'a toml::Value> {
    match key.split_once('.') {
        Some((section, name)) => file.get(section)?.as_table()?.get(name),
        None => file.get(key),
    }
}

fn read(entry: &Entry, value: &toml::Value, errors: &mut Mistakes) -> Vec<Template> {
    let key = entry.key;
    let mut line = |key: String, value: &toml::Value| {
        let text = value
            .as_str()
            .ok_or_else(|| "a text must be in quotes".into());
        match text.and_then(|text| Template::new(text, entry.known)) {
            Ok(template) => Some(template),
            Err(why) => {
                errors.push((key, format!("is wrong: {why}.")));
                None
            }
        }
    };
    let lines: Vec<_> = match value {
        toml::Value::Array(list) if entry.kind != Kind::One => (0..)
            .zip(list)
            .filter_map(|(index, value): (usize, _)| line(format!("{key}.{index}"), value))
            .collect(),
        value => line(key.to_owned(), value).into_iter().collect(),
    };
    let count = value.as_array().map_or(1, Vec::len);
    let why = match entry.kind {
        Kind::Pair if count != 2 => "must be a list of two: the title and the line under it.",
        Kind::Any if count == 0 => "must have at least one text.",
        Kind::Screen if count > SCREEN => "must have at most 15 lines, which is all that fits.",
        _ if count > LINES => "must have at most 20 lines.",
        _ if key == "name" => {
            let name = value.as_str().unwrap_or("Rustbed");
            if !name.trim().is_empty() && name.chars().count() <= NAME {
                return lines;
            }
            "must have 1 to 64 letters."
        }
        _ => return lines,
    };
    errors.push((key.to_owned(), why.to_owned()));
    lines
}

impl Texts {
    /// The texts of a file. What it leaves out is as in the default one. With
    /// errors the result is not to be used.
    pub fn build(file: &toml::Table, errors: &mut Mistakes) -> Self {
        let mut texts = Self::default();
        for (entry, text) in ALL.iter().zip(&mut texts.0) {
            if let Some(value) = find(file, entry.key) {
                *text = read(entry, value, errors);
            }
        }
        let unknown = |key: &str| ALL.iter().all(|entry| entry.key != key);
        for (section, value) in file {
            let start = format!("{section}.");
            match value {
                toml::Value::Table(names) if ALL.iter().any(|e| e.key.starts_with(&start)) => {
                    for name in names.keys() {
                        let key = format!("{section}.{name}");
                        if unknown(&key) && !RETIRED.contains(&key.as_str()) {
                            errors.push((key, "is no text. Check the spelling.".to_owned()));
                        }
                    }
                }
                _ if unknown(section) => {
                    let message = "is no section here. Check the spelling.".to_owned();
                    errors.push((section.clone(), message));
                }
                _ => {}
            }
        }
        texts
    }

    /// The text as it was written, line by line.
    pub fn templates(&self, say: Say) -> &[Template] {
        &self.0[say as usize]
    }

    /// One line of a text with its values.
    pub fn fill(template: &Template, values: Values) -> String {
        template.fill(|name| {
            let value = values.iter().find(|(known, _)| *known == name);
            debug_assert!(value.is_some(), "no value for {name}");
            value.map_or_else(String::new, |(_, value)| value.to_string())
        })
    }

    pub fn lines(&self, say: Say, values: Values) -> Vec<String> {
        let known = ALL[say as usize].known;
        debug_assert!(
            known
                .iter()
                .all(|name| values.iter().any(|(value, _)| value == name)),
            "{say:?} needs {known:?}"
        );
        let templates = self.templates(say).iter();
        templates.map(|line| Self::fill(line, values)).collect()
    }

    /// The whole text. Several lines stand under each other.
    pub fn say(&self, say: Say, values: Values) -> String {
        self.lines(say, values).join("\n")
    }

    /// A title and the line under it.
    pub fn pair(&self, say: Say, values: Values) -> (String, String) {
        let mut lines = self.lines(say, values).into_iter();
        let mut next = || lines.next().unwrap_or_default();
        (next(), next())
    }

    /// One of the ways to say something. Any number picks one.
    pub fn pick(&self, say: Say, number: usize, values: Values) -> String {
        let ways = self.templates(say);
        ways.get(number % ways.len().max(1))
            .map_or_else(String::new, |way| Self::fill(way, values))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(text: &str) -> (Texts, Mistakes) {
        let mut errors = Vec::new();
        let texts = Texts::build(&text.parse().unwrap(), &mut errors);
        (texts, errors)
    }

    #[test]
    fn the_default_file_has_every_text_and_nothing_else() {
        let (texts, errors) = build(TEXTS_FILE);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(texts, Texts::default());
        assert_eq!(build("").0, texts);
        assert_eq!(texts.say(Say::Name, &[]), "Rustbed");
    }

    #[test]
    fn own_texts_are_used_and_mistakes_named() {
        let (texts, errors) = build(
            "[messages]\njoined_lobby = \"&a+ {player}\"\nleft_server = \"\"\n\
             [deaths]\nvoid = [\"a\", \"b {player}\"]",
        );
        assert!(errors.is_empty(), "{errors:?}");
        let who: Values = &[("player", &"&aMe {x}")];
        // What a player is called never becomes a color or a value.
        assert_eq!(texts.say(Say::MsgJoinedLobby, who), "§a+ &aMe {x}");
        assert_eq!(texts.say(Say::MsgLeftServer, who), "");
        assert_eq!(texts.pick(Say::DeathVoid, 3, who), "b &aMe {x}");
        let old = "[titles]\nfinal_kill = [\" \", \"FINAL KILL!\"]";
        assert_eq!(build(old), (Texts::default(), Vec::new()));
        for (text, key) in [
            ("nme = \"x\"", "nme"),
            ("name = \"\"", "name"),
            ("[message]\na = \"x\"", "message"),
            ("[messages]\nhello = \"x\"", "messages.hello"),
            ("[messages]\npurchased = 3", "messages.purchased"),
            ("[messages]\npurchased = \"{itm}\"", "messages.purchased"),
            ("[titles]\ndraw = [\"x\"]", "titles.draw"),
            ("[titles]\ndraw = \"x\"", "titles.draw"),
            ("[titles]\ndraw = [\"x\", \"{y}\"]", "titles.draw.1"),
            ("[deaths]\nvoid = []", "deaths.void"),
            ("[sidebar]\ntitle = [\"x\"]", "sidebar.title"),
        ] {
            let errors = build(text).1;
            assert!(errors.iter().any(|(k, _)| k == key), "{text}: {errors:?}");
        }
        let long = format!("[sidebar]\nlobby = [{}]", "\"\",".repeat(16));
        assert_eq!(build(&long).1[0].0, "sidebar.lobby");
    }
}
