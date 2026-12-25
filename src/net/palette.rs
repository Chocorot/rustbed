use anyhow::{ensure, Result};
use valence::protocol::{Decode, VarInt};

pub(super) struct Palette {
    pub(super) bits: u8,
    pub(super) values: Vec<u64>,
    pub(super) words: Vec<u64>,
}

impl Palette {
    pub(super) fn read(body: &mut &[u8], max_indirect: u8, entries: usize) -> Result<Self> {
        let bits = u8::decode(body)?;
        ensure!(bits <= 32, "invalid chunk palette bit width");
        let values = if bits == 0 {
            vec![VarInt::decode(body)?.0 as u64]
        } else if bits <= max_indirect {
            let size = VarInt::decode(body)?.0;
            ensure!(
                (1..=(1 << bits)).contains(&size),
                "invalid chunk palette size"
            );
            (0..size)
                .map(|_| Ok(VarInt::decode(body)?.0 as u64))
                .collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        let word_count = VarInt::decode(body)?.0;
        let expected = if bits == 0 {
            0
        } else {
            entries.div_ceil(64 / usize::from(bits))
        };
        ensure!(
            usize::try_from(word_count).ok() == Some(expected),
            "invalid chunk palette length"
        );
        let words = (0..expected)
            .map(|_| u64::decode(body))
            .collect::<Result<_>>()?;
        Ok(Self {
            bits,
            values,
            words,
        })
    }

    /// The stored number: a palette index, or the value itself without a palette.
    pub(super) fn raw(&self, index: usize) -> u64 {
        let per_word = 64 / usize::from(self.bits);
        let offset = index % per_word * usize::from(self.bits);
        (self.words[index / per_word] >> offset) & ((1 << self.bits) - 1)
    }

    pub(super) fn at(&self, index: usize) -> Result<u64> {
        if self.bits == 0 {
            return Ok(self.values[0]);
        }
        let raw = self.raw(index);
        if self.values.is_empty() {
            Ok(raw)
        } else {
            self.values
                .get(raw as usize)
                .copied()
                .ok_or_else(|| anyhow::anyhow!("invalid palette index"))
        }
    }
}
