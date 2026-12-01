use std::env;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::PathBuf;

use console::style;

/// True when someone started the program with no arguments in a terminal, such as by
/// double-clicking it on Windows, so it should ask for a URL instead of failing.
pub fn wanted() -> bool {
    env::args_os().len() == 1 && io::stdin().is_terminal()
}

/// The Downloads folder, because a double-clicked program runs in its own install folder.
pub fn downloads() -> Option<PathBuf> {
    let dir = env::home_dir()?.join("Downloads");
    dir.is_dir().then_some(dir)
}

/// Reads one line of URLs, separated by spaces.
pub fn ask_urls() -> io::Result<Vec<String>> {
    eprintln!(
        "{} Paste a YouTube video or playlist URL, then press Enter",
        style("?").cyan().bold().for_stderr()
    );
    eprint!("{} ", style("›").cyan().for_stderr());
    io::stderr().flush()?;

    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    Ok(line.split_whitespace().map(str::to_owned).collect())
}

/// Keeps a double-clicked window open, so the result stays readable.
pub fn wait_for_enter() {
    eprint!("\nPress Enter to close");
    let _ = io::stderr().flush();
    let _ = io::stdin().lock().read_line(&mut String::new());
}
