use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;
use std::time::Duration;

use console::Term;
use indicatif::{ProgressBar, ProgressStyle};
use ureq::Agent;

use super::retry::retry;
use crate::cli::progress;
use crate::cli::stop;
use crate::youtube::client::USER_AGENT;

// YouTube throttles single requests for a whole stream, so read it in ranges.
const CHUNK: u64 = 10_000_000;

pub fn fetch(
    agent: &Agent,
    url: &str,
    size: u64,
    path: &Path,
    label: &str,
    retries: u8,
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
    let bar = progress::BARS
        .add(ProgressBar::new(size))
        .with_style(ProgressStyle::with_template(template)?)
        .with_message(label.to_owned());

    let result = fetch_ranges(agent, url, size, path, &bar, retries);
    bar.finish_and_clear();
    result
}

fn fetch_ranges(
    agent: &Agent,
    url: &str,
    size: u64,
    path: &Path,
    bar: &ProgressBar,
    retries: u8,
) -> Result<(), Box<dyn Error>> {
    let mut file = BufWriter::new(File::create(path)?);
    let mut at = 0;
    while at < size {
        retry(
            retries,
            Duration::from_secs(1),
            || read_range(agent, url, size, &mut at, &mut file, bar),
            progress::note,
        )?;
    }
    file.flush()?;

    Ok(())
}

/// Appends the next range to `file`. `at` moves with every write, so a retry resumes where it stopped.
fn read_range(
    agent: &Agent,
    url: &str,
    size: u64,
    at: &mut u64,
    file: &mut impl Write,
    bar: &ProgressBar,
) -> Result<(), Box<dyn Error>> {
    let start = *at;
    let end = (start + CHUNK).min(size) - 1;
    let mut response = agent
        .get(format!("{url}&range={start}-{end}"))
        .header("User-Agent", USER_AGENT)
        .call()?;

    let mut body = response.body_mut().as_reader();
    let mut buf = [0; 16 * 1024];
    loop {
        stop::check()?;
        let read = body.read(&mut buf)?;
        if read == 0 {
            break;
        }

        file.write_all(&buf[..read])?;
        *at += read as u64;
        bar.inc(read as u64);
    }

    if *at == start {
        return Err("download stopped before the end of the stream".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn resumes_a_range_after_the_connection_drops() {
        let data: Vec<u8> = (0..=255).cycle().take(1000).collect();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/stream?x=1", listener.local_addr().unwrap());
        let served = data.clone();

        thread::spawn(move || {
            for (i, stream) in listener.incoming().take(2).enumerate() {
                let mut stream = stream.unwrap();
                let mut line = String::new();
                std::io::BufReader::new(&stream)
                    .read_line(&mut line)
                    .unwrap();
                let range = line
                    .split("range=")
                    .nth(1)
                    .unwrap()
                    .split(' ')
                    .next()
                    .unwrap();
                let (from, to) = range.split_once('-').unwrap();
                let body = &served[from.parse().unwrap()..=to.parse().unwrap()];
                // The first answer promises the whole range but stops after 400 bytes.
                let sent = if i == 0 { &body[..400] } else { body };

                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                stream.write_all(sent).unwrap();
            }
        });

        let path = std::env::temp_dir().join("yt-audio-cli-test-resume.bin");
        let agent = Agent::new_with_defaults();
        let bar = ProgressBar::hidden();
        fetch_ranges(&agent, &url, 1000, &path, &bar, 1).unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), data);
    }
}
