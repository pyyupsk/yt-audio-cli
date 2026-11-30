use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use crate::mp4::AacPcm;
use crate::webm::OpusPcm;

pub trait Pcm {
    fn channels(&self) -> usize;
    fn rate(&self) -> u32;
    /// The next block of interleaved 16-bit samples, `None` at the end.
    fn next_block(&mut self) -> Result<Option<&[i16]>, Box<dyn Error>>;
}

/// `.m4a` holds AAC, anything else is read as WebM with Opus.
pub fn open(input: &Path) -> Result<Box<dyn Pcm>, Box<dyn Error>> {
    if input.extension().is_some_and(|e| e == "m4a") {
        Ok(Box::new(AacPcm::open(input)?))
    } else {
        Ok(Box::new(OpusPcm::open(input)?))
    }
}

pub fn to_wav(input: &Path, output: &Path) -> Result<(), Box<dyn Error>> {
    let mut pcm = open(input)?;
    let (channels, rate) = (pcm.channels(), pcm.rate());
    let mut out = BufWriter::new(File::create(output)?);
    out.write_all(&wav_header(channels, rate, 0)?)?;

    let mut samples = 0;
    let mut bytes = Vec::new();
    while let Some(block) = pcm.next_block()? {
        bytes.clear();
        bytes.extend(block.iter().flat_map(|s| s.to_le_bytes()));
        out.write_all(&bytes)?;
        samples += block.len() as u64;
    }

    out.seek(SeekFrom::Start(0))?;
    out.write_all(&wav_header(channels, rate, samples / channels as u64)?)?;
    out.flush()?;

    Ok(())
}

fn wav_header(channels: usize, rate: u32, frames: u64) -> Result<[u8; 44], Box<dyn Error>> {
    let channels = u16::try_from(channels)?;
    let block = u32::from(channels) * 2;
    let data =
        u32::try_from(frames * u64::from(block)).map_err(|_| "audio is too long for WAV (4 GB)")?;

    let mut h = [0; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(data + 36).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * block).to_le_bytes());
    h[32..34].copy_from_slice(&(channels * 2).to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());

    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(fixture: &str, rate: u32, frames: u64) {
        let input = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(fixture);
        let output = std::env::temp_dir().join(format!("yt-audio-cli-test-{fixture}.wav"));

        to_wav(&input, &output).unwrap();

        let wav = std::fs::read(&output).unwrap();
        let peak = wav[44..]
            .chunks(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
            .max();

        assert_eq!(wav[..44], wav_header(2, rate, frames).unwrap());
        assert_eq!(wav.len() as u64, 44 + frames * 4);
        assert!(peak > Some(1000));
    }

    #[test]
    fn decodes_webm_to_wav() {
        decode("alarm.webm", 48_000, 411_528);
    }

    #[test]
    fn decodes_m4a_to_wav() {
        decode("alarm.m4a", 44_100, 379_904);
    }
}
