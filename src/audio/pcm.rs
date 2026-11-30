use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

pub trait Pcm {
    fn channels(&self) -> usize;
    fn rate(&self) -> u32;
    /// The next block of interleaved 16-bit samples, `None` at the end.
    fn next_block(&mut self) -> Result<Option<&[i16]>, Box<dyn Error>>;
}

pub fn to_wav(mut pcm: Box<dyn Pcm>, output: &Path) -> Result<(), Box<dyn Error>> {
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
    use crate::audio::source::Source;
    use crate::testing::{AAC_FRAMES, OPUS_FRAMES, fixture, temp};

    fn decode(name: &str, rate: u32, frames: u64) {
        let input = fixture(name);
        let output = temp(&format!("{name}.wav"));

        let source = Source::from_path(&input).unwrap();
        to_wav(source.decoder(&input).unwrap(), &output).unwrap();

        let wav = std::fs::read(&output).unwrap();
        let peak = wav[44..]
            .chunks(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
            .max();

        let u32_at = |i: usize| u32::from_le_bytes(wav[i..i + 4].try_into().unwrap());
        let u16_at = |i: usize| u16::from_le_bytes(wav[i..i + 2].try_into().unwrap());

        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u16_at(22), 2);
        assert_eq!(u32_at(24), rate);
        assert_eq!(u16_at(34), 16);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u64::from(u32_at(40)), frames * 4);
        assert_eq!(wav.len() as u64, 44 + frames * 4);
        assert!(peak > Some(1000));
    }

    #[test]
    fn decodes_webm_to_wav() {
        decode("alarm.webm", 48_000, OPUS_FRAMES);
    }

    #[test]
    fn decodes_m4a_to_wav() {
        decode("alarm.m4a", 44_100, AAC_FRAMES);
    }
}
