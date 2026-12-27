//! What players see when something big happens, `effects.toml`. The defaults are
//! only in the file.

use valence::prelude::{bevy_ecs, Resource};
use valence::protocol::packets::play::particle_s2c::Particle;

use super::Mistakes;

/// The default effects, with comments.
pub const EFFECTS_FILE: &str = include_str!("effects.toml");

/// The most effects of one moment, and particles of one effect.
const MOST: usize = 8;
const PARTICLES: i32 = 200;

/// Something that is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    Kill,
    FinalKill,
    Bed,
    Win,
    LevelUp,
}

const ALL: [&str; 5] = ["kill", "final_kill", "bed", "win", "level_up"];

#[derive(Clone, Debug, PartialEq)]
pub enum Visual {
    Lightning,
    Particles {
        particle: Particle,
        count: i32,
        spread: f32,
    },
}

/// The particles that every release has.
fn particle(name: &str) -> Option<Particle> {
    Some(match name {
        "angry_villager" => Particle::AngryVillager,
        "cloud" => Particle::Cloud,
        "crit" => Particle::Crit,
        "effect" => Particle::Effect,
        "enchant" => Particle::Enchant,
        "enchanted_hit" => Particle::EnchantedHit,
        "explosion" => Particle::Explosion,
        "explosion_emitter" => Particle::ExplosionEmitter,
        "firework" => Particle::Firework,
        "flame" => Particle::Flame,
        "happy_villager" => Particle::HappyVillager,
        "heart" => Particle::Heart,
        "large_smoke" => Particle::LargeSmoke,
        "lava" => Particle::Lava,
        "note" => Particle::Note,
        "poof" => Particle::Poof,
        "portal" => Particle::Portal,
        "smoke" => Particle::Smoke,
        "splash" => Particle::Splash,
        "witch" => Particle::Witch,
        _ => return None,
    })
}

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Visuals([Vec<Visual>; ALL.len()]);

impl Default for Visuals {
    fn default() -> Self {
        let file: toml::Table = EFFECTS_FILE.parse().expect("the effects can be read");
        Self(ALL.map(|key| read(&file[key]).expect("a default effect")))
    }
}

fn read(value: &toml::Value) -> Result<Vec<Visual>, String> {
    let wrong = || "must be a list, such as [\"lightning\", \"flame 20 0.5\"].".to_owned();
    let list = value.as_array().ok_or_else(wrong)?;
    if list.len() > MOST {
        return Err(format!("must have at most {MOST} effects."));
    }
    let texts = list.iter().map(|text| text.as_str().ok_or_else(wrong));
    texts.map(|text| visual(text?)).collect()
}

fn visual(text: &str) -> Result<Visual, String> {
    let words: Vec<_> = text.split_whitespace().collect();
    let (name, rest) = words
        .split_first()
        .ok_or("must not have an empty effect.")?;
    if *name == "lightning" && rest.is_empty() {
        return Ok(Visual::Lightning);
    }
    let particle = particle(name.strip_prefix("minecraft:").unwrap_or(name)).ok_or_else(|| {
        format!("{name} is no effect here. The comments in the included file list them.")
    })?;
    let count = rest.first().map_or(Ok(10), |word| word.parse());
    let spread = rest.get(1).map_or(Ok(0.5), |word| word.parse());
    match (count, spread) {
        (Ok(count), Ok(spread))
            if rest.len() <= 2
                && (1..=PARTICLES).contains(&count)
                && (0.0..=8.0).contains(&spread) =>
        {
            Ok(Visual::Particles {
                particle,
                count,
                spread,
            })
        }
        _ => Err(format!(
            "needs a number from 1 to {PARTICLES} after {name}, and then a spread from 0 to 8."
        )),
    }
}

impl Visuals {
    /// The effects of a file. What it leaves out is as in the default one. With
    /// errors the result is not to be used.
    pub fn build(file: &toml::Table, errors: &mut Mistakes) -> Self {
        let mut visuals = Self::default();
        for (key, value) in file {
            let Some(index) = ALL.iter().position(|known| known == key) else {
                let message = "is no moment of the game. Check the spelling.".to_owned();
                errors.push((key.clone(), message));
                continue;
            };
            match read(value) {
                Ok(list) => visuals.0[index] = list,
                Err(why) => errors.push((key.clone(), why)),
            }
        }
        visuals
    }

    pub fn get(&self, moment: Moment) -> &[Visual] {
        &self.0[moment as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(text: &str) -> (Visuals, Mistakes) {
        let mut errors = Vec::new();
        let visuals = Visuals::build(&text.parse().unwrap(), &mut errors);
        (visuals, errors)
    }

    #[test]
    fn the_default_file_has_every_moment_and_nothing_else() {
        let (visuals, errors) = build(EFFECTS_FILE);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(visuals, Visuals::default());
        assert_eq!(visuals.get(Moment::Kill), []);
        assert_eq!(visuals.get(Moment::FinalKill)[0], Visual::Lightning);
        assert!(matches!(
            visuals.get(Moment::LevelUp),
            [Visual::Particles { count: 30, .. }]
        ));
    }

    #[test]
    fn own_effects_are_used_and_mistakes_named() {
        let (visuals, errors) = build("final_kill = []\nkill = [\"minecraft:heart\"]");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(visuals.get(Moment::FinalKill), []);
        assert!(matches!(
            visuals.get(Moment::Kill),
            [Visual::Particles {
                particle: Particle::Heart,
                count: 10,
                ..
            }]
        ));
        for wrong in [
            "bed = \"flame\"",
            "bed = [1]",
            "bed = [\"\"]",
            "bed = [\"sonic_boom\"]",
            "bed = [\"lightning 3\"]",
            "bed = [\"flame 0\"]",
            "bed = [\"flame 5000\"]",
            "bed = [\"flame 5 NaN\"]",
            "bed = [\"flame 5 1 1\"]",
        ] {
            assert_eq!(build(wrong).1[0].0, "bed", "{wrong}");
        }
        assert_eq!(build("beds = []").1[0].0, "beds");
    }

    /// The comments in the file name them all, and no other.
    #[test]
    fn every_release_shows_the_particles_that_the_file_lists() {
        let (_, list) = EFFECTS_FILE.split_once("The particles:").unwrap();
        let (list, _) = list.split_once('.').unwrap();
        let names = list
            .split(',')
            .map(|name| name.trim_matches(|c: char| !c.is_alphanumeric()));
        let mut count = 0;
        for name in names {
            assert!(particle(name).is_some(), "{name}");
            assert!(crate::net::shows_everywhere(name), "{name}");
            count += 1;
        }
        assert_eq!(count, 20);
    }
}
