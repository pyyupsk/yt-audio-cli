use std::error::Error;
use std::fmt;
use std::path::Path;

use super::mp4::AacPcm;
use super::pcm::Pcm;
use super::webm::OpusPcm;

/// A downloaded audio stream.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    Opus,
    Aac,
}

pub const ALL: [Source; 2] = [Source::Opus, Source::Aac];

impl Source {
    pub fn ext(self) -> &'static str {
        match self {
            Source::Opus => "webm",
            Source::Aac => "m4a",
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?;
        ALL.into_iter().find(|s| ext == s.ext())
    }

    /// Every block checks for Ctrl-C, so a long encode stops promptly.
    pub fn decoder(self, path: &Path) -> Result<Box<dyn Pcm>, Box<dyn Error>> {
        let pcm: Box<dyn Pcm> = match self {
            Source::Opus => Box::new(OpusPcm::open(path)?),
            Source::Aac => Box::new(AacPcm::open(path)?),
        };
        Ok(Box::new(Stoppable(pcm)))
    }
}

struct Stoppable(Box<dyn Pcm>);

impl Pcm for Stoppable {
    fn channels(&self) -> usize {
        self.0.channels()
    }

    fn rate(&self) -> u32 {
        self.0.rate()
    }

    fn next_block(&mut self) -> Result<Option<&[i16]>, Box<dyn Error>> {
        crate::stop::check()?;
        self.0.next_block()
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Source::Opus => "Opus",
            Source::Aac => "AAC",
        })
    }
}
