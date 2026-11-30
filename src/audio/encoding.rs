use std::error::Error;
use std::path::Path;

use super::source::Source;
use super::tags::Tags;
use super::{mp3, mp4, opus, pcm, webm};

/// The file the user asked for.
#[derive(Clone, Copy)]
pub enum Encoding {
    Opus,
    Aac,
    Mp3 { kbps: u16 },
    Wav,
}

impl Encoding {
    /// Streams to use, best first. Old videos often have no Opus stream.
    pub fn sources(self) -> &'static [Source] {
        match self {
            Encoding::Aac => &[Source::Aac],
            Encoding::Opus | Encoding::Mp3 { .. } | Encoding::Wav => &[Source::Opus, Source::Aac],
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Encoding::Opus => "opus",
            Encoding::Aac => "aac",
            Encoding::Mp3 { .. } => "mp3",
            Encoding::Wav => "wav",
        }
    }

    /// The encoding a local file turns into without re-encoding.
    pub fn remux_of(source: Source) -> Self {
        match source {
            Source::Opus => Encoding::Opus,
            Source::Aac => Encoding::Aac,
        }
    }

    /// AAC in ADTS and WAV have no place for tags.
    pub fn write(
        self,
        source: Source,
        input: &Path,
        output: &Path,
        tags: &Tags,
    ) -> Result<(), Box<dyn Error>> {
        match (self, source) {
            (Encoding::Opus, Source::Opus) => webm::to_opus(input, output, tags),
            (Encoding::Opus, Source::Aac) => opus::encode(source.decoder(input)?, output, tags),
            (Encoding::Aac, Source::Aac) => mp4::to_aac(input, output),
            (Encoding::Aac, Source::Opus) => Err("AAC output needs the AAC stream".into()),
            (Encoding::Mp3 { kbps }, _) => mp3::encode(source.decoder(input)?, output, kbps, tags),
            (Encoding::Wav, _) => pcm::to_wav(source.decoder(input)?, output),
        }
    }
}
