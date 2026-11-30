mod audio;
mod cli;
mod net;
mod utils;
mod youtube;

use std::collections::HashSet;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::{Parser, ValueEnum};
use ureq::Agent;

use audio::{mp3, mp4, opus, pcm, webm};
use cli::{progress, stop};
use net::download;
use net::retry::retry;
use utils::filename;
use youtube::{player, playlist, url};

/// Save audio from YouTube.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// YouTube video or playlist URLs.
    urls: Vec<String>,

    /// Text file with one URL per line.
    #[arg(short, long, value_name = "FILE")]
    batch: Option<PathBuf>,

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

    /// Parallel downloads, 1-16.
    #[arg(short, long, value_name = "N", default_value_t = 4, value_parser = clap::value_parser!(u8).range(1..=16))]
    workers: u8,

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
    /// YouTube itags to try in order (251 is Opus in WebM, 140 is AAC in M4A) and the output extension.
    fn stream(self) -> (&'static [u64], &'static str) {
        match self {
            Format::Opus => (&[251, 140], "opus"),
            Format::Aac => (&[140], "aac"),
            Format::Mp3 => (&[251, 140], "mp3"),
            Format::Wav => (&[251, 140], "wav"),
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
            Format::Opus if input.extension().is_some_and(|e| e == "m4a") => {
                opus::encode(input, output, tags)
            }
            Format::Opus => webm::to_opus(input, output, tags),
            Format::Mp3 => mp3::encode(input, output, kbps, tags),
            Format::Aac => mp4::to_aac(input, output),
            Format::Wav => pcm::to_wav(input, output),
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut urls = Vec::new();
    if let Some(path) = &cli.batch {
        match fs::read_to_string(path) {
            Ok(text) => urls.extend(batch_urls(&text)),
            Err(e) => {
                eprintln!("error: {}: {e}", path.display());
                return ExitCode::from(2);
            }
        }
    }
    urls.extend(cli.urls.iter().cloned());
    if urls.is_empty() {
        eprintln!("error: no URLs, give them as arguments or with --batch FILE");
        return ExitCode::from(2);
    }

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
    let mut inputs = Vec::new();
    for input in &urls {
        match expand(&agent, input, cli.retries) {
            Ok(items) => inputs.extend(items),
            Err(e) => {
                eprintln!("error: {input}: {e}");
                failed = true;
            }
        }
    }

    let count = inputs.len();
    let inputs = unique(inputs);
    if inputs.len() < count {
        eprintln!("skip: {} duplicate URLs", count - inputs.len());
    }

    stop::listen();
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(failed);
    thread::scope(|scope| {
        for _ in 0..usize::from(cli.workers).min(inputs.len()) {
            scope.spawn(|| {
                while let Some(input) = inputs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if stop::requested() {
                        break;
                    }

                    match save(&agent, input, &cli) {
                        Ok(Some(path)) => progress::output(path.display()),
                        Ok(None) => {}
                        Err(_) if stop::requested() => {}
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

/// Returns `None` when the output file already exists.
/// Same rules as v0.2.3: one URL per line, blank lines and lines starting with `#` are skipped.
fn batch_urls(text: &str) -> impl Iterator<Item = String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
}

/// Keeps the first URL of each video, so the same video in two forms is saved once.
fn unique(inputs: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    inputs
        .into_iter()
        .filter(|input| seen.insert(url::video_id(input).unwrap_or(input).to_owned()))
        .collect()
}

/// A playlist URL becomes one URL per video. A Mix (`list=RD...`) is generated per viewer, so only its video is kept.
fn expand(agent: &Agent, input: &str, retries: u8) -> Result<Vec<String>, Box<dyn Error>> {
    let Some(list) = url::playlist_id(input) else {
        return Ok(vec![input.to_owned()]);
    };

    if list.starts_with("RD") {
        if url::video_id(input).is_none() {
            return Err("YouTube Mixes are not supported, use a video or playlist URL".into());
        }
        eprintln!("note: {input}: saving only the video, YouTube Mixes are not supported");
        return Ok(vec![input.to_owned()]);
    }

    let ids = retry(
        retries,
        Duration::from_secs(1),
        || playlist::playlist(agent, list),
        |note| eprintln!("{note}"),
    )?;
    eprintln!("playlist {list}: {} videos", ids.len());

    Ok(ids
        .iter()
        .map(|id| format!("https://www.youtube.com/watch?v={id}"))
        .collect())
}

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
        let (_, ext) = format.stream();
        let name = path.file_stem().ok_or("local file has no name")?;
        let output = cli.output.join(name).with_extension(ext);
        if skip(&output, cli.force) {
            return Ok(None);
        }

        let saved = write_to(&output, cli.force, |part| {
            format.convert(path, part, 0, &[])
        })?;
        return Ok(Some(saved));
    }

    let (itags, ext) = cli.format.stream();
    let id = url::video_id(input).ok_or("not a YouTube video URL or a .webm/.m4a file")?;
    let audio = retry(
        cli.retries,
        Duration::from_secs(1),
        || player::audio(agent, id, itags),
        progress::note,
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
    let stream_ext = if audio.itag == 140 { "m4a" } else { "webm" };
    if audio.itag == 140 && matches!(cli.format, Format::Opus) {
        progress::note(format!(
            "note: {input}: no Opus stream, re-encoding AAC to Opus"
        ));
    }
    // Kept next to the output, because /tmp is often in RAM.
    let temp = cli.output.join(format!(".{id}.{stream_ext}"));
    let result = download::fetch(
        agent,
        &audio.url,
        audio.size,
        &temp,
        &audio.title,
        cli.retries,
    )
    .and_then(|()| {
        write_to(&output, cli.force, |part| {
            cli.format.convert(&temp, part, cli.mp3_kbps(), &tags)
        })
    });
    let _ = fs::remove_file(&temp);

    Ok(Some(result?))
}

fn skip(output: &Path, force: bool) -> bool {
    let skip = !force && output.exists();
    if skip {
        progress::note(format!(
            "skip: {} already exists, use --force to replace it",
            output.display()
        ));
    }

    skip
}

/// Writes next to `output` under a hidden name and renames it only when complete.
/// Without `force`, a file that appeared meanwhile (another video with the same title) is kept
/// and the new one gets ` (1)`, ` (2)`, ... like v0.2.3.
fn write_to(
    output: &Path,
    force: bool,
    write: impl FnOnce(&Path) -> Result<(), Box<dyn Error>>,
) -> Result<PathBuf, Box<dyn Error>> {
    static RENAME: Mutex<()> = Mutex::new(());
    static PART: AtomicU64 = AtomicU64::new(0);

    let name = output.file_name().ok_or("output has no file name")?;
    let n = PART.fetch_add(1, Ordering::Relaxed);
    let part = output.with_file_name(format!(".{}.{n}.part", name.to_string_lossy()));

    let result = write(&part).and_then(|()| {
        let _lock = RENAME.lock().unwrap_or_else(PoisonError::into_inner);
        let target = if force {
            output.to_path_buf()
        } else {
            free_name(output)
        };
        fs::rename(&part, &target)?;
        Ok(target)
    });
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn free_name(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }

    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    (1..=9999)
        .map(|n| path.with_file_name(format!("{stem} ({n}).{ext}")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| {
            let millis = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            path.with_file_name(format!("{stem}_{millis}.{ext}"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_a_name_that_is_taken() {
        let dir = std::env::temp_dir().join("yt-audio-cli-test-names");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.mp3");

        assert_eq!(free_name(&path), path);
        fs::write(&path, "").unwrap();
        fs::write(dir.join("song (1).mp3"), "").unwrap();
        assert_eq!(free_name(&path), dir.join("song (2).mp3"));
    }

    #[test]
    fn reads_batch_file_lines() {
        let text = "# list\n\nhttps://youtu.be/E-TVrIwwmpc\n  https://youtu.be/kJQP7kiw5Fk  \n  # indented comment\n";

        assert_eq!(
            batch_urls(text).collect::<Vec<_>>(),
            [
                "https://youtu.be/E-TVrIwwmpc",
                "https://youtu.be/kJQP7kiw5Fk"
            ]
        );
    }

    #[test]
    fn removes_the_same_video_in_another_form() {
        let inputs = [
            "https://youtu.be/E-TVrIwwmpc",
            "https://www.youtube.com/watch?v=E-TVrIwwmpc&t=3",
            "alarm.webm",
            "alarm.webm",
            "https://youtu.be/kJQP7kiw5Fk",
        ]
        .map(str::to_owned)
        .to_vec();

        assert_eq!(
            unique(inputs),
            [
                "https://youtu.be/E-TVrIwwmpc",
                "alarm.webm",
                "https://youtu.be/kJQP7kiw5Fk"
            ]
        );
    }
}
