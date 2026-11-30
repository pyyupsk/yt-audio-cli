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
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use clap::Parser;

use cli::args::Cli;
use cli::{inputs, job, progress};
use stop::Stopped;
use youtube::client::Client;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut urls = Vec::new();
    if let Some(path) = &cli.batch {
        match fs::read_to_string(path) {
            Ok(text) => urls.extend(inputs::batch_urls(&text)),
            Err(e) => {
                progress::note(format!("error: {}: {e}", path.display()));
                return ExitCode::from(2);
            }
        }
    }
    urls.extend(cli.urls.iter().cloned());
    if urls.is_empty() {
        progress::note("error: no URLs, give them as arguments or with --batch FILE");
        return ExitCode::from(2);
    }

    if let Err(e) = fs::create_dir_all(&cli.output) {
        progress::note(format!("error: {}: {e}", cli.output.display()));
        return ExitCode::FAILURE;
    }

    let client = Client::new(cli.retry());
    let settings = cli.settings();
    let failed = AtomicBool::new(false);
    let mut expanded = Vec::new();
    for input in &urls {
        match inputs::expand(&client, input) {
            Ok(items) => expanded.extend(items),
            Err(e) => {
                progress::note(format!("error: {input}: {e}"));
                failed.store(true, Ordering::Relaxed);
            }
        }
    }

    let count = expanded.len();
    let jobs = inputs::unique(expanded);
    if jobs.len() < count {
        progress::note(format!("skip: {} duplicate URLs", count - jobs.len()));
    }

    if let Err(e) = stop::listen() {
        progress::note(format!(
            "warning: Ctrl-C will not clean up partial files: {e}"
        ));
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
                        Ok(Some(path)) => progress::output(path.display()),
                        Ok(None) => {}
                        Err(e) if e.is::<Stopped>() => {}
                        Err(e) => {
                            progress::note(format!("error: {input}: {e}"));
                            failed.store(true, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
    });

    if stop::requested() {
        progress::note("stopped by Ctrl-C");
        return ExitCode::from(130);
    }
    if failed.into_inner() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
