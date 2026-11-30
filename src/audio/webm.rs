use std::error::Error;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

use matroska_demuxer::{Frame, MatroskaFile, TrackType};

use super::pcm::Pcm;
use ogg::writing::{PacketWriteEndInfo, PacketWriter};

const SERIAL: u32 = 1;

struct OpusTrack {
    mkv: MatroskaFile<BufReader<File>>,
    number: u64,
    head: Vec<u8>,
    pre_skip: u64,
    /// Pre-skip plus the Matroska Duration, in 48 kHz samples.
    end: Option<u64>,
}

fn open(input: &Path) -> Result<OpusTrack, Box<dyn Error>> {
    let mkv = MatroskaFile::open(BufReader::new(File::open(input)?))?;
    let track = mkv
        .tracks()
        .iter()
        .find(|t| t.track_type() == TrackType::Audio && t.codec_id() == "A_OPUS")
        .ok_or("no Opus audio track")?;
    let number = track.track_number().get();
    let head = track
        .codec_private()
        .ok_or("Opus track has no OpusHead")?
        .to_vec();
    if head.len() < 19 || !head.starts_with(b"OpusHead") {
        return Err("invalid OpusHead".into());
    }

    let pre_skip = u64::from(u16::from_le_bytes([head[10], head[11]]));
    let scale = mkv.info().timestamp_scale().get();
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let end = mkv
        .info()
        .duration()
        .map(|d| pre_skip + (d * scale as f64 * 48e-6).round() as u64);

    Ok(OpusTrack {
        mkv,
        number,
        head,
        pre_skip,
        end,
    })
}

/// `tags` are Vorbis comments such as `("TITLE", "...")`.
pub fn to_opus(input: &Path, output: &Path, tags: &[(&str, &str)]) -> Result<(), Box<dyn Error>> {
    let OpusTrack {
        mut mkv,
        number,
        head,
        end,
        ..
    } = open(input)?;

    let mut ogg = PacketWriter::new(BufWriter::new(File::create(output)?));
    ogg.write_packet(head, SERIAL, PacketWriteEndInfo::EndPage, 0)?;
    ogg.write_packet(opus_tags(tags)?, SERIAL, PacketWriteEndInfo::EndPage, 0)?;

    // The last packet is held back so it can end the stream with a trimmed granule.
    let mut granule = 0;
    let mut pending: Option<(Vec<u8>, u64)> = None;
    let mut frame = Frame::default();
    while mkv.next_frame(&mut frame)? {
        if frame.track != number {
            continue;
        }

        if let Some((data, g)) = pending.take() {
            ogg.write_packet(data, SERIAL, PacketWriteEndInfo::NormalPacket, g)?;
        }
        granule += samples(&frame.data);
        pending = Some((std::mem::take(&mut frame.data), granule));
    }

    let (data, last) = pending.ok_or("Opus track has no audio")?;
    let last = end.map_or(last, |e| e.min(last));
    ogg.write_packet(data, SERIAL, PacketWriteEndInfo::EndStream, last)?;
    ogg.into_inner().flush()?;

    Ok(())
}

const MAX_FRAME: usize = 5760;

/// Decodes the Opus track at 48 kHz, without pre-skip and end padding.
pub struct OpusPcm {
    track: OpusTrack,
    opus: opus_rs::OpusDecoder,
    channels: usize,
    position: u64,
    frame: Frame,
    decoded: Vec<f32>,
    block: Vec<i16>,
}

impl OpusPcm {
    pub fn open(input: &Path) -> Result<Self, Box<dyn Error>> {
        let track = open(input)?;
        let channels = usize::from(track.head[9]);
        if !(1..=2).contains(&channels) {
            return Err("only mono and stereo Opus can be decoded".into());
        }

        Ok(OpusPcm {
            track,
            opus: opus_rs::OpusDecoder::new(48_000, channels)?,
            channels,
            position: 0,
            frame: Frame::default(),
            decoded: vec![0.0; MAX_FRAME * channels],
            block: Vec::new(),
        })
    }
}

impl Pcm for OpusPcm {
    fn channels(&self) -> usize {
        self.channels
    }

    fn rate(&self) -> u32 {
        48_000
    }

    fn next_block(&mut self) -> Result<Option<&[i16]>, Box<dyn Error>> {
        loop {
            crate::cli::stop::check()?;
            if !self.track.mkv.next_frame(&mut self.frame)? {
                return Ok(None);
            }
            if self.frame.track != self.track.number {
                continue;
            }

            let decoded = self
                .opus
                .decode(&self.frame.data, MAX_FRAME, &mut self.decoded)?;
            let position = self.position;
            let offset = |limit: u64| {
                usize::try_from(limit.saturating_sub(position)).map_or(decoded, |n| n.min(decoded))
            };
            let from = offset(self.track.pre_skip);
            let to = offset(self.track.end.unwrap_or(u64::MAX)).max(from);
            self.position += decoded as u64;

            self.block.clear();
            self.block.extend(
                self.decoded[from * self.channels..to * self.channels]
                    .iter()
                    .map(|s| to_i16(*s)),
            );
            return Ok(Some(&self.block));
        }
    }
}

#[expect(clippy::cast_possible_truncation)]
fn to_i16(sample: f32) -> i16 {
    (sample * 32768.0).round().clamp(-32768.0, 32767.0) as i16
}

/// RFC 7845 section 5.2.
pub fn opus_tags(tags: &[(&str, &str)]) -> Result<Vec<u8>, Box<dyn Error>> {
    let vendor = concat!("yt-audio-cli ", env!("CARGO_PKG_VERSION"));
    let mut out = b"OpusTags".to_vec();
    push_string(&mut out, vendor)?;
    out.extend_from_slice(&u32::try_from(tags.len())?.to_le_bytes());

    for (key, value) in tags {
        push_string(&mut out, &format!("{key}={value}"))?;
    }
    Ok(out)
}

fn push_string(out: &mut Vec<u8>, s: &str) -> Result<(), Box<dyn Error>> {
    out.extend_from_slice(&u32::try_from(s.len())?.to_le_bytes());
    out.extend_from_slice(s.as_bytes());

    Ok(())
}

/// Samples at 48 kHz in one Opus packet, from its TOC byte (RFC 6716 section 3.1).
fn samples(packet: &[u8]) -> u64 {
    let Some(&toc) = packet.first() else {
        return 0;
    };

    let config = usize::from(toc >> 3);
    let frame = match config {
        0..=11 => [480, 960, 1920, 2880][config % 4],
        12..=15 => [480, 960][config % 2],
        _ => [120, 240, 480, 960][config % 4],
    };
    let frames = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(0, |b| u64::from(b & 0x3f)),
    };

    frame * frames
}

#[cfg(test)]
mod tests {
    use super::*;
    use ogg::PacketReader;

    #[test]
    fn counts_samples_from_toc() {
        assert_eq!(samples(&[0xfc]), 960);
        assert_eq!(samples(&[0x70]), 480);
        assert_eq!(samples(&[0x19, 0, 0]), 2880 * 2);
        assert_eq!(samples(&[0xfb, 0x03]), 960 * 3);
        assert_eq!(samples(&[]), 0);
    }

    #[test]
    fn remuxes_webm_to_ogg_opus() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/alarm.webm");
        let output = std::env::temp_dir().join("yt-audio-cli-test-alarm.opus");

        to_opus(
            &input,
            &output,
            &[("TITLE", "Free Alarm Sound"), ("ARTIST", "TimerTube")],
        )
        .unwrap();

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
        assert!(tags.data.starts_with(b"OpusTags"));
        assert!(tags.data.ends_with(b"\x10\0\0\0ARTIST=TimerTube"));
        assert!(last.last_in_stream());
        assert_eq!(last.absgp_page() - pre_skip, 411_528);
    }
}
