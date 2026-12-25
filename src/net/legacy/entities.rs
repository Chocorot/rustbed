use anyhow::Result;
use valence::nbt;
use valence::prelude::*;
use valence::protocol::{Decode, VarInt};

/// Steps over a 1.20.1 metadata value. Returns false for a type whose size is
/// unknown, after which the remaining fields cannot be read.
pub(in crate::net) fn skip(kind: i32, source: &mut &[u8]) -> Result<bool> {
    match kind {
        0 | 8 => {
            u8::decode(source)?;
        }
        3 => {
            f32::decode(source)?;
        }
        6 => {
            Option::<Text>::decode(source)?;
        }
        7 => {
            ItemStack::decode(source)?;
        }
        1 | 12 | 14 | 15 | 19 | 20 | 21 | 22 | 24 | 25 => {
            VarInt::decode(source)?;
        }
        2 => {
            valence::protocol::VarLong::decode(source)?;
        }
        4 => {
            <&str>::decode(source)?;
        }
        5 => {
            Text::decode(source)?;
        }
        9 => {
            Vec3::decode(source)?;
        }
        10 => {
            BlockPos::decode(source)?;
        }
        11 => {
            Option::<BlockPos>::decode(source)?;
        }
        13 => {
            Option::<Uuid>::decode(source)?;
        }
        16 => {
            nbt::Compound::decode(source)?;
        }
        18 => {
            for _ in 0..3 {
                VarInt::decode(source)?;
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}
