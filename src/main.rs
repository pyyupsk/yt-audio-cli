mod download;
mod filename;
mod mp3;
mod mp4;
mod retry;
mod webm;
mod youtube;

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, ValueEnum};
use retry::retry;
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

    /// Download even if the file exists.
    #[arg(short = 'F', long)]
    force: bool,

    /// mp3 quality.
    #[arg(short, long, value_name = "PRESET", value_enum, default_value_t = Quality::Best)]
    quality: Quality,

    /// mp3 bitrate, 32-320, overrides --quality.
    #[arg(long, value_name = "KBPS", value_parser = clap::value_parser!(u16).range(32..=320))]
    bitrate: Option<u16>,

    /// Do not write title and artist tags.
    #[arg(long)]
    no_metadata: bool,

    /// Retries per failed download, 0-10.
    #[arg(short, long, value_name = "N", default_value_t = 3, value_parser = clap::value_parser!(u8).range(0..=10))]
    retries: u8,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Opus,
    Aac,
    Mp3,
    Wav,
}

#[derive(Clone, Copy, ValueEnum)]
enum Quality {
    Best,
    Good,
    Small,
}

impl Format {
    /// YouTube itag, stream file extension and output file extension.
    fn stream(self) -> (u64, &'static str, &'static str) {
        match self {
            Format::Opus => (251, "webm", "opus"),
            Format::Aac => (140, "m4a", "aac"),
            Format::Mp3 => (251, "webm", "mp3"),
            Format::Wav => (251, "webm", "wav"),
        }
    }

    /// AAC in ADTS and WAV have no place for tags, so `tags` only apply to Opus and MP3.
    fn convert(
        self,
        input: &Path,
        output: &Path,
        kbps: u16,
        tags: &[(&str, &str)],
    ) -> Result<(), Box<dyn Error>> {
        match self {
            Format::Opus => webm::to_opus(input, output, tags),
            Format::Mp3 => mp3::from_webm(input, output, kbps, tags),
            Format::Aac => mp4::to_aac(input, output),
            Format::Wav => webm::to_wav(input, output),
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
        match save(&agent, input, &cli) {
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
impl Cli {
    /// Same presets as v0.2.3.
    fn mp3_kbps(&self) -> u16 {
        self.bitrate.unwrap_or(match self.quality {
            Quality::Best => 320,
            Quality::Good => 192,
            Quality::Small => 128,
        })
    }
}

fn save(agent: &Agent, input: &str, cli: &Cli) -> Result<Option<PathBuf>, Box<dyn Error>> {
    let path = Path::new(input);
    if path.is_file() {
        let format = match path.extension().and_then(|e| e.to_str()) {
            Some("webm") => Format::Opus,
            Some("m4a") => Format::Aac,
            _ => return Err("local file must be .webm or .m4a".into()),
        };
        let (_, _, ext) = format.stream();
        let name = path.file_stem().ok_or("local file has no name")?;
        let output = cli.output.join(name).with_extension(ext);
        if skip(&output, cli.force) {
            return Ok(None);
        }

        write_to(&output, |part| format.convert(path, part, 0, &[]))?;
        return Ok(Some(output));
    }

    let (itag, stream_ext, ext) = cli.format.stream();
    let id = youtube::video_id(input).ok_or("not a YouTube video URL or a .webm/.m4a file")?;
    let audio = retry(
        cli.retries,
        Duration::from_secs(1),
        || youtube::audio(agent, id, itag),
        |note| eprintln!("{note}"),
    )?;
    let output = cli
        .output
        .join(format!("{}.{ext}", filename::sanitize(&audio.title)));
    if skip(&output, cli.force) {
        return Ok(None);
    }

    let tags = if cli.no_metadata {
        vec![]
    } else {
        vec![
            ("TITLE", audio.title.as_str()),
            ("ARTIST", audio.author.as_str()),
        ]
    };
    let temp = std::env::temp_dir().join(format!("yt-audio-cli-{id}.{stream_ext}"));
    let result = download::fetch(
        agent,
        &audio.url,
        audio.size,
        &temp,
        &audio.title,
        cli.retries,
    )
    .and_then(|()| {
        write_to(&output, |part| {
            cli.format.convert(&temp, part, cli.mp3_kbps(), &tags)
        })
    });
    let _ = fs::remove_file(&temp);
    result?;

    Ok(Some(output))
}

fn skip(output: &Path, force: bool) -> bool {
    let skip = !force && output.exists();
    if skip {
        eprintln!(
            "skip: {} already exists, use --force to replace it",
            output.display()
        );
    }

    skip
}

/// Writes next to `output` under a hidden name and renames it only when complete.
fn write_to(
    output: &Path,
    write: impl FnOnce(&Path) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let name = output.file_name().ok_or("output has no file name")?;
    let part = output.with_file_name(format!(".{}.part", name.to_string_lossy()));

    let result = write(&part).and_then(|()| Ok(fs::rename(&part, output)?));
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}
