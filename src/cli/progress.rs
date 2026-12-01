use std::fmt::{self, Display};
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use console::{Term, style};
use indicatif::{MultiProgress, ProgressBar, ProgressState, ProgressStyle};

static BARS: LazyLock<MultiProgress> = LazyLock::new(MultiProgress::new);
const TICK: Duration = Duration::from_millis(80);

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

const SPINNER: &str = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏ ";

pub fn download_bar(size: u64, label: &str) -> ProgressBar {
    // The full line needs about 70 columns besides the title.
    let narrow = Term::stderr()
        .size_checked()
        .is_some_and(|(_, cols)| cols < 100);
    // Fixed widths keep the title from shifting as the numbers grow.
    let template = if narrow {
        "{spinner:.cyan} {wide_msg} {percent:>3}% {eta:>3.dim}"
    } else {
        "{spinner:.cyan} {wide_msg} {bar:25.cyan/240} {percent:>3}% \
         {bytes:>10.dim}{slash:.dim}{total_bytes:<10.dim} {bytes_per_sec:>12.dim} {eta:>3.dim}"
    };
    let style = ProgressStyle::with_template(template)
        .expect("templates are fixed strings")
        .tick_chars(SPINNER)
        .progress_chars("━━─")
        .with_key("slash", |_: &ProgressState, w: &mut dyn fmt::Write| {
            let _ = w.write_str(" / ");
        });

    let bar = BARS
        .add(ProgressBar::new(size))
        .with_style(style)
        .with_message(label.to_owned());
    bar.enable_steady_tick(TICK);
    bar
}

/// Turns a download bar into a spinner while the file is written.
pub fn converting(bar: &ProgressBar, ext: &str) {
    let style = ProgressStyle::with_template("{spinner:.cyan} {msg} {prefix:.dim}")
        .expect("templates are fixed strings")
        .tick_chars(SPINNER);
    bar.set_style(style);
    bar.set_prefix(format!("converting to {ext}…"));
}
