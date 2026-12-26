//! Starting again after a clean stop, with the same options. The program is
//! read from the disk again, so a new file put in its place is what starts.

use std::io;
use std::path::Path;
use std::process::{Command, ExitCode};

use super::console::Console;

fn again(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.args(std::env::args_os().skip(1));
    command
}

/// Becomes the new server. The process stays the same one, so a service, a
/// container and a terminal notice nothing. Returns only if that failed.
#[cfg(unix)]
pub fn restart(program: &Path, _console: &Console) -> io::Result<ExitCode> {
    use std::os::unix::process::CommandExt;
    Err(again(program).exec())
}

/// Windows cannot replace a process, so this one waits for the new server and
/// passes on what is typed.
#[cfg(windows)]
pub fn restart(program: &Path, console: &Console) -> io::Result<ExitCode> {
    super::logging::close()?;
    let code = attend(&mut again(program), console)?;
    if code == 0 {
        return Ok(ExitCode::SUCCESS);
    }
    // It has said why. Its input is not a window, so it did not wait itself.
    super::window::hold();
    Ok(ExitCode::from(u8::try_from(code).unwrap_or(1)))
}

/// Runs a program with the lines of the console as its input, and returns its
/// exit code. Reading the input in both would lose every other line.
#[cfg(any(windows, test))]
fn attend(command: &mut Command, console: &Console) -> io::Result<i32> {
    use std::io::Write;
    use std::process::Stdio;
    use std::time::Duration;

    use super::console::Input;

    let mut child = command.stdin(Stdio::piped()).spawn()?;
    let mut input = child.stdin.take().expect("its input is piped");
    loop {
        for line in console.take() {
            // Ctrl-C reaches the new server by itself.
            if let Input::Line(line) = line {
                let _ = writeln!(input, "{line}").and_then(|()| input.flush());
            }
        }
        if let Some(status) = child.try_wait()? {
            return Ok(status.code().unwrap_or(1));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::server::console::Input;

    #[test]
    fn the_next_server_gets_what_is_typed() {
        let (typed, console) = Console::channel();
        for line in ["hello", "stop"] {
            typed.send(Input::Line(line.into())).unwrap();
        }
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "read a; read b; [ \"$a $b\" = 'hello stop' ] && exit 7",
        ]);
        assert_eq!(attend(&mut command, &console).unwrap(), 7);
    }
}
