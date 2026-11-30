use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use ogg::writing::{PacketWriteEndInfo, PacketWriter};

use super::tags::{Field, Tags};

const SERIAL: u32 = 1;

/// Writes Ogg Opus (RFC 7845). The last packet is held back until `finish`, because only it may
/// carry the trimmed end position.
pub struct OggOpus {
    ogg: PacketWriter<'static, BufWriter<File>>,
    position: u64,
    pending: Option<(Vec<u8>, u64)>,
}

impl OggOpus {
    /// `head` is a complete `OpusHead` packet.
    pub fn create(path: &Path, head: Vec<u8>, tags: &Tags) -> Result<Self, Box<dyn Error>> {
        let mut ogg = PacketWriter::new(BufWriter::new(File::create(path)?));
        ogg.write_packet(head, SERIAL, PacketWriteEndInfo::EndPage, 0)?;
        ogg.write_packet(opus_tags(tags)?, SERIAL, PacketWriteEndInfo::EndPage, 0)?;

        Ok(OggOpus {
            ogg,
            position: 0,
            pending: None,
        })
    }

    /// `samples` is the packet length at 48 kHz.
    pub fn push(&mut self, packet: Vec<u8>, samples: u64) -> Result<(), Box<dyn Error>> {
        if let Some((data, position)) = self.pending.take() {
            self.ogg
                .write_packet(data, SERIAL, PacketWriteEndInfo::NormalPacket, position)?;
        }
        self.position += samples;
        self.pending = Some((packet, self.position));

        Ok(())
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    /// `end` is pre-skip plus the real audio length. Audio after it is padding the player drops.
    pub fn finish(mut self, end: Option<u64>) -> Result<(), Box<dyn Error>> {
        let (data, last) = self.pending.take().ok_or("no Opus audio")?;
        let end = end.map_or(last, |e| e.min(last));
        self.ogg
            .write_packet(data, SERIAL, PacketWriteEndInfo::EndStream, end)?;
        self.ogg.into_inner().flush()?;

        Ok(())
    }
}

/// Channel count and pre-skip from an `OpusHead` packet (RFC 7845 section 5.1).
pub fn read_head(head: &[u8]) -> Result<(usize, u64), Box<dyn Error>> {
    if head.len() < 19 || !head.starts_with(b"OpusHead") {
        return Err("invalid OpusHead".into());
    }

    Ok((
        usize::from(head[9]),
        u64::from(u16::from_le_bytes([head[10], head[11]])),
    ))
}

/// RFC 7845 section 5.1, channel mapping family 0.
pub fn opus_head(
    channels: usize,
    pre_skip: usize,
    input_rate: u32,
) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut head = b"OpusHead".to_vec();
    head.push(1);
    head.push(u8::try_from(channels)?);
    head.extend_from_slice(&u16::try_from(pre_skip)?.to_le_bytes());
    head.extend_from_slice(&input_rate.to_le_bytes());
    head.extend_from_slice(&0i16.to_le_bytes());
    head.push(0);

    Ok(head)
}

/// RFC 7845 section 5.2.
fn opus_tags(tags: &Tags) -> Result<Vec<u8>, Box<dyn Error>> {
    let vendor = concat!("yt-audio-cli ", env!("CARGO_PKG_VERSION"));
    let comments: Vec<String> = tags
        .fields()
        .map(|(field, value)| {
            let key = match field {
                Field::Title => "TITLE",
                Field::Artist => "ARTIST",
            };
            format!("{key}={value}")
        })
        .collect();

    let mut out = b"OpusTags".to_vec();
    push_string(&mut out, vendor)?;
    out.extend_from_slice(&u32::try_from(comments.len())?.to_le_bytes());
    for comment in &comments {
        push_string(&mut out, comment)?;
    }
    Ok(out)
}

fn push_string(out: &mut Vec<u8>, s: &str) -> Result<(), Box<dyn Error>> {
    out.extend_from_slice(&u32::try_from(s.len())?.to_le_bytes());
    out.extend_from_slice(s.as_bytes());

    Ok(())
}
