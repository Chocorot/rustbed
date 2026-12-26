//! What the host types, and the signals that ask the server to stop. Both
//! arrive on their own threads and wait for the next tick.

use std::io::{self, BufRead};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use valence::prelude::{bevy_ecs, Resource};

#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Line(String),
    Stop,
}

#[derive(Resource, Clone)]
pub struct Console(Arc<Mutex<Receiver<Input>>>);

impl Console {
    /// A console and the way to put lines into it.
    pub fn channel() -> (Sender<Input>, Self) {
        let (sender, lines) = mpsc::channel();
        (sender, Self(Arc::new(Mutex::new(lines))))
    }

    /// Reads standard input and watches for signals.
    pub fn listen() -> io::Result<Self> {
        let (sender, console) = Self::channel();
        signals::watch(sender.clone())?;
        std::thread::Builder::new()
            .name("console".into())
            .spawn(move || read_lines(io::stdin().lock(), &sender))?;
        Ok(console)
    }

    pub fn take(&self) -> Vec<Input> {
        self.0.lock().unwrap().try_iter().collect()
    }
}

/// Passes on each line until the input ends. A service or a container has no
/// input at all, which ends this at once and leaves the server running.
fn read_lines(mut input: impl BufRead, sender: &Sender<Input>) {
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match input.read_until(b'\n', &mut bytes) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&bytes).trim().to_owned();
        if !line.is_empty() && sender.send(Input::Line(line)).is_err() {
            return;
        }
    }
}

/// The first signal asks for a clean stop. A second Ctrl-C does not wait.
mod signals {
    use std::io;
    use std::sync::mpsc::Sender;

    use super::Input;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        /// Ctrl-C.
        Interrupt,
        /// A system that stops the program, or a window that closes.
        End,
    }

    pub fn watch(sender: Sender<Input>) -> io::Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        // The handlers must be in place before this returns.
        let mut signals = {
            let _inside = runtime.enter();
            listen()?
        };
        std::thread::Builder::new()
            .name("signals".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let mut asked = false;
                    while let Some(kind) = signals.recv().await {
                        if asked && kind == Kind::Interrupt {
                            tracing::warn!("Stopping at once. What was not saved is lost.");
                            std::process::exit(1);
                        }
                        asked = true;
                        let _ = sender.send(Input::Stop);
                    }
                });
            })?;
        Ok(())
    }

    type Signals = tokio::sync::mpsc::UnboundedReceiver<Kind>;

    /// Forwards each signal of one kind.
    macro_rules! forward {
        ($sender:expr, $stream:expr, $kind:expr) => {{
            let sender = $sender.clone();
            let mut stream = $stream?;
            tokio::spawn(async move {
                while stream.recv().await.is_some() {
                    if sender.send($kind).is_err() {
                        break;
                    }
                }
            });
        }};
    }

    #[cfg(unix)]
    fn listen() -> io::Result<Signals> {
        use std::io::IsTerminal;
        use tokio::signal::unix::{signal, SignalKind};

        let (sender, signals) = tokio::sync::mpsc::unbounded_channel();
        forward!(sender, signal(SignalKind::interrupt()), Kind::Interrupt);
        forward!(sender, signal(SignalKind::terminate()), Kind::End);
        // A closed terminal. Without one, leave `nohup` to do its work.
        if io::stdin().is_terminal() {
            forward!(sender, signal(SignalKind::hangup()), Kind::End);
        }
        Ok(signals)
    }

    /// Windows ends the process some seconds after a window closes, which is
    /// long enough to stop.
    #[cfg(windows)]
    fn listen() -> io::Result<Signals> {
        use tokio::signal::windows;

        let (sender, signals) = tokio::sync::mpsc::unbounded_channel();
        forward!(sender, windows::ctrl_c(), Kind::Interrupt);
        forward!(sender, windows::ctrl_break(), Kind::End);
        forward!(sender, windows::ctrl_close(), Kind::End);
        forward!(sender, windows::ctrl_logoff(), Kind::End);
        forward!(sender, windows::ctrl_shutdown(), Kind::End);
        Ok(signals)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_console_passes_on_lines_until_the_input_ends() {
        let (sender, console) = Console::channel();
        read_lines(&b"list\r\n\n  say hi there \nstop"[..], &sender);
        let lines = ["list", "say hi there", "stop"];
        let expected: Vec<_> = lines.map(|line| Input::Line(line.into())).into();
        assert_eq!(console.take(), expected);
        read_lines(&b""[..], &sender);
        assert_eq!(console.take(), []);
    }
}
