mod arena;
mod bot;
mod config;
mod game;
mod map;
mod maps;
mod net;
mod server;
mod template;
#[cfg(test)]
mod testing;

use std::process::ExitCode;

use server::args::{self, Invocation};

fn main() -> ExitCode {
    #[cfg(feature = "train")]
    if let Some(("train-worker", rest)) = std::env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .split_first()
        .map(|(first, rest)| (first.as_str(), rest))
    {
        return match bot::worker::run(rest) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    match args::parse(std::env::args_os().skip(1)) {
        Ok(Invocation::Run(folder)) => server::run(folder),
        Ok(Invocation::Help) => {
            println!("{}", args::HELP);
            ExitCode::SUCCESS
        }
        Ok(Invocation::Version) => {
            println!(
                "rustbed {} (Minecraft Java {})",
                env!("CARGO_PKG_VERSION"),
                net::releases()
            );
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}
