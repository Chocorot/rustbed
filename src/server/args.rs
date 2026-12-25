//! The command line.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub enum Invocation {
    /// Start the server, with its data in this folder or next to the program.
    Run(Option<PathBuf>),
    Help,
    Version,
}

pub const HELP: &str = "Rustbed, a Bed Wars server for Minecraft Java Edition.

Usage: rustbed [options]

  --dir <folder>  Keep config, maps, data and logs in this folder.
                  Without it they are next to the program.
  --help          Show this and exit.
  --version       Show the version and exit.

The settings are in config.toml and gameplay.toml in that folder.";

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Invocation, String> {
    let mut args = args.into_iter();
    let mut dir = None;
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        match &*text {
            "--help" | "-h" => return Ok(Invocation::Help),
            "--version" | "-V" => return Ok(Invocation::Version),
            "--dir" => dir = Some(folder(args.next())?),
            _ => match text.strip_prefix("--dir=") {
                Some(path) => dir = Some(folder(Some(path.into()))?),
                None => {
                    return Err(format!(
                        "Unknown option `{text}`. Run with --help to see the options."
                    ));
                }
            },
        }
    }
    Ok(Invocation::Run(dir))
}

fn folder(value: Option<OsString>) -> Result<PathBuf, String> {
    value
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "--dir needs a folder, as in --dir /srv/rustbed.".to_owned())
}
