use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write, copy};
use std::path::Path;

use console::Term;
use indicatif::{ProgressBar, ProgressStyle};
use ureq::Agent;

use crate::youtube::USER_AGENT;

// YouTube throttles single requests for a whole stream, so read it in ranges.
const CHUNK: u64 = 10_000_000;

pub fn fetch(
    agent: &Agent,
    url: &str,
    size: u64,
    path: &Path,
    label: &str,
) -> Result<(), Box<dyn Error>> {
    // The full line needs about 65 columns besides the title.
    let narrow = Term::stderr()
        .size_checked()
        .is_some_and(|(_, cols)| cols < 100);
    let template = if narrow {
        "{wide_msg} {percent:>3}% {eta}"
    } else {
        "{wide_msg} [{bar:25}] {bytes}/{total_bytes} {bytes_per_sec} {eta}"
    };
    let bar = ProgressBar::new(size)
        .with_style(ProgressStyle::with_template(template)?)
        .with_message(label.to_owned());

    let result = fetch_ranges(agent, url, size, path, &bar);
    bar.finish_and_clear();
    result
}

fn fetch_ranges(
    agent: &Agent,
    url: &str,
    size: u64,
    path: &Path,
    bar: &ProgressBar,
) -> Result<(), Box<dyn Error>> {
    let mut file = bar.wrap_write(BufWriter::new(File::create(path)?));
    let mut at = 0;
    while at < size {
        let end = (at + CHUNK).min(size) - 1;
        let mut response = agent
            .get(format!("{url}&range={at}-{end}"))
            .header("User-Agent", USER_AGENT)
            .call()?;

        let read = copy(&mut response.body_mut().as_reader(), &mut file)?;
        if read == 0 {
            return Err("download stopped before the end of the stream".into());
        }
        at += read;
    }
    file.flush()?;

    Ok(())
}
