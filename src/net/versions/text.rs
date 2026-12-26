//! Text components in the form each release reads them: legacy formatting codes
//! where a release has nothing better, JSON until 1.20.2, and NBT after that.

use anyhow::{ensure, Result};
use serde_json::{Map, Value as Json};
use valence::nbt::{Compound, List, Value};
use valence::prelude::*;
use valence::protocol::Encode;

use super::config::encode_nbt;
use super::table::*;

/// Writes a component. 1.16 brought free colors; older releases would reject
/// them, so there such a text becomes the nearest legacy codes.
pub(super) fn write(protocol: i32, value: &Text, out: &mut Vec<u8>) -> Result<()> {
    if protocol >= V1_20_3 {
        return binary(protocol, value, out);
    }
    if protocol < V1_16 && serde_json::to_string(value)?.contains("\"color\":\"#") {
        return Text::text(value.to_legacy_lossy()).encode(out);
    }
    value.encode(out)
}

fn binary(protocol: i32, value: &Text, out: &mut Vec<u8>) -> Result<()> {
    match serde_json::to_value(value)? {
        Json::Object(map) => {
            let compound = compound(protocol, map);
            match compound.get("text") {
                // Text without any style is a plain string.
                Some(Value::String(text)) if compound.len() == 1 => plain(text, out),
                _ => encode_nbt(&compound, out),
            }
        }
        other => plain(other.as_str().unwrap_or(""), out),
    }
}

/// A string is a valid unnamed-NBT component.
fn plain(text: &str, out: &mut Vec<u8>) -> Result<()> {
    ensure!(
        text.len() <= u16::MAX.into(),
        "text component exceeds wire size"
    );
    8u8.encode(&mut *out)?;
    (text.len() as u16).encode(&mut *out)?;
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

/// What a click on a text does. 1.21.5 renamed it and its value.
fn click(protocol: i32, event: &Json) -> Option<(&'static str, Compound)> {
    let action = event["action"].as_str()?;
    let (name, value) = match (protocol >= V1_21_5, action) {
        (false, _) => ("clickEvent", "value"),
        (true, "run_command" | "suggest_command") => ("click_event", "command"),
        (true, "open_url") => ("click_event", "url"),
        (true, _) => ("click_event", "value"),
    };
    let mut out = Compound::new();
    out.insert("action", Value::String(action.into()));
    out.insert(value, Value::String(event["value"].as_str()?.into()));
    Some((name, out))
}

/// Hover texts and insertions are left out: Rustbed has no use for them.
fn compound(protocol: i32, map: Map<String, Json>) -> Compound {
    let mut out = Compound::new();
    for (key, value) in map {
        if key == "clickEvent" {
            if let Some((name, event)) = click(protocol, &value) {
                out.insert(name, Value::Compound(event));
            }
            continue;
        }
        if matches!(key.as_str(), "hoverEvent" | "insertion") {
            continue;
        }
        let value = match value {
            Json::Bool(value) => Value::Byte(value.into()),
            Json::String(value) => Value::String(value),
            Json::Number(value) => Value::Int(value.as_i64().unwrap_or(0) as i32),
            // Lists of components must hold one kind of tag, so all are compounds.
            Json::Array(values) => {
                let values = values.into_iter().map(|value| component(protocol, value));
                Value::List(List::Compound(values.collect()))
            }
            Json::Object(value) => Value::Compound(compound(protocol, value)),
            Json::Null => continue,
        };
        out.insert(key, value);
    }
    out
}

fn component(protocol: i32, value: Json) -> Compound {
    match value {
        Json::Object(map) => compound(protocol, map),
        other => {
            let mut out = Compound::new();
            let text = other.as_str().map(str::to_owned);
            out.insert(
                "text",
                Value::String(text.unwrap_or_else(|| other.to_string())),
            );
            out
        }
    }
}

/// A name in the legacy codes that 1.8 to 1.12 use for scoreboards and titles of
/// windows, cut to a length without leaving half a code behind.
pub(super) fn legacy(value: &Text, limit: usize) -> String {
    clip(&value.to_legacy_lossy(), limit)
}

pub(super) fn clip(value: &str, limit: usize) -> String {
    let mut out: String = value.chars().take(limit).collect();
    while out.ends_with('§') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_is_written_as_each_release_reads_it() {
        let text = "Join? "
            .into_text()
            .add_child("[ACCEPT]".on_click_run_command("/party accept Someone"));
        let written = |protocol| {
            let mut out = Vec::new();
            write(protocol, &text, &mut out).unwrap();
            String::from_utf8_lossy(&out).into_owned()
        };
        for protocol in [47, V1_16, V1_19, V1_20_3 - 1] {
            let json = r#""clickEvent":{"action":"run_command","value":"/party accept Someone"}"#;
            assert!(written(protocol).contains(json), "{}", written(protocol));
        }
        for protocol in [V1_20_3, V1_21_4] {
            let nbt = written(protocol);
            assert!(
                nbt.contains("clickEvent") && nbt.contains("\u{5}value"),
                "{nbt}"
            );
        }
        for protocol in [V1_21_5, V1_21_11] {
            let nbt = written(protocol);
            let new = nbt.contains("click_event") && nbt.contains("\u{7}command");
            assert!(new && !nbt.contains("clickEvent"), "{nbt}");
        }
    }
}
