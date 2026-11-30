use std::fmt::Display;
use std::sync::LazyLock;

use console::Term;
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};

static BARS: LazyLock<MultiProgress> = LazyLock::new(MultiProgress::new);

/// Prints a line to stderr above the progress bars.
pub fn note(line: impl Display) {
    BARS.suspend(|| eprintln!("{line}"));
}

/// Prints a line to stdout above the progress bars.
pub fn output(line: impl Display) {
    BARS.suspend(|| println!("{line}"));
}

pub fn download_bar(size: u64, label: &str) -> ProgressBar {
    // The full line needs about 65 columns besides the title.
    let narrow = Term::stderr()
        .size_checked()
        .is_some_and(|(_, cols)| cols < 100);
    let template = if narrow {
        "{wide_msg} {percent:>3}% {eta}"
    } else {
        "{wide_msg} [{bar:25}] {bytes}/{total_bytes} {bytes_per_sec} {eta}"
    };
    let style = ProgressStyle::with_template(template).expect("templates are fixed strings");

    BARS.add(ProgressBar::new(size))
        .with_style(style)
        .with_message(label.to_owned())
}
