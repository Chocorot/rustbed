//! Maps made in Minecraft: reading them, checking them and keeping the list of
//! those in use. `docs/maps.md` says how to make one.

mod build;
mod check;
mod draft;
pub mod files;
mod library;
pub mod lobby;
mod markers;
mod meta;
pub mod places;
mod schem;

use std::path::PathBuf;
use std::sync::Arc;

use rustgate_sdk::worlds::{convert, nbt, source, world};
use valence::prelude::*;

use crate::config::{Gameplay, Generators, Settings};
use crate::game::commands::{Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use crate::game::lobby::NewLobby;
use crate::game::matches::Maps;
use crate::game::signals::Reloaded;
use crate::game::GameSet;
pub use draft::Draft;
pub use library::Report;
pub use lobby::Lobby;
pub use places::valid_id;

/// The folder that the maps are in.
#[derive(Resource, Clone)]
pub struct MapsDir(pub PathBuf);

impl Default for MapsDir {
    fn default() -> Self {
        Self("maps".into())
    }
}

/// Reads the maps again. Matches that are running keep theirs.
#[derive(Event, Clone, Copy, Debug, Default)]
pub struct ReloadMaps;

/// What the last load found, a few lines for each map.
#[derive(Resource, Default)]
pub struct Catalog(Vec<Vec<String>>);

/// The maps of the folder, with the included ones written into it first. If the
/// folder cannot be used, the included ones are played from the program.
fn load_all(dir: &MapsDir, rates: &Generators, lobby: &str) -> Vec<Report> {
    let loaded =
        library::unpack_included(&dir.0).and_then(|()| library::load_folder(&dir.0, rates, lobby));
    loaded.unwrap_or_else(|error| {
        tracing::warn!(
            "Cannot use the maps folder {}: {error:#}. Playing the included maps.",
            dir.0.display()
        );
        included()
    })
}

/// The included maps, straight from the program.
pub fn included() -> Vec<Report> {
    library::INCLUDED
        .iter()
        .map(|(name, bundle)| library::included(name, bundle))
        .collect()
}

/// Puts what was loaded to use, and says what could not be.
fn apply(reports: &[Report]) -> (Vec<Arc<crate::map::Map>>, Catalog) {
    for report in reports {
        let lines = report.lines();
        if !report.loaded() {
            tracing::warn!("Skipped the map {}", lines.join("\n"));
        }
        for mistake in &report.misplaced {
            tracing::warn!("{}: {mistake}. The file is not used.", report.name);
        }
    }
    let maps = reports.iter().filter_map(|report| report.map.clone());
    let catalog = reports
        .iter()
        .map(|report| report.lines()[..1].to_vec())
        .collect();
    (maps.collect(), Catalog(catalog))
}

/// The maps of a server: those in `MapsDir`, read at once. Add it after
/// `GamePlugin`, whose plain built-in maps it replaces.
pub struct HostedMaps;

impl Plugin for HostedMaps {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapsDir>();
        let dir = app.world().resource::<MapsDir>().clone();
        app.init_resource::<Gameplay>().init_resource::<Settings>();
        let wanted = app.world().resource::<Settings>().lobby.clone();
        let rates = &app.world().resource::<Gameplay>().generators;
        let reports = load_all(&dir, rates, &wanted);
        let (maps, catalog) = apply(&reports);
        tracing::info!("Loaded {} maps from {}", maps.len(), dir.0.display());
        let found = library::report_of_lobby(&reports, &wanted);
        if found.is_none_or(|report| report.name != wanted) {
            tracing::warn!("The lobby {wanted:?} of config.toml cannot be used. Using another.");
        }
        let lobby = found.and_then(|report| report.lobby.clone()).or_else(|| {
            let (name, bundle) = library::INCLUDED[0];
            library::included(name, bundle).lobby
        });
        if let Some(lobby) = lobby {
            app.insert_resource(lobby);
        }
        app.insert_resource(Maps(maps)).insert_resource(catalog);
    }
}

/// What `reload` changes.
#[derive(bevy_ecs::system::SystemParam)]
struct Loaded<'w> {
    maps: ResMut<'w, Maps>,
    catalog: ResMut<'w, Catalog>,
    lobby: ResMut<'w, Lobby>,
    lobbies: EventWriter<'w, NewLobby>,
}

fn reload(
    mut requests: EventReader<ReloadMaps>,
    mut reloaded: EventReader<Reloaded>,
    dir: Option<Res<MapsDir>>,
    gameplay: Res<Gameplay>,
    settings: Res<Settings>,
    mut loaded: Loaded,
) {
    let Some(dir) = dir else {
        requests.clear();
        reloaded.clear();
        return;
    };
    // The `reload` command means the maps too.
    if requests.read().count() + reloaded.read().count() == 0 {
        return;
    }
    let Loaded { maps, catalog, .. } = &mut loaded;
    let mut reports = load_all(&dir, &gameplay.generators, &settings.lobby);
    // A mistake in a places.toml keeps what stood there before.
    for report in reports.iter_mut().filter(|r| !r.misplaced.is_empty()) {
        let old = maps.0.iter().find(|map| map.name == report.name);
        if let (Some(new), Some(old)) = (report.map.as_mut().and_then(Arc::get_mut), old) {
            new.places = old.places.clone();
        }
    }
    (maps.0, **catalog) = apply(&reports);
    tracing::info!("Loaded {} maps from {}", maps.0.len(), dir.0.display());
    let found = library::report_of_lobby(&reports, &settings.lobby);
    let Some((found, new)) = found.and_then(|found| Some((found, found.lobby.as_ref()?))) else {
        return;
    };
    let lobby = &mut loaded.lobby;
    let mut new = new.clone();
    if new.name == lobby.name && !found.misplaced.is_empty() {
        new.set_places(lobby.places.clone());
    }
    let same = new.name == lobby.name
        && new.blocks == lobby.blocks
        && new.block_entities == lobby.block_entities;
    if !same {
        loaded.lobbies.send(NewLobby(new));
    } else if new.places != lobby.places {
        lobby.set_places(new.places);
    }
}

/// The folder of a map, where its files can be changed.
pub fn folder_of(dir: &MapsDir, name: &str) -> Result<PathBuf, String> {
    let entry = library::entry_of(&dir.0, name)
        .ok_or_else(|| format!("The map {name} has no folder in maps/."))?;
    let folder = dir.0.join(entry);
    if folder.is_dir() {
        return Ok(folder);
    }
    Err(format!(
        "{name} is a single file. Put it into a folder maps/{name}/ to change what stands in it."
    ))
}

/// Reads one map of the folder. `lobby` is the name of the one that is the lobby.
pub fn load_one(
    dir: &MapsDir,
    name: &str,
    rates: &Generators,
    lobby: &str,
) -> Result<Report, String> {
    let missing = || format!("There is no map called {name}. Try /map list.");
    if !library::valid_name(name) {
        return Err(missing());
    }
    let entry = library::entry_of(&dir.0, name).ok_or_else(missing)?;
    library::load_entry(&dir.0, &entry, rates, lobby).map_err(|error| format!("{name}: {error:#}"))
}

/// The report on one map, read afresh so that changes show.
fn check(dir: Option<&MapsDir>, rates: &Generators, name: &str, lobby: &str) -> Vec<String> {
    let Some(dir) = dir else {
        return vec![format!("There is no map called {name}. Try /map list.")];
    };
    match load_one(dir, name, rates, lobby) {
        Ok(report) => report.lines(),
        Err(error) => vec![error],
    }
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn command(
    dir: Option<Res<MapsDir>>,
    gameplay: Res<Gameplay>,
    settings: Res<Settings>,
    maps: Res<Maps>,
    catalog: Res<Catalog>,
    mut invoked: EventReader<CommandInvoked>,
    mut reloads: EventWriter<ReloadMaps>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|c| c.name == "map") {
        let words: Vec<_> = command.args.iter().map(String::as_str).collect();
        let lines = match words.as_slice() {
            ["list"] if catalog.0.is_empty() => maps
                .0
                .iter()
                .map(|map| format!("{}: {} bases", map.name, map.bases.len()))
                .collect(),
            ["list"] => catalog.0.concat(),
            ["check", name] => check(dir.as_deref(), &gameplay.generators, name, &settings.lobby),
            ["reload"] => {
                reloads.send(ReloadMaps);
                vec!["Reading the maps again.".into()]
            }
            _ => Vec::new(),
        };
        replies.send_batch(
            lines
                .into_iter()
                .map(|line| Reply::new(command.sender, line)),
        );
    }
}

pub fn plugin(app: &mut App) {
    app.add_event::<ReloadMaps>()
        .init_resource::<Catalog>()
        .add_command(CommandSpec::new(
            "map",
            Permission::Admin,
            Args::Words(
                vec![
                    ("list", Args::Nothing),
                    ("check", Args::Word("name")),
                    ("reload", Args::Nothing),
                ],
                None,
            ),
        ))
        .add_systems(Update, (command, reload).chain().in_set(GameSet::Act));
}

#[cfg(test)]
mod tests;
