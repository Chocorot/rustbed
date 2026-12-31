//! `places.toml`, in the folder of a map or the lobby: the characters, floating
//! texts and leaderboards that a host put there. In a lobby it also says where
//! players arrive.
//!
//! It is written once if it is missing: for a lobby from the signs in its world,
//! so that nothing moves, and after that the file decides.

use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use toml::Spanned;
use valence::prelude::*;
use valence::protocol::profile::Property;

use super::files::Files;
use crate::arena::Mode;
use crate::map::Region;
use crate::template::Template;

pub const NAME: &str = "places.toml";
/// How far the lowest line of a board is above the sign that marks it.
pub const LIFT: f64 = 0.5;

/// The values that a floating text may have: those that are the same for all
/// who see it, and those of the player who looks.
pub const SHARED: &[&str] = &["online", "players", "players:", "players:bots", "map"];
pub const PERSONAL: &[&str] = &["player", "level", "wins", "final_kills", "beds", "kills"];
/// The values in what a click says or runs.
const CLICKED: &[&str] = &["player"];

/// The default skins that new releases have.
const SKINS: u32 = 18;
const MOST_LINES: usize = 16;
const MOST_OF_A_KIND: usize = 64;
/// How far from the middle something may stand.
const FARTHEST: f64 = 30_000.0;
/// The most lines of players on a board.
pub const MOST_PLACES: usize = 20;

/// The ids that mean the keepers at every base of a match map.
pub const KEEPERS: [&str; 2] = ["shop", "upgrades"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: DVec3,
    pub yaw: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Skin {
    /// One of the game's own.
    Default(u32),
    /// The skin that a player had when it was looked up, or none yet.
    Player {
        name: String,
        texture: Option<Property>,
    },
}

/// What a right click on a character does.
#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    Nothing,
    /// Opens the small menu of a mode.
    Play(Mode),
    /// Opens the maps of a mode.
    Maps(Mode),
    /// Opens the menu of a match against bots.
    Bots(Mode),
    /// Runs a command as the player who clicked, with their rights.
    Command(Template),
    Message(Template),
    Shop,
    Upgrades,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NpcPlace {
    pub id: String,
    pub spot: Spot,
    pub skin: Skin,
    pub lines: Vec<Template>,
    pub click: Click,
}

/// The look of the keepers, where a file changes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keeper {
    pub skin: Option<Skin>,
    pub lines: Option<Vec<Template>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextPlace {
    pub id: String,
    /// Where the lowest line is.
    pub at: DVec3,
    pub lines: Vec<Template>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shows {
    Wins,
    FinalKills,
    Level,
    Beds,
    Kills,
    /// The numbers of whoever looks.
    Own,
}

impl Shows {
    pub const ALL: [(&'static str, Self); 6] = [
        ("wins", Self::Wins),
        ("final_kills", Self::FinalKills),
        ("level", Self::Level),
        ("beds", Self::Beds),
        ("kills", Self::Kills),
        ("own", Self::Own),
    ];

    pub fn word(self) -> &'static str {
        let mut all = Self::ALL.iter();
        all.find(|(_, shows)| *shows == self)
            .map_or("", |one| one.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoardPlace {
    pub id: String,
    /// Where the lowest line is.
    pub at: DVec3,
    pub shows: Shows,
    pub places: usize,
}

/// Blocks that take whoever walks into them to another place of the lobby.
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    pub id: String,
    pub blocks: Region,
    pub leads: Spot,
}

impl Gate {
    /// Whether a player with their feet here touches it.
    pub fn touches(&self, feet: DVec3) -> bool {
        /// Half as wide as a player.
        const WIDE: f64 = 0.3;
        let (min, max) = (self.blocks.min, self.blocks.max);
        let across = |at: f64, min: i32, max: i32| {
            at + WIDE > f64::from(min) && at - WIDE < f64::from(max) + 1.0
        };
        across(feet.x, min.x, max.x)
            && across(feet.z, min.z, max.z)
            && (f64::from(min.y)..f64::from(max.y) + 1.0).contains(&feet.y)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    /// Where players arrive, in a lobby.
    pub spawn: Option<Spot>,
    pub npcs: Vec<NpcPlace>,
    /// The item shop, then the upgrades.
    pub keepers: [Keeper; 2],
    pub texts: Vec<TextPlace>,
    pub boards: Vec<BoardPlace>,
    /// Only in a lobby.
    pub gates: Vec<Gate>,
}

fn text(source: &str) -> Template {
    Template::own(source, SHARED)
}

impl NpcPlace {
    /// A guide to a mode, as the signs of a lobby make it.
    pub fn guide(mode: Mode, at: DVec3, yaw: f32) -> Self {
        let mut modes = Mode::all().iter();
        let index = modes.position(|one| *one == mode).unwrap_or(0);
        Self {
            id: mode.short().into(),
            spot: Spot { at, yaw },
            // Sunny, Noor and others on new releases; Steve or Alex on old ones.
            skin: Skin::Default(10 + 2 * index as u32 % 8),
            lines: vec![
                text("&e&lCLICK TO PLAY"),
                text(&format!("&bBed Wars {}", mode.name())),
                text(&format!("&e{{players:{}}} Players", mode.short())),
            ],
            click: Click::Play(mode),
        }
    }

    /// The guide to matches against bots.
    pub fn for_bots(mode: Mode, at: DVec3, yaw: f32) -> Self {
        Self {
            id: "bots".into(),
            spot: Spot { at, yaw },
            skin: Skin::Default(2),
            lines: vec![
                text("&e&lCLICK TO PLAY"),
                text("&bPlay with Bots"),
                text("&e{players:bots} Players"),
            ],
            click: Click::Bots(mode),
        }
    }
}

impl BoardPlace {
    pub fn new(shows: Shows, at: DVec3) -> Self {
        Self {
            id: shows.word().into(),
            at,
            shows,
            places: 10,
        }
    }
}

impl Keeper {
    pub fn skin(&self, upgrades: bool) -> Skin {
        let own = Skin::Default(if upgrades { 5 } else { 16 });
        self.skin.clone().unwrap_or(own)
    }

    pub fn lines(&self, upgrades: bool) -> Vec<Template> {
        let title = if upgrades {
            "&b&lTEAM UPGRADES"
        } else {
            "&e&lITEM SHOP"
        };
        let own = || vec![text(title), text("&7RIGHT CLICK")];
        self.lines.clone().unwrap_or_else(own)
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawFile {
    spawn: Option<Spanned<RawSpot>>,
    npc: Vec<Spanned<RawNpc>>,
    text: Vec<Spanned<RawText>>,
    board: Vec<Spanned<RawBoard>>,
    gate: Vec<Spanned<RawGate>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSpot {
    at: [f64; 3],
    #[serde(default)]
    yaw: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNpc {
    id: String,
    at: Option<[f64; 3]>,
    #[serde(default)]
    yaw: f32,
    skin: Option<String>,
    texture: Option<RawTexture>,
    lines: Option<Vec<String>>,
    click: Option<RawClick>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTexture {
    value: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawClick {
    Play(String),
    Maps(String),
    Bots(String),
    Command(String),
    Message(String),
    Shop,
    Upgrades,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawText {
    id: String,
    at: [f64; 3],
    lines: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBoard {
    id: String,
    at: [f64; 3],
    shows: Shows,
    #[serde(default = "ten")]
    places: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGate {
    id: String,
    from: [i32; 3],
    to: [i32; 3],
    leads: RawSpot,
}

impl RawGate {
    fn place(self) -> Result<Gate, String> {
        for corner in [self.from, self.to] {
            position(corner.map(f64::from)).map_err(|_| "from or to is too far away")?;
        }
        let corner = |pick: fn(i32, i32) -> i32| {
            let [x, y, z] = std::array::from_fn(|i| pick(self.from[i], self.to[i]));
            BlockPos::new(x, y, z)
        };
        Ok(Gate {
            blocks: Region {
                min: corner(i32::min),
                max: corner(i32::max),
            },
            leads: spot(self.leads.at, self.leads.yaw).map_err(|what| format!("leads: {what}"))?,
            id: self.id,
        })
    }
}

fn ten() -> usize {
    10
}

fn position(at: [f64; 3]) -> Result<DVec3, String> {
    let at = DVec3::from(at);
    let fits = at.x.abs() <= FARTHEST && at.z.abs() <= FARTHEST && (-64.0..=320.0).contains(&at.y);
    fits.then_some(at)
        .ok_or_else(|| "at is too far away: give x, y and z as F3 shows them".into())
}

fn spot(at: [f64; 3], yaw: f32) -> Result<Spot, String> {
    let at = position(at)?;
    if !yaw.is_finite() {
        return Err("yaw must be a number of degrees".into());
    }
    Ok(Spot { at, yaw })
}

/// Whether an id is safe to show and to type in a command.
pub fn valid_id(id: &str) -> bool {
    let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-".contains(c);
    (1..=32).contains(&id.len()) && id.chars().all(fine)
}

pub fn parse_lines(lines: &[String]) -> Result<Vec<Template>, String> {
    if lines.len() > MOST_LINES {
        return Err(format!("more than {MOST_LINES} lines"));
    }
    let known = [PERSONAL, SHARED].concat();
    lines.iter().map(|l| Template::new(l, &known)).collect()
}

/// `default:3`, or the name of a player.
pub fn parse_skin(word: &str, texture: Option<Property>) -> Result<Skin, String> {
    if let Some(number) = word.strip_prefix("default:") {
        let number = number.parse().ok().filter(|number| *number < SKINS);
        let wrong = || format!("skin must be from default:0 to default:{}", SKINS - 1);
        return number.map(Skin::Default).ok_or_else(wrong);
    }
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if !(1..=16).contains(&word.len()) || !word.chars().all(fine) {
        return Err(format!(
            "{word:?} is no skin: write default:0 to default:{}, or the name of a player",
            SKINS - 1
        ));
    }
    let name = word.into();
    Ok(Skin::Player { name, texture })
}

fn mode(word: &str) -> Result<Mode, String> {
    Mode::find(word).ok_or_else(|| {
        let modes: Vec<_> = Mode::all().iter().map(|mode| mode.short()).collect();
        format!("{word:?} is no mode: write {}", modes.join(", "))
    })
}

fn click(raw: RawClick) -> Result<Click, String> {
    Ok(match raw {
        RawClick::Play(word) => Click::Play(mode(&word)?),
        RawClick::Maps(word) => Click::Maps(mode(&word)?),
        RawClick::Bots(word) => match mode(&word)? {
            mode if mode.team_size() == 1 => Click::Bots(mode),
            _ => return Err(format!("{word} has teams, and bots only play alone")),
        },
        RawClick::Command(line) => {
            let line = line.trim().trim_start_matches('/');
            if line.is_empty() {
                return Err("click has an empty command".into());
            }
            Click::Command(Template::new(line, CLICKED)?)
        }
        RawClick::Message(line) => Click::Message(Template::new(&line, CLICKED)?),
        RawClick::Shop => Click::Shop,
        RawClick::Upgrades => Click::Upgrades,
    })
}

impl RawNpc {
    fn skin(&mut self) -> Result<Option<Skin>, String> {
        let texture = self.texture.take().map(|texture| Property {
            name: "textures".into(),
            value: texture.value,
            signature: Some(texture.signature),
        });
        match &self.skin {
            Some(word) => parse_skin(word, texture).map(Some),
            None => Ok(None),
        }
    }

    fn keeper(mut self) -> Result<Keeper, String> {
        if self.at.is_some() || self.click.is_some() {
            return Err(
                "a sign says where the keepers stand: only skin and lines count here. \
                        Give a character of your own another id"
                    .into(),
            );
        }
        Ok(Keeper {
            skin: self.skin()?,
            lines: self.lines.as_deref().map(parse_lines).transpose()?,
        })
    }

    fn place(mut self) -> Result<NpcPlace, String> {
        Ok(NpcPlace {
            spot: spot(self.at.ok_or("at is missing: where it stands")?, self.yaw)?,
            skin: self.skin()?.unwrap_or(Skin::Default(0)),
            lines: parse_lines(&self.lines.unwrap_or_default())?,
            click: self.click.map_or(Ok(Click::Nothing), click)?,
            id: self.id,
        })
    }
}

/// Collects what is wrong, each with its line.
struct Reader<'a> {
    text: &'a str,
    wrong: Vec<String>,
}

impl Reader<'_> {
    fn say(&mut self, offset: usize, what: impl std::fmt::Display) {
        let before = &self.text.as_bytes()[..offset.min(self.text.len())];
        let line = 1 + before.iter().filter(|&&byte| byte == b'\n').count();
        self.wrong.push(format!("{NAME} line {line}: {what}"));
    }

    /// Reads the entries of one kind, whose ids must be good and different.
    fn all<R, T>(
        &mut self,
        kind: &str,
        entries: Vec<Spanned<R>>,
        id: impl Fn(&R) -> &str,
        mut read: impl FnMut(R) -> Result<Option<T>, String>,
    ) -> Vec<T> {
        let mut seen = HashSet::new();
        let mut good = Vec::new();
        if entries.len() > MOST_OF_A_KIND {
            self.say(0, format!("more than {MOST_OF_A_KIND} of [[{kind}]]"));
        }
        for entry in entries.into_iter().take(MOST_OF_A_KIND) {
            let start = entry.span().start;
            let entry = entry.into_inner();
            let name = id(&entry).to_owned();
            if !valid_id(&name) {
                self.say(
                    start,
                    format!("the id {name:?} may only have small letters, digits, _ and -"),
                );
            } else if !seen.insert(name.clone()) {
                self.say(
                    start,
                    format!("there are two [[{kind}]] with the id {name}"),
                );
            } else {
                match read(entry) {
                    Ok(place) => good.extend(place),
                    Err(what) => self.say(start, format!("{kind} {name}: {what}")),
                }
            }
        }
        good
    }
}

/// Reads the text of a file. The error names every mistake with its line.
pub fn parse(source: &str) -> Result<Places, Vec<String>> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut reader = Reader {
        text: source,
        wrong: Vec::new(),
    };
    let raw: RawFile = match toml::from_str(source) {
        Ok(raw) => raw,
        Err(error) => {
            reader.say(error.span().map_or(0, |span| span.start), error.message());
            return Err(reader.wrong);
        }
    };
    let mut places = Places::default();
    if let Some(raw) = raw.spawn {
        let start = raw.span().start;
        let raw = raw.into_inner();
        match spot(raw.at, raw.yaw) {
            Ok(spot) => places.spawn = Some(spot),
            Err(what) => reader.say(start, format!("spawn: {what}")),
        }
    }
    // In a lobby these ids are free, for a character that stands somewhere.
    let arrives = places.spawn.is_some();
    let mut keepers: [Keeper; 2] = Default::default();
    places.npcs = reader.all(
        "npc",
        raw.npc,
        |npc| &npc.id,
        |npc| {
            let keeper = KEEPERS.iter().position(|id| *id == npc.id);
            match keeper.filter(|_| npc.at.is_none() || !arrives) {
                Some(index) => {
                    keepers[index] = npc.keeper()?;
                    Ok(None)
                }
                None => npc.place().map(Some),
            }
        },
    );
    places.keepers = keepers;
    places.texts = reader.all(
        "text",
        raw.text,
        |text| &text.id,
        |text| {
            Ok(Some(TextPlace {
                at: position(text.at)?,
                lines: parse_lines(&text.lines)?,
                id: text.id,
            }))
        },
    );
    places.boards = reader.all(
        "board",
        raw.board,
        |board| &board.id,
        |board| {
            if !(1..=MOST_PLACES).contains(&board.places) {
                return Err(format!("places must be from 1 to {MOST_PLACES}"));
            }
            Ok(Some(BoardPlace {
                at: position(board.at)?,
                shows: board.shows,
                places: board.places,
                id: board.id,
            }))
        },
    );
    let starts: Vec<_> = raw
        .gate
        .iter()
        .map(|gate| (gate.get_ref().id.clone(), gate.span().start))
        .collect();
    places.gates = reader.all(
        "gate",
        raw.gate,
        |gate| &gate.id,
        |gate| {
            if !arrives {
                return Err("only a lobby has gates, and this file has no spawn".into());
            }
            gate.place().map(Some)
        },
    );
    // Whoever came out in a gate would be sent on for ever.
    let into = |gate: &&Gate| places.gates.iter().any(|g| g.touches(gate.leads.at));
    if let Some(gate) = places.gates.iter().find(into) {
        let start = starts.iter().find(|(id, _)| *id == gate.id);
        let what = format!("gate {}: it leads into a gate", gate.id);
        reader.say(start.map_or(0, |(_, start)| *start), what);
    }
    if reader.wrong.is_empty() {
        Ok(places)
    } else {
        Err(reader.wrong)
    }
}

/// The file of a map, or `None` if there is none.
pub fn read(files: &Files) -> Result<Option<Places>, Vec<String>> {
    let bytes = files
        .read(NAME)
        .map_err(|error| vec![format!("{error:#}")])?;
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let text = String::from_utf8(bytes).map_err(|_| vec![format!("{NAME} is not text")])?;
    parse(&text).map(Some)
}

const HEADER: &str = "\
# What stands in this world besides its blocks: characters, floating texts and
# leaderboards. Change it here and use reload, or use /npc, /text, /board and
# /setspawn in game.
# docs/customize.md explains every line.
#
# at    x, y and z, as F3 shows them. For a text or a board: its lowest line.
# &     starts a color: &a green, &b aqua, &c red, &e yellow, &7 gray, &l bold.
# {}    is a value: {player} {level} {wins} {kills} {final_kills} {beds}
#       {online} {players} {players:solo} {players:bots} {map}
";

const EXAMPLE: &str = "\
#
# [[npc]]
# id = \"rules\"
# at = [0.5, 65, 8.5]
# yaw = 180
# skin = \"default:3\"           # default:0 to default:17, or a player's name
# lines = [\"&e&lRULES\", \"&7RIGHT CLICK\"]
# click = { message = \"&eBe nice, {player}.\" }
#
# click can also be { play = \"solo\" }, { maps = \"solo\" }, { bots = \"solo\" },
# { command = \"stats\" }, or in a match \"shop\" or \"upgrades\".
#
# [[text]]
# id = \"welcome\"
# at = [0.5, 67, 0.5]
# lines = [\"&6Welcome, {player}!\"]
#
# [[board]]
# id = \"kills\"
# at = [4.5, 65.5, -8.5]
# shows = \"kills\"              # wins, final_kills, level, beds, kills, own
# places = 10
";

const KEEPER_EXAMPLE: &str = "\
#
# The signs in the world place the shopkeepers. This changes how all of them look:
#
# [[npc]]
# id = \"shop\"                  # or \"upgrades\"
# skin = \"default:16\"
# lines = [\"&e&lITEM SHOP\", \"&7RIGHT CLICK\"]
";

/// A text as TOML writes it.
fn quoted(text: &str) -> String {
    toml_edit::Value::from(text).to_string()
}

pub fn array(at: DVec3) -> String {
    let round = |value: f64| (value * 1000.0).round() / 1000.0 + 0.0;
    format!("[{}, {}, {}]", round(at.x), round(at.y), round(at.z))
}

fn list(lines: &[Template]) -> String {
    let lines: Vec<_> = lines.iter().map(|line| quoted(line.source())).collect();
    format!("[{}]", lines.join(", "))
}

impl Skin {
    pub fn word(&self) -> String {
        match self {
            Self::Default(number) => format!("default:{number}"),
            Self::Player { name, .. } => name.clone(),
        }
    }
}

impl Click {
    /// As it stands in the file, or `None` for nothing.
    pub fn toml(&self) -> Option<String> {
        let table = |key: &str, text: &str| Some(format!("{{ {key} = {} }}", quoted(text)));
        match self {
            Self::Nothing => None,
            Self::Play(mode) => table("play", mode.short()),
            Self::Maps(mode) => table("maps", mode.short()),
            Self::Bots(mode) => table("bots", mode.short()),
            Self::Command(line) => table("command", line.source()),
            Self::Message(line) => table("message", line.source()),
            Self::Shop => Some(quoted("shop")),
            Self::Upgrades => Some(quoted("upgrades")),
        }
    }
}

impl Places {
    /// The file that says all this, as it is first written.
    pub fn write(&self) -> String {
        let mut out = String::from(HEADER);
        out.push_str(EXAMPLE);
        match &self.spawn {
            Some(spawn) => out.push_str(&format!(
                "\n# Where players arrive.\nspawn = {{ at = {}, yaw = {} }}\n",
                array(spawn.at),
                spawn.yaw
            )),
            None => out.push_str(KEEPER_EXAMPLE),
        }
        for npc in &self.npcs {
            out.push_str(&format!(
                "\n[[npc]]\nid = {}\nat = {}\nyaw = {}\nskin = {}\nlines = {}\n",
                quoted(&npc.id),
                array(npc.spot.at),
                npc.spot.yaw,
                quoted(&npc.skin.word()),
                list(&npc.lines),
            ));
            if let Some(click) = npc.click.toml() {
                out.push_str(&format!("click = {click}\n"));
            }
        }
        for board in &self.boards {
            out.push_str(&format!(
                "\n[[board]]\nid = {}\nat = {}\nshows = {}\nplaces = {}\n",
                quoted(&board.id),
                array(board.at),
                quoted(board.shows.word()),
                board.places
            ));
        }
        for text in &self.texts {
            out.push_str(&format!(
                "\n[[text]]\nid = {}\nat = {}\nlines = {}\n",
                quoted(&text.id),
                array(text.at),
                list(&text.lines)
            ));
        }
        for gate in &self.gates {
            let corner = |pos: BlockPos| format!("[{}, {}, {}]", pos.x, pos.y, pos.z);
            out.push_str(&format!(
                "\n[[gate]]\nid = {}\nfrom = {}\nto = {}\nleads = {{ at = {}, yaw = {} }}\n",
                quoted(&gate.id),
                corner(gate.blocks.min),
                corner(gate.blocks.max),
                array(gate.leads.at),
                gate.leads.yaw
            ));
        }
        out
    }
}

const SEAL: &str = "\n# While nothing in this file is changed, an update may replace it: ";

fn digest(text: &str) -> String {
    let hash = Sha256::digest(text.as_bytes());
    hash[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn seal(text: String) -> String {
    let digest = digest(&text);
    format!("{text}{SEAL}{digest}\n")
}

/// Whether a file is still as Rustbed wrote it, of any release.
pub fn untouched(text: &str) -> bool {
    text.rsplit_once(SEAL)
        .is_some_and(|(text, seal)| seal.trim_end() == digest(text))
}

/// The text without the line that says so.
pub fn without_seal(text: &str) -> &str {
    text.rsplit_once(SEAL).map_or(text, |(text, _)| text)
}

/// Writes the file into a map's folder if there is none.
pub fn create(folder: &Path, places: &Places) -> Result<()> {
    let path = folder.join(NAME);
    if path.exists() {
        return Ok(());
    }
    let text = seal(places.write());
    Ok(crate::server::save::write_atomic(&path, text.as_bytes())?)
}

#[cfg(test)]
mod tests;
