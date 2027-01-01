//! Rustbed: Bed Wars, as a mode of the Rustgate loader and as a server of its own.
//! `docs/architecture.md` says how it is put together.

pub mod arena;
pub mod config;
pub mod game;
pub mod map;
pub mod maps;
#[cfg(test)]
mod releases;
pub mod server;
pub mod template;
