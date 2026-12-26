//! Reads `config.toml` and `gameplay.toml` and checks them, so that a mistake
//! is named with its file and line and never reaches the game.

use std::fs;
use std::io;

use serde::de::DeserializeOwned;
use toml_edit::{ImDocument, Item};

use super::folder::{DataDir, GAMEPLAY_NAME, SETTINGS_NAME};
use crate::arena::Mode;
use crate::config::{Gameplay, Prices, Settings, UpgradeCosts};

/// A day, the longest time that a setting in ticks may name.
const MAX_TICKS: f64 = 20.0 * 60.0 * 60.0 * 24.0;

#[derive(Debug)]
pub struct Config {
    pub settings: Settings,
    pub gameplay: Gameplay,
    /// Mistakes that the server can live with.
    pub warnings: Vec<String>,
}

/// Both files, or every mistake that keeps them from being used.
pub fn read(dir: &DataDir) -> Result<Config, Vec<String>> {
    let settings = File::read(dir, SETTINGS_NAME).map(|(mut file, settings)| {
        check_settings(&mut file, &settings);
        (file, settings)
    });
    let gameplay = File::read(dir, GAMEPLAY_NAME).map(|(mut file, gameplay)| {
        check_gameplay(&mut file, &gameplay);
        (file, gameplay)
    });
    match (settings, gameplay) {
        (Ok((one, settings)), Ok((two, gameplay)))
            if one.errors.is_empty() && two.errors.is_empty() =>
        {
            Ok(Config {
                settings,
                gameplay,
                warnings: [one.warnings, two.warnings].concat(),
            })
        }
        (settings, gameplay) => {
            let mut errors = Vec::new();
            match settings {
                Ok((file, _)) => errors.extend(file.errors),
                Err(error) => errors.push(error),
            }
            match gameplay {
                Ok((file, _)) => errors.extend(file.errors),
                Err(error) => errors.push(error),
            }
            Err(errors)
        }
    }
}

/// A file that parsed, and what is wrong with its values.
struct File {
    name: &'static str,
    text: String,
    document: Option<ImDocument<String>>,
    errors: Vec<String>,
    warnings: Vec<String>,
}

impl File {
    fn read<T: DeserializeOwned>(dir: &DataDir, name: &'static str) -> Result<(Self, T), String> {
        let text = match fs::read_to_string(dir.file(name)) {
            Ok(text) => text,
            // A file that is not there lists nothing: all defaults.
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(format!("{name} cannot be read: {error}.")),
        };
        // Some Windows editors start a file with a byte order mark.
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned();
        let value = toml::from_str(&text).map_err(|error| {
            let place = match error.span() {
                Some(span) => format!("{name} line {}", line(&text, span.start)),
                None => name.to_owned(),
            };
            let message = error.message().trim_end_matches('.');
            format!("{place}: {message}. Correct the line, or delete it to use the default.")
        })?;
        let document = ImDocument::parse(text.clone()).ok();
        let file = Self {
            name,
            text,
            document,
            errors: Vec::new(),
            warnings: Vec::new(),
        };
        Ok((file, value))
    }

    /// The file and line of a key such as `combat.health`.
    fn place(&self, key: &str) -> String {
        let found = self.document.as_ref().and_then(|document| {
            let mut item: &Item = document.as_item();
            for part in key.split('.') {
                item = match part.parse::<usize>() {
                    Ok(index) => item.get(index)?,
                    Err(_) => item.get(part)?,
                };
            }
            item.span()
        });
        match found {
            Some(span) => format!("{} line {}", self.name, line(&self.text, span.start)),
            None => self.name.to_owned(),
        }
    }

    fn error(&mut self, key: &str, message: impl std::fmt::Display) {
        let place = self.place(key);
        self.errors.push(format!("{place}: {key} {message}"));
    }

    fn warn(&mut self, key: &str, message: &str) {
        let place = self.place(key);
        self.warnings.push(format!("{place}: {key} {message}"));
    }

    /// NaN is in no range, so it is refused too.
    fn range(&mut self, key: &str, value: f64, low: f64, high: f64) {
        if !(low..=high).contains(&value) {
            let message = format!("must be from {low} to {high}, not {value}.");
            self.error(key, message);
        }
    }
}

fn line(text: &str, offset: usize) -> usize {
    let before = &text.as_bytes()[..offset.min(text.len())];
    1 + before.iter().filter(|&&byte| byte == b'\n').count()
}

fn check_settings(file: &mut File, settings: &Settings) {
    if settings.address.parse::<std::net::SocketAddr>().is_err() {
        file.error(
            "address",
            "must be an IP address and port, such as 127.0.0.1:25565 or 0.0.0.0:25565.",
        );
    }
    file.range("max_players", settings.max_players as f64, 1.0, 1000.0);
    file.range(
        "countdown_seconds",
        f64::from(settings.countdown_seconds),
        0.0,
        3600.0,
    );
    for (mode, &players) in &settings.minimum_players {
        let key = format!("minimum_players.{mode}");
        match Mode::ALL.iter().find(|known| known.command() == mode) {
            Some(known) => file.range(&key, players as f64, 2.0, known.capacity() as f64),
            None => file.warn(&key, "is no mode, so it does nothing. Check the spelling."),
        }
    }
}

fn check_gameplay(file: &mut File, gameplay: &Gameplay) {
    let combat = &gameplay.combat;
    for (name, value, low, high) in [
        ("health", combat.health, 1.0, 1024.0),
        ("smite_damage", combat.smite_damage, 0.0, 1024.0),
        ("fist_damage", combat.fist_damage, 0.0, 1000.0),
        (
            "wooden_sword_damage",
            combat.wooden_sword_damage,
            0.0,
            1000.0,
        ),
        ("stone_sword_damage", combat.stone_sword_damage, 0.0, 1000.0),
        ("iron_sword_damage", combat.iron_sword_damage, 0.0, 1000.0),
        ("sharpness_bonus", combat.sharpness_bonus, 0.0, 1000.0),
        (
            "critical_multiplier",
            combat.critical_multiplier,
            0.0,
            100.0,
        ),
        ("knockback", combat.knockback, 0.0, 100.0),
        ("sprint_knockback", combat.sprint_knockback, 0.0, 100.0),
        ("knockback_up", combat.knockback_up, 0.0, 100.0),
    ] {
        file.range(&format!("combat.{name}"), value.into(), low, high);
    }
    for (key, value, low, high) in [
        ("combat.attack_reach", combat.attack_reach, 1.0, 64.0),
        ("combat.block_reach", combat.block_reach, 1.0, 64.0),
        (
            "combat.safe_fall_blocks",
            combat.safe_fall_blocks,
            0.0,
            4096.0,
        ),
        (
            "speeds.attack_speed",
            gameplay.speeds.attack_speed,
            0.0,
            1024.0,
        ),
        (
            "projectiles.gravity",
            gameplay.projectiles.gravity,
            0.0,
            10.0,
        ),
        ("projectiles.drag", gameplay.projectiles.drag, 0.0, 1.0),
        (
            "healing.amount",
            gameplay.healing.amount.into(),
            0.0,
            1024.0,
        ),
    ] {
        file.range(key, value, low, high);
    }
    check_feel(file, gameplay);
    let rates = &gameplay.generators;
    let rounds = &gameplay.rounds;
    for (key, value, low) in [
        ("combat.hurt_ticks", combat.hurt_ticks, 0.0),
        (
            "combat.spawn_protection_ticks",
            combat.spawn_protection_ticks,
            0.0,
        ),
        ("combat.kill_credit_ticks", combat.kill_credit_ticks, 0.0),
        (
            "healing.interval_ticks",
            gameplay.healing.interval_ticks,
            0.0,
        ),
        ("generators.iron_ticks", rates.iron_ticks, 1.0),
        ("generators.gold_ticks", rates.gold_ticks, 1.0),
        ("generators.team_iron_ticks", rates.team_iron_ticks, 1.0),
        ("generators.team_gold_ticks", rates.team_gold_ticks, 1.0),
        ("generators.diamond_ticks", rates.diamond_ticks, 1.0),
        ("generators.diamond_two_ticks", rates.diamond_two_ticks, 1.0),
        (
            "generators.diamond_three_ticks",
            rates.diamond_three_ticks,
            1.0,
        ),
        ("generators.emerald_ticks", rates.emerald_ticks, 1.0),
        ("generators.emerald_two_ticks", rates.emerald_two_ticks, 1.0),
        (
            "generators.emerald_three_ticks",
            rates.emerald_three_ticks,
            1.0,
        ),
        (
            "generators.team_emerald_ticks",
            rates.team_emerald_ticks,
            1.0,
        ),
        (
            "generators.team_emerald_two_ticks",
            rates.team_emerald_two_ticks,
            1.0,
        ),
        (
            "generators.team_emerald_three_ticks",
            rates.team_emerald_three_ticks,
            1.0,
        ),
        (
            "generators.forge_emerald_ticks",
            rates.forge_emerald_ticks,
            1.0,
        ),
        (
            "generators.pickup_delay_ticks",
            rates.pickup_delay_ticks,
            0.0,
        ),
        ("rounds.respawn_ticks", rounds.respawn_ticks, 0.0),
        ("rounds.results_ticks", rounds.results_ticks, 0.0),
        ("rounds.pickup_delay_ticks", rounds.pickup_delay_ticks, 0.0),
        (
            "rounds.item_lifetime_ticks",
            rounds.item_lifetime_ticks,
            1.0,
        ),
    ] {
        file.range(key, value as f64, low, MAX_TICKS);
    }
    for (name, limit) in [
        ("iron_limit", rates.iron_limit),
        ("gold_limit", rates.gold_limit),
        ("diamond_limit", rates.diamond_limit),
        ("emerald_limit", rates.emerald_limit),
    ] {
        file.range(&format!("generators.{name}"), limit.into(), 1.0, 127.0);
    }
    file.range(
        "generators.forge_speed",
        rates.forge_speed as f64,
        1.0,
        1000.0,
    );
    check_prices(file, "prices", &gameplay.prices.0, &Prices::default().0);
    let upgrades = UpgradeCosts::default().0;
    check_prices(file, "upgrades", &gameplay.upgrades.0, &upgrades);
    for (index, entry) in gameplay.timeline.events.iter().enumerate() {
        let key = format!("timeline.events.{index}.at_seconds");
        file.range(&key, entry.at_seconds as f64, 1.0, MAX_TICKS / 20.0);
        let before = &gameplay.timeline.events[..index];
        if before.iter().any(|other| other.step == entry.step) {
            let key = format!("timeline.events.{index}.step");
            file.error(&key, "is listed twice. Keep one of them.");
        }
    }
}

/// The numbers of knockback, projectiles, explosions and movement.
fn check_feel(file: &mut File, gameplay: &Gameplay) {
    let combat = &gameplay.combat;
    let speeds = &gameplay.speeds;
    let shots = &gameplay.projectiles;
    let rounds = &gameplay.rounds;
    for (key, value, low, high) in [
        (
            "combat.diamond_sword_damage",
            f64::from(combat.diamond_sword_damage),
            0.0,
            1000.0,
        ),
        (
            "combat.sprint_knockback_up",
            f64::from(combat.sprint_knockback_up),
            0.0,
            1000.0,
        ),
        (
            "combat.knockback_up_max",
            f64::from(combat.knockback_up_max),
            0.0,
            1000.0,
        ),
        (
            "combat.motion_kept",
            f64::from(combat.motion_kept),
            0.0,
            1.0,
        ),
        (
            "combat.punch_knockback",
            f64::from(combat.punch_knockback),
            0.0,
            1000.0,
        ),
        (
            "combat.punch_knockback_up",
            f64::from(combat.punch_knockback_up),
            0.0,
            1000.0,
        ),
        (
            "combat.resistance_per_level",
            f64::from(combat.resistance_per_level),
            0.0,
            1.0,
        ),
        (
            "combat.strength_per_level",
            f64::from(combat.strength_per_level),
            0.0,
            1000.0,
        ),
        ("combat.rewind_ticks", combat.rewind_ticks as f64, 0.0, 20.0),
        (
            "combat.explosion_fall_multiplier",
            f64::from(combat.explosion_fall_multiplier),
            0.0,
            1.0,
        ),
        ("combat.afk_ticks", combat.afk_ticks as f64, 0.0, MAX_TICKS),
        ("speeds.movement", speeds.movement, 0.0, 1.0),
        ("speeds.speed_per_level", speeds.speed_per_level, 0.0, 10.0),
        (
            "speeds.slowness_per_level",
            speeds.slowness_per_level,
            0.0,
            1.0,
        ),
        ("speeds.haste_per_level", speeds.haste_per_level, 0.0, 10.0),
        ("speeds.mining_leniency", speeds.mining_leniency, 0.0, 1.0),
        (
            "speeds.spectator_flying",
            f64::from(speeds.spectator_flying),
            0.0,
            1.0,
        ),
        (
            "speeds.spectator_flying_step",
            f64::from(speeds.spectator_flying_step),
            0.0,
            0.25,
        ),
        ("projectiles.arrow_speed", shots.arrow_speed, 0.0, 20.0),
        (
            "projectiles.arrow_damage",
            f64::from(shots.arrow_damage),
            0.0,
            1000.0,
        ),
        (
            "projectiles.bow_full_ticks",
            shots.bow_full_ticks as f64,
            1.0,
            1200.0,
        ),
        (
            "projectiles.arrow_lifetime_ticks",
            shots.arrow_lifetime_ticks as f64,
            1.0,
            MAX_TICKS,
        ),
        ("projectiles.throw_speed", shots.throw_speed, 0.0, 20.0),
        ("projectiles.throw_gravity", shots.throw_gravity, 0.0, 10.0),
        ("projectiles.throw_drag", shots.throw_drag, 0.0, 1.0),
        (
            "projectiles.pearl_damage",
            f64::from(shots.pearl_damage),
            0.0,
            1000.0,
        ),
        (
            "projectiles.egg_blocks",
            f64::from(shots.egg_blocks),
            0.0,
            512.0,
        ),
        (
            "projectiles.max_per_player",
            shots.max_per_player as f64,
            1.0,
            256.0,
        ),
        (
            "projectiles.fireball_speed",
            shots.fireball_speed,
            0.0,
            10.0,
        ),
        (
            "projectiles.fireball_acceleration",
            shots.fireball_acceleration,
            0.0,
            1.0,
        ),
        ("projectiles.fireball_drag", shots.fireball_drag, 0.0, 1.0),
        (
            "projectiles.fireball_cooldown_ticks",
            shots.fireball_cooldown_ticks as f64,
            0.0,
            MAX_TICKS,
        ),
        (
            "projectiles.fireball_lifetime_ticks",
            shots.fireball_lifetime_ticks as f64,
            1.0,
            MAX_TICKS,
        ),
        (
            "projectiles.fireball_power",
            f64::from(shots.fireball_power),
            0.0,
            10.0,
        ),
        (
            "projectiles.fireball_damage",
            f64::from(shots.fireball_damage),
            0.0,
            1000.0,
        ),
        ("projectiles.fireball_push", shots.fireball_push, 0.0, 10.0),
        (
            "projectiles.fireball_push_up",
            shots.fireball_push_up,
            0.0,
            10.0,
        ),
        (
            "projectiles.tnt_fuse_ticks",
            shots.tnt_fuse_ticks as f64,
            1.0,
            MAX_TICKS,
        ),
        (
            "projectiles.tnt_power",
            f64::from(shots.tnt_power),
            0.0,
            10.0,
        ),
        (
            "projectiles.tnt_damage",
            f64::from(shots.tnt_damage),
            0.0,
            1000.0,
        ),
        ("projectiles.tnt_push", shots.tnt_push, 0.0, 10.0),
        ("projectiles.tnt_push_up", shots.tnt_push_up, 0.0, 10.0),
        (
            "projectiles.self_damage",
            f64::from(shots.self_damage),
            0.0,
            10.0,
        ),
        (
            "projectiles.explosions_per_tick",
            shots.explosions_per_tick as f64,
            1.0,
            256.0,
        ),
        ("projectiles.item_speed", shots.item_speed, 0.0, 4.0),
        ("projectiles.item_up", shots.item_up, 0.0, 4.0),
        ("projectiles.item_gravity", shots.item_gravity, 0.0, 1.0),
        ("projectiles.item_drag", shots.item_drag, 0.0, 1.0),
        (
            "rounds.rejoin_ticks",
            rounds.rejoin_ticks as f64,
            0.0,
            MAX_TICKS,
        ),
        ("rounds.split_radius", rounds.split_radius, 0.0, 16.0),
        ("rounds.merge_radius", rounds.merge_radius, 0.0, 4.0),
    ] {
        file.range(key, value, low, high);
    }
}

fn check_prices(
    file: &mut File,
    table: &str,
    listed: &std::collections::BTreeMap<String, crate::config::Price>,
    known: &std::collections::BTreeMap<String, crate::config::Price>,
) {
    for (id, price) in listed {
        let key = format!("{table}.{id}");
        if known.contains_key(id) {
            let amount = format!("{key}.amount");
            file.range(&amount, price.amount.into(), 1.0, 127.0);
            if let Some(team) = price.team_amount {
                file.range(&format!("{key}.team_amount"), team.into(), 1.0, 127.0);
            }
        } else {
            file.warn(&key, "is not sold, so it does nothing. Check the spelling.");
        }
    }
}
