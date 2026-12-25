//! A double-clicked program has a window of its own, which closes when the
//! program ends. After an error it stays until the host has read it. Terminal
//! on macOS keeps its window open by itself.

use std::io::{self, IsTerminal};

/// Waits for Enter if the window would close and someone can see it.
pub fn hold() {
    if own_window() && io::stdin().is_terminal() && io::stderr().is_terminal() {
        eprintln!("\nPress Enter to close this window.");
        let _ = io::stdin().read_line(&mut String::new());
    }
}

/// Whether no other program shares the console, which means that Windows made
/// it for this one. The standard library cannot ask this, so this calls the
/// system function itself: the one `unsafe` block of the server.
#[cfg(windows)]
fn own_window() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    let mut ids = [0u32; 2];
    // SAFETY: the function writes at most `count` IDs into the array, which has
    // exactly that many.
    let processes = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) };
    processes == 1
}

#[cfg(not(windows))]
fn own_window() -> bool {
    false
}
