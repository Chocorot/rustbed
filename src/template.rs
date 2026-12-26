//! Texts that a host writes: colors with `&`, and values in braces such as
//! `{player}`. A text is checked once, when its file is read.

use crate::arena::Mode;

/// The longest text that a host may write.
const LONGEST: usize = 256;

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Words(String),
    /// What stood in the braces.
    Value(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    source: String,
    parts: Vec<Part>,
}

/// Whether a value may be used, among those that are `known`. One that ends
/// with a colon takes a mode, such as `players:solo`.
fn fits(name: &str, known: &[&str]) -> bool {
    known.iter().any(|one| match one.strip_suffix(':') {
        Some(_) => name.strip_prefix(one).and_then(Mode::find).is_some(),
        None => *one == name,
    })
}

impl Template {
    /// Reads a text. The error says what is wrong with it.
    pub fn new(source: &str, known: &[&str]) -> Result<Self, String> {
        if source.chars().count() > LONGEST {
            return Err(format!("a text is longer than {LONGEST} letters"));
        }
        if source.chars().any(char::is_control) {
            return Err("a text has a line break or a control character".into());
        }
        let mut parts = Vec::new();
        let mut words = String::new();
        let mut rest = source.chars().peekable();
        while let Some(c) = rest.next() {
            match (c, rest.peek().copied()) {
                ('&', Some('&')) | ('{', Some('{')) | ('}', Some('}')) => {
                    rest.next();
                    words.push(c);
                }
                ('&', Some(code)) if "0123456789abcdefklmnorABCDEFKLMNOR".contains(code) => {
                    words.push('§');
                }
                ('{', _) => {
                    let mut name = String::new();
                    loop {
                        match rest.next() {
                            Some('}') => break,
                            Some(c) => name.push(c),
                            None => return Err(format!("{{{name} has no }} after it")),
                        }
                    }
                    if !fits(&name, known) {
                        let known: Vec<_> = known
                            .iter()
                            .map(|one| match one.strip_suffix(':') {
                                Some(_) => format!("{{{one}solo}}"),
                                None => format!("{{{one}}}"),
                            })
                            .collect();
                        let known = match known.as_slice() {
                            [] => "no value can be used here".into(),
                            _ => format!("use {}", known.join(", ")),
                        };
                        return Err(format!("{{{name}}} means nothing here: {known}"));
                    }
                    if !words.is_empty() {
                        parts.push(Part::Words(std::mem::take(&mut words)));
                    }
                    parts.push(Part::Value(name));
                }
                _ => words.push(c),
            }
        }
        if !words.is_empty() {
            parts.push(Part::Words(words));
        }
        Ok(Self {
            source: source.into(),
            parts,
        })
    }

    /// A text of the program itself, whose values are right.
    pub fn own(source: &str, known: &[&str]) -> Self {
        Self::new(source, known).expect("a text of the program")
    }

    /// As it was written.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether it has one of these values.
    pub fn uses(&self, names: &[&str]) -> bool {
        self.parts
            .iter()
            .any(|part| matches!(part, Part::Value(name) if names.contains(&name.as_str())))
    }

    /// Whether it has any value at all.
    pub fn changes(&self) -> bool {
        self.parts.iter().any(|part| matches!(part, Part::Value(_)))
    }

    /// The text with its values, which `value` gives.
    pub fn fill(&self, mut value: impl FnMut(&str) -> String) -> String {
        let mut out = String::new();
        for part in &self.parts {
            match part {
                Part::Words(words) => out.push_str(words),
                Part::Value(name) => out.push_str(&value(name)),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Template;

    const KNOWN: &[&str] = &["player", "players", "players:"];

    #[test]
    fn colors_and_values_are_filled_in() {
        let text = Template::new("&eHi {player}, {players:solo} & more", KNOWN).unwrap();
        assert!(text.uses(&["player"]) && !text.uses(&["players"]));
        let shown = text.fill(|name| format!("<{name}>"));
        assert_eq!(shown, "§eHi <player>, <players:solo> & more");
        assert_eq!(text.source(), "&eHi {player}, {players:solo} & more");
        let doubled = Template::new("a &&e {{player}} &z", KNOWN).unwrap();
        assert_eq!(doubled.fill(|_| unreachable!()), "a &e {player} &z");
    }

    #[test]
    fn mistakes_are_named() {
        let wrong = |text: &str| Template::new(text, KNOWN).unwrap_err();
        assert!(wrong("{plaier}").contains("use {player}, {players}, {players:solo}"));
        assert!(wrong("{players:none}").contains("means nothing"));
        assert!(wrong("{player").contains("no }"));
        assert!(wrong("a\nb").contains("line break"));
        assert!(wrong(&"x".repeat(300)).contains("longer"));
    }
}
