//! What players hear, `sounds.toml`. Every sound has a name here. The defaults
//! are only in the file.

use rustgate_sdk::link::sounds::plays_everywhere;
use valence::prelude::{bevy_ecs, Resource};
use valence::protocol::Sound;

use super::Mistakes;

/// The default sounds, with comments.
pub const SOUNDS_FILE: &str = include_str!("sounds.toml");

macro_rules! cues {
    ($($id:ident $key:literal)*) => {
        /// Something that is heard, by its name in `sounds.toml`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Cue { $($id,)* }

        const ALL: &[&str] = &[$($key,)*];
    };
}

cues! {
    Countdown "countdown"
    Start "start"
    Win "win"
    Loss "loss"
    Firework "firework"
    LevelUp "level_up"
    Lobby "lobby"
    Death "death"
    Respawn "respawn"
    Kill "kill"
    FinalKill "final_kill"
    ArrowHit "arrow_hit"
    Heartbeat "heartbeat"
    Bed "bed"
    OwnBed "own_bed"
    BedsGone "beds_gone"
    SuddenDeath "sudden_death"
    Generators "generators"
    Trap "trap"
    Click "click"
    Purchase "purchase"
    Refusal "refusal"
    Chest "chest"
    ChestClosed "chest_closed"
    EnderChest "ender_chest"
    EnderChestClosed "ender_chest_closed"
    ChestLocked "chest_locked"
    Bow "bow"
    Fireball "fireball"
    Tnt "tnt"
    EnderPearl "ender_pearl"
    Egg "egg"
    Thrown "thrown"
    Water "water"
    Tower "tower"
}

/// A sound and its pitch, or silence.
pub type Tone = Option<(Sound, f32)>;

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Sounds(Vec<Tone>);

impl Default for Sounds {
    fn default() -> Self {
        let file: toml::Table = SOUNDS_FILE.parse().expect("the sounds can be read");
        let tone = |key: &&str| read(&file[*key]).expect("a default sound");
        Self(ALL.iter().map(tone).collect())
    }
}

fn read(value: &toml::Value) -> Result<Tone, String> {
    let text = value
        .as_str()
        .ok_or_else(|| "must be in quotes, such as \"block.note_block.pling 1.5\".".to_owned())?;
    let mut words = text.split_whitespace();
    let Some(name) = words.next() else {
        return Ok(None);
    };
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let sound = plays_everywhere(name)
        .then(|| {
            let is = |sound: &Sound| {
                let ident = sound.to_ident();
                ident.as_str().strip_prefix("minecraft:") == Some(name) || ident.as_str() == name
            };
            Sound::ALL.into_iter().find(is)
        })
        .flatten()
        .ok_or_else(|| {
            format!("{name} is no sound that every release has. docs/customize.md lists them.")
        })?;
    let pitch = words.next().map_or(Ok(1.0), str::parse::<f32>);
    match (pitch, words.next()) {
        (Ok(pitch), None) if (0.4..=2.0).contains(&pitch) => Ok(Some((sound, pitch))),
        _ => Err("needs one pitch from 0.4 to 2 after the sound.".to_owned()),
    }
}

impl Sounds {
    /// The sounds of a file. What it leaves out is as in the default one. With
    /// errors the result is not to be used.
    pub fn build(file: &toml::Table, errors: &mut Mistakes) -> Self {
        let mut sounds = Self::default();
        for (key, value) in file {
            let Some(index) = ALL.iter().position(|known| known == key) else {
                let message = "is no sound of the game. Check the spelling.".to_owned();
                errors.push((key.clone(), message));
                continue;
            };
            match read(value) {
                Ok(tone) => sounds.0[index] = tone,
                Err(why) => errors.push((key.clone(), why)),
            }
        }
        sounds
    }

    pub fn get(&self, cue: Cue) -> Tone {
        self.0[cue as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(text: &str) -> (Sounds, Mistakes) {
        let mut errors = Vec::new();
        let sounds = Sounds::build(&text.parse().unwrap(), &mut errors);
        (sounds, errors)
    }

    #[test]
    fn the_default_file_has_every_sound_and_nothing_else() {
        let (sounds, errors) = build(SOUNDS_FILE);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(sounds, Sounds::default());
        assert!(sounds.0.iter().all(Option::is_some));
        assert_eq!(
            sounds.get(Cue::Thrown),
            Some((Sound::EntitySnowballThrow, 0.4))
        );
    }

    #[test]
    fn own_sounds_are_used_and_mistakes_named() {
        let (sounds, errors) = build("kill = \"\"\nbed = \"minecraft:entity.villager.yes 1.5\"");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(sounds.get(Cue::Kill), None);
        assert_eq!(sounds.get(Cue::Bed), Some((Sound::EntityVillagerYes, 1.5)));
        for wrong in [
            "bed = \"entity.villager.maybe\"",
            // Not on the oldest releases.
            "bed = \"entity.warden.roar\"",
            "bed = \"entity.villager.yes 3\"",
            "bed = \"entity.villager.yes NaN\"",
            "bed = \"entity.villager.yes 1 1\"",
            "bed = 1",
        ] {
            assert_eq!(build(wrong).1[0].0, "bed", "{wrong}");
        }
        assert_eq!(build("beds = \"\"").1[0].0, "beds");
    }

    #[test]
    fn the_guide_lists_every_sound() {
        let guide = include_str!("../../docs/customize.md");
        let playable = Sound::ALL.into_iter().map(|sound| sound.to_ident());
        for sound in playable {
            let name = sound.as_str();
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            if plays_everywhere(name) {
                assert!(guide.contains(&format!("`{name}`")), "{name} is not listed");
            }
        }
    }
}
