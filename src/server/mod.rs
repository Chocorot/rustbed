//! Hosting: the files of a host, the admin commands of Bed Wars, and starting as a
//! mode of Rustgate or as a server of its own. See `docs/hosting.md`.

pub mod admin;
pub mod config_file;
mod editor;
pub mod folder;
mod start;

pub use folder::DataDir;
pub use rustgate_sdk::saving::{self as save, Saver};
pub use rustgate_sdk::stop::Shutdown;
pub use start::{extension, furnish, main, ID};

#[cfg(test)]
pub mod tests;
