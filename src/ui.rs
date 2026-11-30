use std::fmt::Display;
use std::sync::LazyLock;

use indicatif::MultiProgress;

pub static BARS: LazyLock<MultiProgress> = LazyLock::new(MultiProgress::new);

/// Prints a line to stderr above the progress bars.
pub fn note(line: impl Display) {
    BARS.suspend(|| eprintln!("{line}"));
}

/// Prints a line to stdout above the progress bars.
pub fn output(line: impl Display) {
    BARS.suspend(|| println!("{line}"));
}
