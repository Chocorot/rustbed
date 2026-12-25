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
        return binary(value, out);
    }
    if protocol < V1_16 && serde_json::to_string(value)?.contains("\"color\":\"#") {
        return Text::text(value.to_legacy_lossy()).encode(out);
    }
    value.encode(out)
}

fn binary(value: &Text, out: &mut Vec<u8>) -> Result<()> {
    match serde_json::to_value(value)? {
        Json::Object(map) => {
            let compound = compound(map);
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

/// Events and insertions are left out: Rustbed has no use for them, and their
/// form changed in 1.21.5.
pub(super) fn compound(map: Map<String, Json>) -> Compound {
    let mut out = Compound::new();
    for (key, value) in map {
        if matches!(key.as_str(), "clickEvent" | "hoverEvent" | "insertion") {
            continue;
        }
        let value = match value {
            Json::Bool(value) => Value::Byte(value.into()),
            Json::String(value) => Value::String(value),
            Json::Number(value) => Value::Int(value.as_i64().unwrap_or(0) as i32),
            // Lists of components must hold one kind of tag, so all are compounds.
            Json::Array(values) => {
                Value::List(List::Compound(values.into_iter().map(component).collect()))
            }
            Json::Object(value) => Value::Compound(compound(value)),
            Json::Null => continue,
        };
        out.insert(key, value);
    }
    out
}

pub(super) fn component(value: Json) -> Compound {
    match value {
        Json::Object(map) => compound(map),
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
