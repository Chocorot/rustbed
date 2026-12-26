mod arena;
mod bot;
mod config;
mod game;
mod map;
mod maps;
mod net;
mod server;
mod template;

use std::process::ExitCode;

use server::args::{self, Invocation};

fn main() -> ExitCode {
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
