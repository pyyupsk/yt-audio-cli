use std::path::PathBuf;
use std::time::Duration;

use clap::{Parser, ValueEnum};

use super::job::Settings;
use super::progress;
use crate::audio::encoding::Encoding;
use crate::net::retry::Retry;

/// Save audio from YouTube.
#[derive(Parser)]
#[command(version)]
pub struct Cli {
    /// YouTube video or playlist URLs.
    pub urls: Vec<String>,

    /// Text file with one URL per line.
    #[arg(short, long, value_name = "FILE")]
    pub batch: Option<PathBuf>,

    /// Audio format.
    #[arg(short, long, value_enum, default_value_t = Format::Opus)]
    format: Format,

    /// Folder for saved files.
    #[arg(short, long, value_name = "DIR", default_value = ".")]
    pub output: PathBuf,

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
    pub workers: u8,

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

impl Cli {
    pub fn settings(&self) -> Settings {
        Settings {
            output: self.output.clone(),
            encoding: self.encoding(),
            force: self.force,
            tags: !self.no_metadata,
        }
    }

    fn encoding(&self) -> Encoding {
        match self.format {
            Format::Opus => Encoding::Opus,
            Format::Aac => Encoding::Aac,
            Format::Wav => Encoding::Wav,
            // Same presets as v0.2.3.
            Format::Mp3 => Encoding::Mp3 {
                kbps: self.bitrate.unwrap_or(match self.quality {
                    Quality::Best => 320,
                    Quality::Good => 192,
                    Quality::Small => 128,
                }),
            },
        }
    }

    pub fn retry(&self) -> Retry {
        Retry {
            times: self.retries,
            base: Duration::from_secs(1),
            notify: progress::retry,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kbps(args: &[&str]) -> Option<u16> {
        let cli = Cli::try_parse_from([["yt-audio-cli"].as_slice(), args].concat()).unwrap();
        match cli.settings().encoding {
            Encoding::Mp3 { kbps } => Some(kbps),
            _ => None,
        }
    }

    #[test]
    fn picks_mp3_bitrate_like_v0_2_3() {
        assert_eq!(kbps(&["-f", "mp3"]), Some(320));
        assert_eq!(kbps(&["-f", "mp3", "-q", "small"]), Some(128));
        assert_eq!(
            kbps(&["-f", "mp3", "-q", "small", "--bitrate", "96"]),
            Some(96)
        );
        assert_eq!(kbps(&[]), None);
    }
}
