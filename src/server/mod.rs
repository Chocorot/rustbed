//! Hosting: what turns the game into a program that a host downloads and runs.
//! The data folder, the config files, the console, admin commands, saving,
//! logs, a clean stop and a restart. See `docs/hosting.md`.

pub mod admin;
pub mod args;
pub mod config_file;
pub mod console;
mod editor;
pub mod folder;
pub mod gate;
mod logging;
mod restart;
pub mod save;
mod start;
pub mod stop;
mod window;

pub use folder::DataDir;
pub use gate::Gate;
pub use save::Saver;
pub use start::run;
#[allow(unused_imports)] // For modules that must not save twice while stopping.
pub use stop::Shutdown;

#[cfg(test)]
pub mod tests;
