use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::well_known::CODEC_ID_AAC;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::default::codecs::AacDecoder;
use symphonia::default::formats::IsoMp4Reader;

use super::pcm::Pcm;

/// The reader and its first AAC track.
fn open(
    input: &Path,
) -> Result<(IsoMp4Reader<'static>, u32, AudioCodecParameters), Box<dyn Error>> {
    let source = Box::new(File::open(input)?);
    let mp4 = IsoMp4Reader::try_new(
        MediaSourceStream::new(source, MediaSourceStreamOptions::default()),
        FormatOptions::default(),
    )?;
    let (track, params) = mp4
        .tracks()
        .iter()
        .find_map(|t| match &t.codec_params {
            Some(CodecParameters::Audio(p)) if p.codec == CODEC_ID_AAC => Some((t.id, p.clone())),
            _ => None,
        })
        .ok_or("no AAC audio track")?;

    Ok((mp4, track, params))
}

pub fn to_aac(input: &Path, output: &Path) -> Result<(), Box<dyn Error>> {
    let (mut mp4, track, params) = open(input)?;
    let config = adts_config(
        params
            .extra_data
            .as_deref()
            .ok_or("AAC track has no config")?,
    )?;

    let mut out = BufWriter::new(File::create(output)?);
    let mut frames = 0;
    while let Some(packet) = mp4.next_packet()? {
        crate::stop::check()?;
        if packet.track_id != track {
            continue;
        }

        out.write_all(&adts_header(config, packet.data.len())?)?;
        out.write_all(&packet.data)?;
        frames += 1;
    }
    out.flush()?;

    if frames == 0 {
        return Err("AAC track has no audio".into());
    }
    Ok(())
}

pub struct AacPcm {
    mp4: IsoMp4Reader<'static>,
    aac: AacDecoder,
    track: u32,
    channels: usize,
    rate: u32,
    block: Vec<i16>,
}

impl AacPcm {
    pub fn open(input: &Path) -> Result<Self, Box<dyn Error>> {
        let (mp4, track, params) = open(input)?;
        let channels = params
            .channels
            .as_ref()
            .ok_or("AAC track has no channel layout")?
            .count();
        let rate = params.sample_rate.ok_or("AAC track has no sample rate")?;

        Ok(AacPcm {
            aac: AacDecoder::try_new(&params, &AudioDecoderOptions::default())?,
            mp4,
            track,
            channels,
            rate,
            block: Vec::new(),
        })
    }
}

impl Pcm for AacPcm {
    fn channels(&self) -> usize {
        self.channels
    }

    fn rate(&self) -> u32 {
        self.rate
    }

    fn next_block(&mut self) -> Result<Option<&[i16]>, Box<dyn Error>> {
        loop {
            let Some(packet) = self.mp4.next_packet()? else {
                return Ok(None);
            };
            if packet.track_id != self.track {
                continue;
            }

            let decoded = self.aac.decode(&packet)?;
            self.block.resize(decoded.samples_interleaved(), 0);
            decoded.copy_to_slice_interleaved(&mut self.block);
            return Ok(Some(&self.block));
        }
    }
}

/// Profile, sample rate index and channel layout from an AudioSpecificConfig (ISO 14496-3 1.6.2.1).
fn adts_config(asc: &[u8]) -> Result<[u8; 3], Box<dyn Error>> {
    let [a, b, ..] = *asc else {
        return Err("AudioSpecificConfig too short".into());
    };

    let object = a >> 3;
    let rate = ((a & 0x07) << 1) | (b >> 7);
    let channels = (b >> 3) & 0x0f;
    if !(1..=4).contains(&object) || rate > 12 || !(1..=7).contains(&channels) {
        return Err(format!("AAC config not supported in ADTS: {asc:02x?}").into());
    }

    Ok([object - 1, rate, channels])
}

/// 7-byte ADTS header without CRC (ISO 14496-3 1.A.2.2).
fn adts_header(
    [profile, rate, channels]: [u8; 3],
    payload: usize,
) -> Result<[u8; 7], Box<dyn Error>> {
    let len = u32::try_from(payload + 7)?;
    if len > 0x1fff {
        return Err("AAC frame too large for ADTS".into());
    }

    // 13-bit frame length followed by the 5 high bits of buffer fullness 0x7ff.
    let [_, high, mid, low] = ((len << 5) | 0x1f).to_be_bytes();
    Ok([
        0xff,
        0xf1,
        (profile << 6) | (rate << 2) | (channels >> 2),
        ((channels & 0x03) << 6) | high,
        mid,
        low,
        0xfc,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{fixture, temp};

    #[test]
    fn reads_aac_lc_stereo_44100() {
        assert_eq!(adts_config(&[0x12, 0x10]).unwrap(), [1, 4, 2]);
        assert!(adts_config(&[0x12]).is_err());
        assert!(adts_config(&[0x2b, 0x10]).is_err());
    }

    #[test]
    fn remuxes_fragmented_m4a_to_adts() {
        let input = fixture("alarm.m4a");
        let output = temp("alarm.aac");

        to_aac(&input, &output).unwrap();

        let data = std::fs::read(&output).unwrap();
        let mut at = 0;
        let mut frames = 0;
        while at < data.len() {
            assert_eq!(data[at..at + 2], [0xff, 0xf1]);
            at += (usize::from(data[at + 3] & 0x03) << 11)
                | (usize::from(data[at + 4]) << 3)
                | usize::from(data[at + 5] >> 5);
            frames += 1;
        }

        // AAC LC, 44.1 kHz, stereo.
        assert_eq!(data[2..4], [0x50, 0x80]);
        assert_eq!(at, data.len());
        assert_eq!(frames, 371);
    }
}
