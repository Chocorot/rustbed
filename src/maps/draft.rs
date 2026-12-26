//! Changes the text of a `places.toml` for a command. Comments, blank lines and
//! the order of everything else stay as the host wrote them.

use toml_edit::{value, Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};
use valence::prelude::*;
use valence::protocol::profile::Property;

use super::places::{self, array, Places, Spot};

pub struct Draft(DocumentMut);

/// A piece of TOML that the program made itself.
fn toml_of(text: &str) -> Item {
    let parsed = text.parse::<Value>().expect("made by the program");
    Item::Value(parsed)
}

/// Gives a key a value and keeps the comment behind the old one.
fn set(table: &mut Table, key: &str, mut new: Item) {
    let old = table.get(key).and_then(Item::as_value);
    if let (Some(old), Some(new)) = (old, new.as_value_mut()) {
        *new.decor_mut() = old.decor().clone();
    }
    table[key] = new;
}

impl Draft {
    /// The text of a file, which must be right before it can be changed.
    pub fn open(text: &str) -> Result<Self, Vec<String>> {
        places::parse(text)?;
        let text = places::without_seal(text);
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let document = text.parse().map_err(|_| Vec::new())?;
        Ok(Self(document))
    }

    /// The new text and what it says, or what is wrong with it now.
    pub fn close(self) -> Result<(String, Places), String> {
        let text = self.0.to_string();
        match places::parse(&text) {
            Ok(places) => Ok((text, places)),
            Err(wrong) => {
                // The line is one of a text that nobody has seen.
                let what = |line: &String| line.split_once(": ").map(|(_, what)| what.to_owned());
                Err(wrong.first().and_then(what).unwrap_or_default())
            }
        }
    }

    fn all(&mut self, kind: &str) -> Result<&mut ArrayOfTables, String> {
        let entry = self.0.entry(kind);
        let all = entry.or_insert(Item::ArrayOfTables(ArrayOfTables::new()));
        all.as_array_of_tables_mut()
            .ok_or_else(|| format!("{} must write these as [[{kind}]]", places::NAME))
    }

    fn position(&mut self, kind: &str, id: &str) -> Result<Option<usize>, String> {
        let same = |table: &Table| table.get("id").and_then(Item::as_str) == Some(id);
        Ok(self.all(kind)?.iter().position(same))
    }

    pub fn has(&mut self, kind: &str, id: &str) -> Result<bool, String> {
        Ok(self.position(kind, id)?.is_some())
    }

    /// Adds an entry with nothing but its id.
    pub fn add(&mut self, kind: &str, id: &str) -> Result<(), String> {
        if !places::valid_id(id) {
            return Err("an id has only small letters, digits, _ and -".into());
        }
        if self.has(kind, id)? {
            return Err(format!("there is a {kind} {id} already"));
        }
        let mut table = Table::new();
        table["id"] = value(id);
        self.all(kind)?.push(table);
        Ok(())
    }

    pub fn remove(&mut self, kind: &str, id: &str) -> Result<(), String> {
        let index = self.position(kind, id)?.ok_or_else(|| missing(kind, id))?;
        self.all(kind)?.remove(index);
        Ok(())
    }

    fn entry(&mut self, kind: &str, id: &str) -> Result<&mut Table, String> {
        let index = self.position(kind, id)?.ok_or_else(|| missing(kind, id))?;
        let found = self.all(kind)?.get_mut(index);
        found.ok_or_else(|| missing(kind, id))
    }

    pub fn put(&mut self, kind: &str, id: &str, at: DVec3) -> Result<(), String> {
        set(self.entry(kind, id)?, "at", toml_of(&array(at)));
        Ok(())
    }

    pub fn turn(&mut self, id: &str, yaw: f32) -> Result<(), String> {
        set(self.entry("npc", id)?, "yaw", toml_of(&format!("{yaw}")));
        Ok(())
    }

    pub fn word(&mut self, kind: &str, id: &str, key: &str, word: &str) -> Result<(), String> {
        set(self.entry(kind, id)?, key, value(word));
        Ok(())
    }

    /// Changes one line, counted from 1. The one after the last is new, and
    /// `None` takes one away. `now` are the lines if the file has none.
    pub fn line(
        &mut self,
        kind: &str,
        id: &str,
        number: usize,
        text: Option<&str>,
        now: &[String],
    ) -> Result<(), String> {
        let entry = self.entry(kind, id)?;
        let mut lines = match entry.get("lines").and_then(Item::as_array) {
            Some(lines) => lines.clone(),
            None => now.iter().map(String::as_str).collect::<Array>(),
        };
        let index = number.wrapping_sub(1);
        match text {
            Some(text) if index < lines.len() => {
                lines.replace(index, text);
            }
            Some(text) if index == lines.len() => lines.push(text),
            None if index < lines.len() => {
                lines.remove(index);
            }
            _ => {
                let most = lines.len() + usize::from(text.is_some());
                return Err(format!("{id} has {} lines: use 1 to {most}", lines.len()));
            }
        }
        set(entry, "lines", value(lines));
        Ok(())
    }

    pub fn skin(&mut self, id: &str, word: &str, texture: Option<&Property>) -> Result<(), String> {
        let entry = self.entry("npc", id)?;
        set(entry, "skin", value(word));
        entry.remove("texture");
        if let Some(texture) = texture {
            let mut table = InlineTable::new();
            table.insert("value", texture.value.as_str().into());
            let signature = texture.signature.as_deref().unwrap_or_default();
            table.insert("signature", signature.into());
            entry["texture"] = value(table);
        }
        Ok(())
    }

    /// What a click does, as TOML, or nothing.
    pub fn click(&mut self, id: &str, click: Option<&str>) -> Result<(), String> {
        let entry = self.entry("npc", id)?;
        match click {
            Some(click) => set(entry, "click", toml_of(click)),
            None => {
                entry.remove("click");
            }
        }
        Ok(())
    }

    pub fn spawn(&mut self, spot: Spot) {
        let text = format!("{{ at = {}, yaw = {} }}", array(spot.at), spot.yaw);
        set(self.0.as_table_mut(), "spawn", toml_of(&text));
    }
}

fn missing(kind: &str, id: &str) -> String {
    format!("there is no {kind} {id} here. See /{kind} list")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str =
        "# mine\nspawn = { at = [0, 65, 0] } # here\n\n# The guide.\n[[npc]]\nid = \"a\"\n\
                        at = [1, 65, 1] # by the well\nlines = [\"one\", \"two\"]\n\n\
                        # Last words.\n[[text]]\nid = \"t\"\nat = [0, 66, 0]\nlines = []\n# end\n";

    #[test]
    fn a_change_keeps_comments_and_the_order() {
        let mut draft = Draft::open(FILE).unwrap();
        draft.put("npc", "a", DVec3::new(2.5, 65.0, 2.5)).unwrap();
        draft.line("npc", "a", 2, Some("&anew"), &[]).unwrap();
        draft.line("npc", "a", 3, Some("three"), &[]).unwrap();
        draft.line("npc", "a", 1, None, &[]).unwrap();
        draft.click("a", Some("{ play = \"solo\" }")).unwrap();
        draft.add("npc", "b").unwrap();
        draft.put("npc", "b", DVec3::ZERO).unwrap();
        draft.spawn(Spot {
            at: DVec3::new(0.5, 70.0, 0.5),
            yaw: 90.0,
        });
        let (text, places) = draft.close().unwrap();
        for kept in [
            "# mine\n",
            "# here",
            "# The guide.",
            "# by the well",
            "# Last words.",
            "# end",
        ] {
            assert!(text.contains(kept), "{kept} in {text}");
        }
        assert!(
            text.find("\"b\"").unwrap() < text.find("Last words").unwrap(),
            "{text}"
        );
        let lines: Vec<_> = places.npcs[0]
            .lines
            .iter()
            .map(|line| line.source())
            .collect();
        assert_eq!(lines, ["&anew", "three"]);
        assert_eq!(places.spawn.unwrap().yaw, 90.0);
        assert_eq!(places.npcs.len(), 2);
    }

    #[test]
    fn what_cannot_be_is_refused() {
        let mut draft = Draft::open(FILE).unwrap();
        assert!(draft.add("npc", "a").unwrap_err().contains("already"));
        assert!(draft
            .add("npc", "Big One")
            .unwrap_err()
            .contains("small letters"));
        assert!(draft
            .remove("board", "x")
            .unwrap_err()
            .contains("no board x"));
        assert!(draft
            .line("npc", "a", 4, Some("x"), &[])
            .unwrap_err()
            .contains("1 to 3"));
        assert!(draft.line("npc", "a", 0, None, &[]).is_err());
        draft.line("npc", "a", 1, Some("{nobody}"), &[]).unwrap();
        let wrong = draft.close().unwrap_err();
        assert!(
            wrong.contains("{nobody}") && !wrong.contains(places::NAME),
            "{wrong}"
        );
        assert!(Draft::open("spawn = 5").is_err());
    }
}
