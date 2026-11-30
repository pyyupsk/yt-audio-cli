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

use clap::{Parser, ValueEnum};
use ureq::Agent;

/// Save audio from YouTube.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// YouTube video URLs.
    #[arg(required = true)]
    urls: Vec<String>,

    /// Audio format.
    #[arg(short, long, value_enum, default_value_t = Format::Opus)]
    format: Format,

    /// Folder for saved files.
    #[arg(short, long, value_name = "DIR", default_value = ".")]
    output: PathBuf,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Opus,
    Aac,
}

impl Format {
    /// YouTube itag, stream file extension and output file extension.
    fn stream(self) -> (u64, &'static str, &'static str) {
        match self {
            Format::Opus => (251, "webm", "opus"),
            Format::Aac => (140, "m4a", "aac"),
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let agent: Agent = Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_per_write(Some(Duration::from_secs(30)))
        .build()
        .into();

    if let Err(e) = fs::create_dir_all(&cli.output) {
        eprintln!("error: {}: {e}", cli.output.display());
        return ExitCode::FAILURE;
    }

    let mut failed = false;
    for input in &cli.urls {
        match save(&agent, input, cli.format, &cli.output) {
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
fn save(
    agent: &Agent,
    input: &str,
    format: Format,
    dir: &Path,
) -> Result<Option<PathBuf>, Box<dyn Error>> {
    let path = Path::new(input);
    if path.is_file() {
        let ext = match path.extension().and_then(|e| e.to_str()) {
            Some("webm") => "opus",
            Some("m4a") => "aac",
            _ => return Err("local file must be .webm or .m4a".into()),
        };
        let name = path.file_stem().ok_or("local file has no name")?;
        let output = dir.join(name).with_extension(ext);
        remux(path, &output)?;
        return Ok(Some(output));
    }

    let (itag, stream_ext, ext) = format.stream();
    let id = youtube::video_id(input).ok_or("not a YouTube video URL or a .webm/.m4a file")?;
    let audio = youtube::audio(agent, id, itag)?;
    let output = dir.join(format!("{}.{ext}", filename::sanitize(&audio.title)));
    if output.exists() {
        eprintln!("skip: {} already exists", output.display());
        return Ok(None);
    }

    let temp = std::env::temp_dir().join(format!("yt-audio-cli-{id}.{stream_ext}"));
    let result =
        download::fetch(agent, &audio.url, audio.size, &temp).and_then(|()| remux(&temp, &output));
    let _ = fs::remove_file(&temp);
    result?;

    Ok(Some(output))
}

fn remux(input: &Path, output: &Path) -> Result<(), Box<dyn Error>> {
    if input.extension().is_some_and(|e| e == "m4a") {
        mp4::to_aac(input, output)
    } else {
        webm::to_opus(input, output)
    }
}
