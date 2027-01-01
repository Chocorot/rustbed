//! The menus and hotbars, `menus.toml`: what stands where, how it looks and what
//! a click does. The defaults are only in the file.

use serde::Deserialize;
use valence::prelude::{bevy_ecs, ItemKind, Resource};

use super::Mistakes;
use crate::game::bots::Level;
use crate::template::Template;

/// The default menus, with comments.
pub const MENUS_FILE: &str = include_str!("menus.toml");

/// The slots of a row, and of a hotbar.
const ROW: u16 = 9;
const ROWS: u8 = 6;
const LINES: usize = 20;
/// The values in the command of an item.
const CLICKED: &[&str] = &["player"];

/// What a click on an item does.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    Nothing,
    /// Joins any map of the mode.
    Play,
    /// Opens the maps, to join one or to choose one for a match against bots.
    Maps,
    Bots,
    Rejoin,
    Back,
    Close,
    /// One of the maps, for each slot.
    Map,
    Random,
    Favorite,
    Previous,
    Next,
    /// The level of the bots, or some of each.
    Level(Option<Level>),
    /// How many bots, or as many as fit.
    Count(Option<usize>),
    /// Starts the match against bots.
    Start,
    /// Leaves the waiting area, or the match that is watched.
    Leave,
    /// One of the living, for each slot.
    Player,
    /// Opens the menu of the living. A left click goes to the next of them.
    Teleporter,
    /// The next flying speed.
    Speed,
    /// Another match of the same mode.
    Again,
    Command(Template),
}

/// How an item looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub icon: ItemKind,
    pub name: Template,
    pub lines: Vec<Template>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub slots: Vec<u16>,
    pub amount: i8,
    pub does: Does,
    pub look: Look,
    /// While it is what the player chose.
    pub chosen: Look,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    /// Empty for a hotbar.
    pub title: Template,
    pub rows: u8,
    pub shrink: bool,
    pub fill: Option<ItemKind>,
    pub items: Vec<MenuItem>,
}

impl Menu {
    /// The slots of an item of which there are many, such as the maps.
    pub fn many<'a>(&'a self, does: &'a Does) -> impl Iterator<Item = (u16, &'a MenuItem)> {
        let items = self.items.iter().filter(move |item| item.does == *does);
        items.flat_map(|item| item.slots.iter().map(move |&slot| (slot, item)))
    }
}

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Menus {
    pub play: Menu,
    pub maps: Menu,
    pub bots: Menu,
    pub waiting: Menu,
    pub spectator: Menu,
    pub teleporter: Menu,
}

/// `menus.toml` as it is written.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MenusFile {
    play: Option<RawMenu>,
    maps: Option<RawMenu>,
    bots: Option<RawMenu>,
    waiting: Option<RawMenu>,
    spectator: Option<RawMenu>,
    teleporter: Option<RawMenu>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMenu {
    title: Option<String>,
    rows: Option<i64>,
    #[serde(default)]
    shrink: bool,
    fill: Option<String>,
    #[serde(default)]
    item: Vec<RawItem>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawItem {
    slot: Slots,
    icon: String,
    amount: Option<i64>,
    name: String,
    #[serde(default)]
    lines: Vec<String>,
    click: Option<String>,
    chosen: Option<RawLook>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Slots {
    One(i64),
    Many(Vec<i64>),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLook {
    icon: Option<String>,
    name: Option<String>,
    lines: Option<Vec<String>>,
}

/// What a menu may have in it.
struct Kind {
    key: &'static str,
    values: &'static [&'static str],
    clicks: &'static [&'static str],
    hotbar: bool,
}

const PLAY: Kind = Kind {
    key: "play",
    values: &["mode", "players"],
    clicks: &["play", "maps", "bots", "rejoin", "back", "close", "command"],
    hotbar: false,
};
const MAPS: Kind = Kind {
    key: "maps",
    values: &[
        "mode", "page", "pages", "map", "author", "games", "waiting", "played",
    ],
    clicks: &[
        "map", "random", "favorite", "previous", "next", "back", "close", "command",
    ],
    hotbar: false,
};
const BOTS: Kind = Kind {
    key: "bots",
    values: &["mode", "map", "bots"],
    clicks: &[
        "level", "count", "maps", "start", "back", "close", "command",
    ],
    hotbar: false,
};
const WAITING: Kind = Kind {
    key: "waiting",
    values: &[],
    clicks: &["leave", "command"],
    hotbar: true,
};

const SPECTATOR: Kind = Kind {
    key: "spectator",
    values: &["speed"],
    clicks: &["teleporter", "speed", "again", "leave", "command"],
    hotbar: true,
};
const TELEPORTER: Kind = Kind {
    key: "teleporter",
    values: &[
        "mode", "page", "pages", "color", "team", "player", "health", "most", "bed", "distance",
    ],
    clicks: &["player", "previous", "next", "close", "command"],
    hotbar: false,
};

struct Builder<'a> {
    kind: &'a Kind,
    errors: &'a mut Mistakes,
}

impl Builder<'_> {
    fn error(&mut self, key: &str, message: impl Into<String>) {
        let key = format!("{}.{key}", self.kind.key);
        self.errors.push((key, message.into()));
    }

    fn text(&mut self, key: &str, text: &str) -> Template {
        Template::new(text, self.kind.values).unwrap_or_else(|why| {
            self.error(key, format!("is wrong: {why}."));
            Template::own("", &[])
        })
    }

    /// A title stays as it was when the menu opened, so it has fewer values.
    fn title(&mut self, text: &str) -> Template {
        Template::new(text, &["mode"]).unwrap_or_else(|why| {
            self.error("title", format!("is wrong: {why}."));
            Template::own("", &[])
        })
    }

    fn lines(&mut self, key: &str, lines: &[String]) -> Vec<Template> {
        if lines.len() > LINES {
            self.error(key, format!("must have at most {LINES} lines."));
        }
        let lines = lines.iter().enumerate();
        lines
            .map(|(index, line)| self.text(&format!("{key}.{index}"), line))
            .collect()
    }

    fn icon(&mut self, key: &str, name: &str) -> ItemKind {
        let kind = ItemKind::from_str(name.strip_prefix("minecraft:").unwrap_or(name));
        kind.filter(|kind| *kind != ItemKind::Air)
            .unwrap_or_else(|| {
                self.error(key, format!("is no item: \"{name}\"."));
                ItemKind::Stone
            })
    }

    fn does(&mut self, key: &str, click: &str) -> Does {
        let (word, rest) = click.split_once(' ').unwrap_or((click, ""));
        let rest = rest.trim();
        let known = self.kind.clicks.contains(&word);
        let does = match (word, rest) {
            _ if !known => None,
            ("play", "") => Some(Does::Play),
            ("maps", "") => Some(Does::Maps),
            ("bots", "") => Some(Does::Bots),
            ("rejoin", "") => Some(Does::Rejoin),
            ("back", "") => Some(Does::Back),
            ("close", "") => Some(Does::Close),
            ("map", "") => Some(Does::Map),
            ("random", "") => Some(Does::Random),
            ("favorite", "") => Some(Does::Favorite),
            ("previous", "") => Some(Does::Previous),
            ("next", "") => Some(Does::Next),
            ("start", "") => Some(Does::Start),
            ("leave", "") => Some(Does::Leave),
            ("player", "") => Some(Does::Player),
            ("teleporter", "") => Some(Does::Teleporter),
            ("speed", "") => Some(Does::Speed),
            ("again", "") => Some(Does::Again),
            ("level", "mixed") => Some(Does::Level(None)),
            ("level", level) => Level::find(level).map(|level| Does::Level(Some(level))),
            ("count", "most") => Some(Does::Count(None)),
            ("count", count) => {
                let count = count.parse().ok().filter(|count| *count > 0);
                count.map(|count| Does::Count(Some(count)))
            }
            ("command", line) if !line.is_empty() => {
                match Template::new(line.strip_prefix('/').unwrap_or(line), CLICKED) {
                    Ok(line) => Some(Does::Command(line)),
                    Err(why) => {
                        self.error(key, format!("is wrong: {why}."));
                        return Does::Nothing;
                    }
                }
            }
            _ => None,
        };
        does.unwrap_or_else(|| {
            let clicks = self.kind.clicks.iter().map(|click| match *click {
                "level" => "level noob, level pro, level youtuber, level mixed",
                "count" => "count 3, count most",
                "command" => "command stats",
                click => click,
            });
            let clicks = clicks.collect::<Vec<_>>().join(", ");
            let message = format!("is \"{click}\", which does nothing here. Use one of: {clicks}.");
            self.error(key, message);
            Does::Nothing
        })
    }

    fn item(&mut self, key: &str, raw: RawItem, size: u16) -> MenuItem {
        let slots = match raw.slot {
            Slots::One(slot) => vec![slot],
            Slots::Many(slots) => slots,
        };
        let fitting: Vec<_> = slots
            .iter()
            .filter_map(|&slot| u16::try_from(slot).ok().filter(|slot| *slot < size))
            .collect();
        if fitting.len() != slots.len() {
            let message = format!("must be from 0 to {}.", size - 1);
            self.error(&format!("{key}.slot"), message);
        }
        let does = raw.click.map_or(Does::Nothing, |click| {
            self.does(&format!("{key}.click"), &click)
        });
        let amount = raw.amount.unwrap_or(1);
        if !(1..=64).contains(&amount) {
            let message = format!("must be from 1 to 64, not {amount}.");
            self.error(&format!("{key}.amount"), message);
        }
        let look = Look {
            icon: self.icon(&format!("{key}.icon"), &raw.icon),
            name: self.text(&format!("{key}.name"), &raw.name),
            lines: self.lines(&format!("{key}.lines"), &raw.lines),
        };
        let mut chosen = look.clone();
        if let Some(raw) = raw.chosen {
            let key = format!("{key}.chosen");
            if let Some(icon) = raw.icon {
                chosen.icon = self.icon(&format!("{key}.icon"), &icon);
            }
            if let Some(name) = raw.name {
                chosen.name = self.text(&format!("{key}.name"), &name);
            }
            if let Some(lines) = raw.lines {
                chosen.lines = self.lines(&format!("{key}.lines"), &lines);
            }
        }
        MenuItem {
            slots: fitting,
            amount: amount.clamp(1, 64) as i8,
            does,
            look,
            chosen,
        }
    }

    fn menu(&mut self, raw: RawMenu) -> Menu {
        let rows = raw.rows.unwrap_or(if self.kind.hotbar { 1 } else { 0 });
        if self.kind.hotbar {
            let shaped = raw.title.is_some() || raw.rows.is_some() || raw.shrink;
            if shaped || raw.fill.is_some() {
                self.error(
                    "title",
                    "and rows, shrink and fill are for menus. This is a hotbar.",
                );
            }
        } else if !(1..=i64::from(ROWS)).contains(&rows) {
            self.error("rows", format!("must be there, and from 1 to {ROWS}."));
        }
        let rows = rows.clamp(1, i64::from(ROWS)) as u8;
        let fill = raw.fill.as_deref().filter(|name| !name.is_empty());
        let items = raw.item.into_iter().enumerate();
        Menu {
            title: self.title(raw.title.as_deref().unwrap_or("")),
            rows,
            shrink: raw.shrink,
            fill: fill.map(|name| self.icon("fill", name)),
            items: items
                .map(|(index, raw)| self.item(&format!("item.{index}"), raw, u16::from(rows) * ROW))
                .collect(),
        }
    }
}

impl Menus {
    /// The menus of a file. One that it leaves out is as in the default file.
    /// With errors the result is not to be used.
    pub fn build(file: MenusFile, errors: &mut Mistakes) -> Self {
        let default: MenusFile = toml::from_str(MENUS_FILE).expect("the default menus are right");
        let mut menu = |kind: &Kind, own: Option<RawMenu>, default: Option<RawMenu>| {
            let raw = own.or(default).expect("a default for each menu");
            Builder { kind, errors }.menu(raw)
        };
        Self {
            play: menu(&PLAY, file.play, default.play),
            maps: menu(&MAPS, file.maps, default.maps),
            bots: menu(&BOTS, file.bots, default.bots),
            waiting: menu(&WAITING, file.waiting, default.waiting),
            spectator: menu(&SPECTATOR, file.spectator, default.spectator),
            teleporter: menu(&TELEPORTER, file.teleporter, default.teleporter),
        }
    }
}

impl Default for Menus {
    fn default() -> Self {
        let mut errors = Vec::new();
        let menus = Self::build(MenusFile::default(), &mut errors);
        assert!(errors.is_empty(), "the default menus: {errors:?}");
        menus
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(text: &str) -> (Menus, Mistakes) {
        let mut errors = Vec::new();
        let menus = Menus::build(toml::from_str(text).unwrap(), &mut errors);
        (menus, errors)
    }

    #[test]
    fn the_default_file_is_right_and_an_own_menu_replaces_one() {
        assert_eq!(build(MENUS_FILE), (Menus::default(), Vec::new()));
        let (menus, errors) = build(
            "[play]\ntitle = \"{mode}\"\nrows = 1\nfill = \"black_stained_glass_pane\"\n\
             [[play.item]]\nslot = [0, 8]\nicon = \"stone\"\nname = \"&aHi\"\n\
             click = \"command /stats {player}\"",
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(menus.play.items.len(), 1);
        assert_eq!(menus.play.items[0].slots, [0, 8]);
        assert!(
            matches!(&menus.play.items[0].does, Does::Command(line) if line.source() == "stats {player}")
        );
        assert_eq!(menus.maps, Menus::default().maps);
    }

    #[test]
    fn mistakes_name_what_is_wrong() {
        let item = |line: &str| {
            let mut lines = vec![
                "slot = 3",
                "icon = \"stone\"",
                "name = \"a\"",
                "click = \"play\"",
            ];
            let key = line.split(' ').next().unwrap();
            lines.retain(|old| !old.starts_with(key));
            format!(
                "[play]\nrows = 1\n[[play.item]]\n{}\n{line}",
                lines.join("\n")
            )
        };
        for (text, key) in [
            (item("slot = 9"), "play.item.0.slot"),
            (item("slot = [1, -1]"), "play.item.0.slot"),
            (item("icon = \"nothing\""), "play.item.0.icon"),
            (item("name = \"{map}\""), "play.item.0.name"),
            (item("lines = [\"a\", \"{b}\"]"), "play.item.0.lines.1"),
            (item("amount = 65"), "play.item.0.amount"),
            (item("click = \"start\""), "play.item.0.click"),
            (item("click = \"play now\""), "play.item.0.click"),
            (item("click = \"command\""), "play.item.0.click"),
            (item("chosen = { icon = \"x\" }"), "play.item.0.chosen.icon"),
            ("[bots]\nrows = 7".into(), "bots.rows"),
            ("[bots]\ntitle = \"a\"".into(), "bots.rows"),
            ("[waiting]\nrows = 1".into(), "waiting.title"),
        ] {
            let errors = build(&text).1;
            assert!(
                matches!(&errors[..], [(found, _)] if found == key),
                "{text}: {errors:?}"
            );
        }
        let bots = "[bots]\nrows = 1\n[[bots.item]]\nslot = 1\nicon = \"stone\"\nname = \"a\"";
        let wrong = build(&format!("{bots}\nclick = \"level god\"")).1;
        assert!(wrong[0].1.contains("level youtuber"), "{wrong:?}");
    }
}
