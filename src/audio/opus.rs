use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use ogg::writing::{PacketWriteEndInfo, PacketWriter};
use opus_rs::{Application, OpusEncoder};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};

use super::pcm;
use super::webm::opus_tags;

const RATE: usize = 48_000;
const FRAME: usize = 960;
const SERIAL: u32 = 1;
// The AAC streams this is used for are 128 kbps, so a higher Opus bitrate adds nothing.
const BITRATE: i32 = 128_000;

/// Re-encodes a decodable file (here AAC from M4A) to Ogg Opus at 48 kHz.
pub fn encode(input: &Path, output: &Path, tags: &[(&str, &str)]) -> Result<(), Box<dyn Error>> {
    let mut pcm = pcm::open(input)?;
    let (channels, rate) = (pcm.channels(), pcm.rate() as usize);

    let mut resampler = (rate != RATE)
        .then(|| Fft::<f32>::new(rate, RATE, 1024, channels, FixedSync::Input))
        .transpose()?;
    let mut opus = OpusEncoder::new(48_000, channels, Application::Audio)?;
    opus.bitrate_bps = BITRATE;
    let pre_skip = opus.lookahead();

    let mut ogg = PacketWriter::new(BufWriter::new(File::create(output)?));
    ogg.write_packet(
        opus_head(channels, pre_skip, rate)?,
        SERIAL,
        PacketWriteEndInfo::EndPage,
        0,
    )?;
    ogg.write_packet(opus_tags(tags)?, SERIAL, PacketWriteEndInfo::EndPage, 0)?;

    let mut stream = Stream {
        ogg,
        opus,
        channels,
        queue: Vec::new(),
        packet: vec![0; 4000],
        granule: 0,
        pending: None,
    };
    let mut input_frames = 0;
    let mut waiting = Vec::new();
    let mut converted = Vec::new();
    let mut skip = resampler.as_ref().map_or(0, Resampler::output_delay);
    while let Some(block) = pcm.next_block()? {
        input_frames += block.len() / channels;
        let samples = block.iter().map(|s| f32::from(*s) / 32768.0);
        let Some(resampler) = resampler.as_mut() else {
            stream.push(&samples.collect::<Vec<_>>())?;
            continue;
        };

        waiting.extend(samples);
        while waiting.len() / channels >= resampler.input_frames_next() {
            let used = resample(resampler, &waiting, channels, None, &mut converted)?;
            waiting.drain(..used * channels);
            let from = (skip * channels).min(converted.len());
            skip -= from / channels;
            stream.push(&converted[from..])?;
        }
    }

    // 48 kHz frames of real audio, then enough silence to flush the resampler and the encoder.
    let total = (input_frames * RATE).div_ceil(rate);
    if let Some(resampler) = resampler.as_mut() {
        let mut flushed = 0;
        while stream.queued_or_sent() < total + pre_skip && flushed < 64 {
            let len = waiting.len() / channels;
            let indexing = Indexing::new().partial_len(len);
            waiting.resize(resampler.input_frames_next() * channels, 0.0);
            resample(
                resampler,
                &waiting,
                channels,
                Some(&indexing),
                &mut converted,
            )?;
            waiting.clear();
            let from = (skip * channels).min(converted.len());
            skip -= from / channels;
            stream.push(&converted[from..])?;
            flushed += 1;
        }
    }
    stream.finish(total + pre_skip)
}

/// Returns the input frames used. `out` gets the interleaved output.
fn resample(
    resampler: &mut Fft<f32>,
    input: &[f32],
    channels: usize,
    indexing: Option<&Indexing>,
    out: &mut Vec<f32>,
) -> Result<usize, Box<dyn Error>> {
    out.resize(resampler.output_frames_max() * channels, 0.0);
    let frames_in = input.len() / channels;
    let frames_out = out.len() / channels;
    let (used, made) = resampler.process_into_buffer(
        &InterleavedSlice::new(input, channels, frames_in)?,
        &mut InterleavedSlice::new_mut(out, channels, frames_out)?,
        indexing,
    )?;
    out.truncate(made * channels);

    Ok(used)
}

/// Cuts 20 ms frames, encodes them and writes Ogg pages. The last packet waits for `finish`.
struct Stream {
    ogg: PacketWriter<'static, BufWriter<File>>,
    opus: OpusEncoder,
    channels: usize,
    queue: Vec<f32>,
    packet: Vec<u8>,
    granule: u64,
    pending: Option<(Vec<u8>, u64)>,
}

impl Stream {
    fn push(&mut self, samples: &[f32]) -> Result<(), Box<dyn Error>> {
        self.queue.extend_from_slice(samples);
        while self.queue.len() >= FRAME * self.channels {
            let frame: Vec<f32> = self.queue.drain(..FRAME * self.channels).collect();
            self.encode(&frame)?;
        }

        Ok(())
    }

    /// Frames already encoded plus frames waiting in the queue.
    fn queued_or_sent(&self) -> usize {
        usize::try_from(self.granule).unwrap_or(usize::MAX) + self.queue.len() / self.channels
    }

    fn encode(&mut self, frame: &[f32]) -> Result<(), Box<dyn Error>> {
        let len = self.opus.encode(frame, FRAME, &mut self.packet)?;
        if let Some((data, granule)) = self.pending.take() {
            self.ogg
                .write_packet(data, SERIAL, PacketWriteEndInfo::NormalPacket, granule)?;
        }
        self.granule += FRAME as u64;
        self.pending = Some((self.packet[..len].to_vec(), self.granule));

        Ok(())
    }

    /// `end` is the granule of the last real sample: pre-skip plus the audio length.
    fn finish(mut self, end: usize) -> Result<(), Box<dyn Error>> {
        if !self.queue.is_empty() {
            let mut last = std::mem::take(&mut self.queue);
            last.resize(FRAME * self.channels, 0.0);
            self.encode(&last)?;
        }

        let (data, granule) = self.pending.take().ok_or("no audio to encode")?;
        let end = granule.min(u64::try_from(end)?);
        self.ogg
            .write_packet(data, SERIAL, PacketWriteEndInfo::EndStream, end)?;
        self.ogg.into_inner().flush()?;

        Ok(())
    }
}

/// RFC 7845 section 5.1, channel mapping family 0.
fn opus_head(
    channels: usize,
    pre_skip: usize,
    input_rate: usize,
) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut head = b"OpusHead".to_vec();
    head.push(1);
    head.push(u8::try_from(channels)?);
    head.extend_from_slice(&u16::try_from(pre_skip)?.to_le_bytes());
    head.extend_from_slice(&u32::try_from(input_rate)?.to_le_bytes());
    head.extend_from_slice(&0i16.to_le_bytes());
    head.push(0);

    Ok(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ogg::PacketReader;
    use std::io::BufReader;

    #[test]
    fn encodes_m4a_to_ogg_opus() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/alarm.m4a");
        let output = std::env::temp_dir().join("yt-audio-cli-test-alarm-aac.opus");

        encode(&input, &output, &[("TITLE", "Free Alarm Sound")]).unwrap();

        let mut reader = PacketReader::new(BufReader::new(File::open(&output).unwrap()));
        let head = reader.read_packet().unwrap().unwrap();
        let tags = reader.read_packet().unwrap().unwrap();
        let mut last = None;
        while let Some(p) = reader.read_packet().unwrap() {
            last = Some(p);
        }
        let last = last.unwrap();
        let pre_skip = u64::from(u16::from_le_bytes([head.data[10], head.data[11]]));

        assert!(head.data.starts_with(b"OpusHead"));
        assert!(tags.data.ends_with(b"TITLE=Free Alarm Sound"));
        assert!(last.last_in_stream());
        // 379 904 frames at 44.1 kHz are 413 501 frames at 48 kHz.
        assert_eq!(last.absgp_page() - pre_skip, 413_501);
    }
}
