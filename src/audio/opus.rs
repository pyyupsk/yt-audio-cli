use std::error::Error;
use std::path::Path;

use opus_rs::{Application, OpusEncoder};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};

use super::ogg::{OggOpus, opus_head};
use super::pcm::Pcm;
use super::tags::Tags;

const RATE: usize = 48_000;
const FRAME: usize = 960;
// The AAC streams this is used for are 128 kbps, so a higher Opus bitrate adds nothing.
const BITRATE: i32 = 128_000;

/// Re-encodes decoded audio to Ogg Opus at 48 kHz.
pub fn encode(mut pcm: Box<dyn Pcm>, output: &Path, tags: &Tags) -> Result<(), Box<dyn Error>> {
    let (channels, rate) = (pcm.channels(), pcm.rate() as usize);

    let mut resampler = (rate != RATE)
        .then(|| Fft::<f32>::new(rate, RATE, 1024, channels, FixedSync::Input))
        .transpose()?;
    let mut opus = OpusEncoder::new(i32::try_from(RATE)?, channels, Application::Audio)?;
    opus.bitrate_bps = BITRATE;
    let pre_skip = opus.lookahead();

    let head = opus_head(channels, pre_skip, pcm.rate())?;
    let mut stream = Frames {
        ogg: OggOpus::create(output, head, tags)?,
        opus,
        channels,
        skip: resampler.as_ref().map_or(0, Resampler::output_delay),
        queue: Vec::new(),
        packet: vec![0; 4000],
    };
    let mut input_frames = 0;
    let mut waiting = Vec::new();
    let mut converted = Vec::new();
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
            stream.push(&converted)?;
        }
    }

    let end = u64::try_from((input_frames * RATE).div_ceil(rate) + pre_skip)?;
    if let Some(resampler) = resampler.as_mut() {
        // Silence pushes the resampler's delayed tail out. Every pass makes output, so this ends.
        while stream.encoded_and_queued() < end {
            let indexing = Indexing::new().partial_len(waiting.len() / channels);
            waiting.resize(resampler.input_frames_next() * channels, 0.0);
            resample(
                resampler,
                &waiting,
                channels,
                Some(&indexing),
                &mut converted,
            )?;
            waiting.clear();
            stream.push(&converted)?;
        }
    }
    stream.finish(end)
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

struct Frames {
    ogg: OggOpus,
    opus: OpusEncoder,
    channels: usize,
    /// Resampler delay still to drop, in frames.
    skip: usize,
    queue: Vec<f32>,
    packet: Vec<u8>,
}

impl Frames {
    fn push(&mut self, samples: &[f32]) -> Result<(), Box<dyn Error>> {
        let dropped = (self.skip * self.channels).min(samples.len());
        self.skip -= dropped / self.channels;
        self.queue.extend_from_slice(&samples[dropped..]);
        while self.queue.len() >= FRAME * self.channels {
            let frame: Vec<f32> = self.queue.drain(..FRAME * self.channels).collect();
            self.encode(&frame)?;
        }

        Ok(())
    }

    fn encoded_and_queued(&self) -> u64 {
        self.ogg.position() + (self.queue.len() / self.channels) as u64
    }

    fn encode(&mut self, frame: &[f32]) -> Result<(), Box<dyn Error>> {
        let len = self.opus.encode(frame, FRAME, &mut self.packet)?;
        self.ogg.push(self.packet[..len].to_vec(), FRAME as u64)
    }

    fn finish(mut self, end: u64) -> Result<(), Box<dyn Error>> {
        if !self.queue.is_empty() {
            let mut last = std::mem::take(&mut self.queue);
            last.resize(FRAME * self.channels, 0.0);
            self.encode(&last)?;
        }
        self.ogg.finish(Some(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::source::Source;
    use crate::testing::{AAC_FRAMES, fixture, temp};
    use ogg::PacketReader;
    use std::fs::File;
    use std::io::BufReader;

    #[test]
    fn encodes_m4a_to_ogg_opus() {
        let input = fixture("alarm.m4a");
        let output = temp("alarm-aac.opus");

        let tags = Tags {
            title: "Free Alarm Sound".into(),
            ..Tags::default()
        };
        encode(Source::Aac.decoder(&input).unwrap(), &output, &tags).unwrap();

        let mut reader = PacketReader::new(BufReader::new(File::open(&output).unwrap()));
        let head = reader.read_packet().unwrap().unwrap();
        let tags = reader.read_packet().unwrap().unwrap();
        let mut last = None;
        while let Some(p) = reader.read_packet().unwrap() {
            last = Some(p);
        }
        let last = last.unwrap();
        let (_, pre_skip) = crate::audio::ogg::read_head(&head.data).unwrap();

        assert!(head.data.starts_with(b"OpusHead"));
        assert!(tags.data.ends_with(b"TITLE=Free Alarm Sound"));
        assert!(last.last_in_stream());
        assert_eq!(
            last.absgp_page() - pre_skip,
            (AAC_FRAMES * 48_000).div_ceil(44_100)
        );
    }
}
