//! Looking into NBT data, where any field may be missing or of another type.

use valence::nbt::{Compound, List, Value};

pub fn int(compound: &Compound, key: &str) -> Option<i64> {
    match compound.get(key)? {
        Value::Byte(value) => Some((*value).into()),
        Value::Short(value) => Some((*value).into()),
        Value::Int(value) => Some((*value).into()),
        Value::Long(value) => Some(*value),
        _ => None,
    }
}

pub fn string<'a>(compound: &'a Compound, key: &str) -> Option<&'a str> {
    match compound.get(key)? {
        Value::String(value) => Some(value),
        _ => None,
    }
}

pub fn child<'a>(compound: &'a Compound, key: &str) -> Option<&'a Compound> {
    match compound.get(key)? {
        Value::Compound(value) => Some(value),
        _ => None,
    }
}

pub fn compounds<'a>(compound: &'a Compound, key: &str) -> &'a [Compound] {
    match compound.get(key) {
        Some(Value::List(List::Compound(list))) => list,
        _ => &[],
    }
}
