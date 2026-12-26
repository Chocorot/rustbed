//! Who may come in. The game and the network tasks share it, so a change made
//! by a command holds for the next login and the next server list ping.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use serde::{Deserialize, Serialize};
use valence::prelude::{bevy_ecs, Resource, Uuid};

use crate::config::Settings;

pub const STOPPING: &str = "The server is stopping.";
pub const RESTARTING: &str = "The server is restarting. Join again in a moment.";
const FULL: &str = "Rustbed is full.";
const DUPLICATE: &str = "This account is already connected.";

/// One ban, as kept in `data/bans.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ban {
    /// Unknown when a player was banned who was not online.
    #[serde(default)]
    pub uuid: Option<Uuid>,
    pub name: String,
    #[serde(default)]
    pub reason: String,
}

impl Ban {
    pub fn message(&self) -> String {
        if self.reason.is_empty() {
            "You are banned from this server.".to_owned()
        } else {
            format!("You are banned from this server: {}", self.reason)
        }
    }

    /// An account is known by its ID. A name alone counts when the ID is not
    /// known, and without account checks, where the ID follows from the name.
    fn holds(&self, uuid: Uuid, name: &str, offline: bool) -> bool {
        self.uuid == Some(uuid)
            || ((self.uuid.is_none() || offline) && self.name.eq_ignore_ascii_case(name))
    }
}

#[derive(Resource, Clone)]
pub struct Gate(Arc<Inner>);

struct Inner {
    motd: RwLock<String>,
    /// What F3 calls the server.
    name: RwLock<String>,
    max_players: AtomicUsize,
    skins: AtomicBool,
    bans: RwLock<Vec<Ban>>,
    online: Mutex<HashSet<Uuid>>,
    /// Why the server closes: `Closing` as a number, or 0 while it runs.
    closing: AtomicU8,
    offline: bool,
}

/// Why a server closes. A stop wins over a restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    Restart = 1,
    Stop = 2,
}

/// A player's place on the server. It is given back when dropped.
pub struct Admission {
    gate: Gate,
    uuid: Uuid,
}

impl Drop for Admission {
    fn drop(&mut self) {
        self.gate.0.online.lock().unwrap().remove(&self.uuid);
    }
}

impl Gate {
    pub fn new(settings: &Settings, offline: bool) -> Self {
        Self(Arc::new(Inner {
            motd: RwLock::new(settings.motd.clone()),
            name: RwLock::new("Rustbed".to_owned()),
            max_players: AtomicUsize::new(settings.max_players),
            skins: AtomicBool::new(settings.skins),
            bans: RwLock::default(),
            online: Mutex::default(),
            closing: AtomicU8::new(0),
            offline,
        }))
    }

    /// Takes over the settings that change without a restart.
    pub fn apply(&self, settings: &Settings) {
        *self.0.motd.write().unwrap() = settings.motd.clone();
        self.0
            .max_players
            .store(settings.max_players, Ordering::Relaxed);
        self.0.skins.store(settings.skins, Ordering::Relaxed);
    }

    pub fn rename(&self, name: String) {
        *self.0.name.write().unwrap() = name;
    }

    pub fn name(&self) -> String {
        self.0.name.read().unwrap().clone()
    }

    pub fn motd(&self) -> String {
        self.0.motd.read().unwrap().clone()
    }

    /// Whether skins are looked up for names without an account check.
    pub fn skins(&self) -> bool {
        self.0.skins.load(Ordering::Relaxed)
    }

    pub fn max_players(&self) -> usize {
        self.0.max_players.load(Ordering::Relaxed)
    }

    pub fn online(&self) -> usize {
        self.0.online.lock().unwrap().len()
    }

    /// Lets nobody else in.
    pub fn close(&self, why: Closing) {
        self.0.closing.fetch_max(why as u8, Ordering::SeqCst);
    }

    pub fn closing(&self) -> Option<Closing> {
        match self.0.closing.load(Ordering::SeqCst) {
            0 => None,
            1 => Some(Closing::Restart),
            _ => Some(Closing::Stop),
        }
    }

    /// What those who are sent away while the server closes are told.
    pub fn farewell(&self) -> Option<&'static str> {
        self.closing().map(|why| match why {
            Closing::Restart => RESTARTING,
            Closing::Stop => STOPPING,
        })
    }

    /// Why nobody can come in now, before it is known who asks.
    pub fn refusal(&self) -> Option<&'static str> {
        if let Some(farewell) = self.farewell() {
            Some(farewell)
        } else if self.online() >= self.max_players() {
            Some(FULL)
        } else {
            None
        }
    }

    /// Lets a player in, or says why not.
    pub fn admit(&self, uuid: Uuid, name: &str) -> Result<Admission, String> {
        let ban = self.0.bans.read().unwrap();
        if let Some(ban) = ban.iter().find(|ban| ban.holds(uuid, name, self.0.offline)) {
            return Err(ban.message());
        }
        let mut online = self.0.online.lock().unwrap();
        if let Some(farewell) = self.farewell() {
            return Err(farewell.to_owned());
        }
        if online.contains(&uuid) {
            return Err(DUPLICATE.to_owned());
        }
        if online.len() >= self.max_players() {
            return Err(FULL.to_owned());
        }
        online.insert(uuid);
        Ok(Admission {
            gate: self.clone(),
            uuid,
        })
    }

    pub fn bans(&self) -> Vec<Ban> {
        self.0.bans.read().unwrap().clone()
    }

    pub fn set_bans(&self, bans: Vec<Ban>) {
        *self.0.bans.write().unwrap() = bans;
    }

    /// Adds a ban in place of an older one of the same name.
    pub fn ban(&self, ban: Ban) {
        let mut bans = self.0.bans.write().unwrap();
        bans.retain(|old| !old.name.eq_ignore_ascii_case(&ban.name));
        bans.push(ban);
    }

    /// Whether there was a ban of this name to lift.
    pub fn unban(&self, name: &str) -> bool {
        let mut bans = self.0.bans.write().unwrap();
        let before = bans.len();
        bans.retain(|ban| !ban.name.eq_ignore_ascii_case(name));
        bans.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_and_bans_decide_who_comes_in() {
        let settings = Settings {
            max_players: 1,
            ..Settings::default()
        };
        let gate = Gate::new(&settings, false);
        let [one, two] = [1, 2].map(Uuid::from_u128);
        let first = gate.admit(one, "One").unwrap();
        assert_eq!(gate.admit(one, "One").err().unwrap(), DUPLICATE);
        assert_eq!(gate.admit(two, "Two").err().unwrap(), FULL);
        assert_eq!(gate.refusal(), Some(FULL));
        drop(first);
        assert_eq!(gate.refusal(), None);

        gate.ban(Ban {
            uuid: Some(one),
            name: "One".into(),
            reason: "cheating".into(),
        });
        // The ID counts whatever the account is called now.
        let refused = gate.admit(one, "Renamed").err().unwrap();
        assert!(refused.ends_with("cheating"), "{refused}");
        // Another account that took the name is not banned.
        drop(gate.admit(two, "one").unwrap());
        assert!(gate.unban("ONE"));
        drop(gate.admit(one, "One").unwrap());

        gate.ban(Ban {
            uuid: None,
            name: "Two".into(),
            reason: String::new(),
        });
        assert!(gate.admit(two, "two").is_err());
        gate.close(Closing::Restart);
        assert_eq!(gate.refusal(), Some(RESTARTING));
        gate.close(Closing::Stop);
        gate.close(Closing::Restart);
        assert_eq!(gate.refusal(), Some(STOPPING));
    }
}
