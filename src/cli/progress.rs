use std::fmt::Display;
use std::path::Path;
use std::sync::LazyLock;

use console::{Term, style};
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};

static BARS: LazyLock<MultiProgress> = LazyLock::new(MultiProgress::new);

/// Prints a line to stderr above the progress bars.
fn note(line: impl Display) {
    BARS.suspend(|| eprintln!("{line}"));
}

/// A dim detail after the subject, or nothing when it is empty.
fn detail(text: impl Display) -> String {
    let text = text.to_string();
    if text.is_empty() {
        text
    } else {
        format!(" {}", style(text).dim().for_stderr())
    }
}

pub fn error(subject: impl Display, why: impl Display) {
    note(format!(
        "{} {}{}",
        style("✖").red().for_stderr(),
        style(subject).red().for_stderr(),
        detail(why)
    ));
}

pub fn skip(subject: impl Display, why: impl Display) {
    note(format!(
        "{} {} {}{}",
        style("○").yellow().for_stderr(),
        style("skip").yellow().for_stderr(),
        style(subject).cyan().for_stderr(),
        detail(why)
    ));
}

pub fn info(line: impl Display) {
    note(format!(
        "{} {}",
        style("ℹ").blue().for_stderr(),
        style(line).dim().for_stderr()
    ));
}

pub fn warn(line: impl Display) {
    note(format!(
        "{} {}",
        style("⚠").yellow().for_stderr(),
        style(line).yellow().for_stderr()
    ));
}

pub fn retry(line: String) {
    note(format!(
        "{} {}",
        style("↻").yellow().for_stderr(),
        style(line).yellow().for_stderr()
    ));
}

/// Scripts read the saved paths from stdout, so a pipe gets the bare path.
pub fn saved(title: &str, path: &Path) {
    let line = if Term::stdout().is_term() {
        format!(
            "{} {title} {} {}",
            style("✔").green(),
            style("→").dim(),
            style(path.display()).cyan()
        )
    } else {
        path.display().to_string()
    };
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
