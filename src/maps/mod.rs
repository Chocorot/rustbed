//! Maps made in Minecraft: reading them, checking them and keeping the list of
//! those in use. `docs/maps.md` says how to make one.

mod build;
mod check;
mod convert;
pub mod files;
mod library;
pub mod lobby;
mod markers;
mod meta;
mod nbt;
pub mod places;
mod schem;
mod source;
mod world;

use std::path::PathBuf;
use std::sync::Arc;

use valence::prelude::*;

use crate::config::{Gameplay, Generators};
use crate::game::commands::{Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use crate::game::matches::Maps;
use crate::game::signals::Reloaded;
use crate::game::GameSet;
pub use library::Report;
pub use lobby::Lobby;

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
fn load_all(dir: &MapsDir, rates: &Generators) -> Vec<Report> {
    let loaded =
        library::unpack_included(&dir.0).and_then(|()| library::load_folder(&dir.0, rates));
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
        app.init_resource::<Gameplay>();
        let reports = load_all(&dir, &app.world().resource::<Gameplay>().generators);
        let (maps, catalog) = apply(&reports);
        tracing::info!("Loaded {} maps from {}", maps.len(), dir.0.display());
        let lobby = library::lobby_of(&reports).cloned().or_else(|| {
            let (name, bundle) = library::INCLUDED[0];
            library::included(name, bundle).lobby
        });
        if let Some(lobby) = lobby {
            app.insert_resource(lobby);
        }
        app.insert_resource(Maps(maps)).insert_resource(catalog);
    }
}

fn reload(
    mut requests: EventReader<ReloadMaps>,
    mut reloaded: EventReader<Reloaded>,
    dir: Option<Res<MapsDir>>,
    gameplay: Res<Gameplay>,
    mut maps: ResMut<Maps>,
    mut catalog: ResMut<Catalog>,
    mut lobby: ResMut<Lobby>,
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
    let mut reports = load_all(&dir, &gameplay.generators);
    // A mistake in a places.toml keeps what stood there before.
    for report in reports.iter_mut().filter(|r| !r.misplaced.is_empty()) {
        let old = maps.0.iter().find(|map| map.name == report.name);
        if let (Some(new), Some(old)) = (report.map.as_mut().and_then(Arc::get_mut), old) {
            new.places = old.places.clone();
        }
    }
    (maps.0, *catalog) = apply(&reports);
    if let Some(found) = library::report_of_lobby(&reports) {
        if let Some(new) = found.lobby.as_ref().filter(|_| found.misplaced.is_empty()) {
            if new.places != lobby.places {
                lobby.set_places(new.places.clone());
            }
        }
    }
    tracing::info!("Loaded {} maps from {}", maps.0.len(), dir.0.display());
}

/// The report on one map, read afresh so that changes show.
fn check(dir: Option<&MapsDir>, rates: &Generators, name: &str) -> Vec<String> {
    let missing = || vec![format!("There is no map called {name}. Try /map list.")];
    if !library::valid_name(name) {
        return missing();
    }
    let report = match dir {
        Some(dir) => library::entry_of(&dir.0, name).map(|entry| {
            library::load_entry(&dir.0, &entry, rates).map_err(|error| format!("{name}: {error:#}"))
        }),
        None => None,
    };
    match report {
        Some(Ok(report)) => report.lines(),
        Some(Err(error)) => vec![error],
        None => missing(),
    }
}

fn command(
    dir: Option<Res<MapsDir>>,
    gameplay: Res<Gameplay>,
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
            ["check", name] => check(dir.as_deref(), &gameplay.generators, name),
            ["reload"] => {
                reloads.send(ReloadMaps);
                vec!["Reading the maps again. The blocks of the lobby need a restart.".into()]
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
