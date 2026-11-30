mod download;
mod filename;
mod mp4;
mod webm;
mod youtube;

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use ureq::Agent;

const OPUS_ITAG: u64 = 251;

/// Save audio from YouTube.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// YouTube video URLs.
    #[arg(required = true)]
    urls: Vec<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let agent: Agent = Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_per_write(Some(Duration::from_secs(30)))
        .build()
        .into();

    let mut failed = false;
    for input in &cli.urls {
        match save(&agent, input) {
            Ok(Some(path)) => println!("{}", path.display()),
            Ok(None) => {}
            Err(e) => {
                eprintln!("error: {input}: {e}");
                failed = true;
            }
        }
    }

    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Returns `None` when the output file already exists.
fn save(agent: &Agent, input: &str) -> Result<Option<PathBuf>, Box<dyn Error>> {
    let path = Path::new(input);
    match path.extension().and_then(|e| e.to_str()) {
        Some("webm") if path.is_file() => {
            let output = path.with_extension("opus");
            webm::to_opus(path, &output)?;
            return Ok(Some(output));
        }
        Some("m4a") if path.is_file() => {
            let output = path.with_extension("aac");
            mp4::to_aac(path, &output)?;
            return Ok(Some(output));
        }
        _ => {}
    }

    let id = youtube::video_id(input).ok_or("not a YouTube video URL or a .webm/.m4a file")?;
    let audio = youtube::audio(agent, id, OPUS_ITAG)?;
    let output = PathBuf::from(format!("{}.opus", filename::sanitize(&audio.title)));
    if output.exists() {
        eprintln!("skip: {} already exists", output.display());
        return Ok(None);
    }

    let temp = std::env::temp_dir().join(format!("yt-audio-cli-{id}.webm"));
    let result = download::fetch(agent, &audio.url, audio.size, &temp)
        .and_then(|()| webm::to_opus(&temp, &output));
    let _ = fs::remove_file(&temp);
    result?;

    Ok(Some(output))
}
