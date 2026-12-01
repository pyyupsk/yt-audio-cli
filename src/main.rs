mod audio;
mod cli;
mod net;
mod stop;
#[cfg(test)]
mod testing;
mod utils;
mod youtube;

use std::fs;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use clap::Parser;

use cli::args::Cli;
use cli::{inputs, job, progress, prompt};
use stop::Stopped;
use youtube::client::Client;

fn main() -> ExitCode {
    let mut cli = Cli::parse();
    if !prompt::wanted() {
        return run(&cli, Vec::new());
    }

    let urls = match prompt::ask_urls() {
        Ok(urls) => urls,
        Err(e) => {
            progress::error("stdin", e);
            return ExitCode::from(2);
        }
    };
    if let Some(dir) = prompt::downloads().filter(|_| !urls.is_empty()) {
        progress::info(format!("saving to {}", dir.display()));
        cli.output = dir;
    }
    let code = run(&cli, urls);
    if cfg!(windows) {
        prompt::wait_for_enter();
    }
    code
}

fn run(cli: &Cli, mut urls: Vec<String>) -> ExitCode {
    let started = Instant::now();
    if let Some(path) = &cli.batch {
        match fs::read_to_string(path) {
            Ok(text) => urls.extend(inputs::batch_urls(&text)),
            Err(e) => {
                progress::error(path.display(), e);
                return ExitCode::from(2);
            }
        }
    }
    urls.extend(cli.urls.iter().cloned());
    if urls.is_empty() {
        progress::error("no URLs", "give them as arguments or with --batch FILE");
        return ExitCode::from(2);
    }

    if let Err(e) = fs::create_dir_all(&cli.output) {
        progress::error(cli.output.display(), e);
        return ExitCode::FAILURE;
    }

    let client = Client::new(cli.retry());
    let settings = cli.settings();
    let saved = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let mut expanded = Vec::new();
    for input in &urls {
        match inputs::expand(&client, input) {
            Ok(items) => expanded.extend(items),
            Err(e) => {
                progress::error(input, e);
                failed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    let count = expanded.len();
    let jobs = inputs::unique(expanded);
    let duplicates = count - jobs.len();
    if duplicates > 0 {
        let s = if duplicates == 1 { "" } else { "s" };
        progress::skip(format!("{duplicates} duplicate URL{s}"), "");
        skipped.fetch_add(duplicates, Ordering::Relaxed);
    }

    if let Err(e) = stop::listen() {
        progress::warn(format!("Ctrl-C will not clean up partial files: {e}"));
    }
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..usize::from(cli.workers).min(jobs.len()) {
            scope.spawn(|| {
                while let Some(input) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if stop::requested() {
                        break;
                    }

                    match job::save(&client, input, &settings) {
                        Ok(Some((title, path))) => {
                            progress::saved(&title, &path);
                            saved.fetch_add(1, Ordering::Relaxed);
                        }
                        Ok(None) => {
                            skipped.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(e) if e.is::<Stopped>() => {}
                        Err(e) => {
                            progress::error(input, e);
                            failed.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
    });

    let stopped = stop::requested();
    let failed = failed.into_inner();
    progress::summary(
        &progress::Tally {
            saved: saved.into_inner(),
            skipped: skipped.into_inner(),
            failed,
        },
        stopped,
        started.elapsed(),
    );
    if stopped {
        ExitCode::from(130)
    } else if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
