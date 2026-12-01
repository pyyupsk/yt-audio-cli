use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use id3::{Tag, TagLike, Version};
use mp3lame_encoder::{
    Bitrate, Builder, FlushNoGap, InterleavedPcm, MonoPcm, Quality, max_required_buffer_size,
};

use super::pcm::Pcm;
use super::tags::{Field, Tags};

/// `kbps` rounds down to the nearest MP3 bitrate.
pub fn encode(
    mut pcm: Box<dyn Pcm>,
    output: &Path,
    kbps: u16,
    tags: &Tags,
) -> Result<(), Box<dyn Error>> {
    let mut lame = Builder::new().ok_or("LAME failed to start")?;
    lame.set_num_channels(u8::try_from(pcm.channels())?)?;
    lame.set_sample_rate(pcm.rate())?;
    lame.set_brate(bitrate(kbps))?;
    // LAME and FFmpeg default to 3, which is what v0.2.3 used.
    lame.set_quality(Quality::VeryNice)?;
    let mut lame = lame.build()?;

    let mut out = BufWriter::new(File::create(output)?);
    if tags.fields().next().is_some() {
        id3_tag(tags).write_to(&mut out, Version::Id3v23)?;
    }

    // encode_to_vec passes the free capacity to LAME, and LAME reads 0 as unlimited, so always reserve.
    let channels = pcm.channels();
    let mut mp3 = Vec::new();
    while let Some(block) = pcm.next_block()? {
        mp3.clear();
        mp3.reserve(max_required_buffer_size(block.len() / channels));
        if channels == 1 {
            lame.encode_to_vec(MonoPcm(block), &mut mp3)?;
        } else {
            lame.encode_to_vec(InterleavedPcm(block), &mut mp3)?;
        }
        out.write_all(&mp3)?;
    }

    mp3.clear();
    // LAME's documented minimum buffer for a flush.
    mp3.reserve(7200);
    lame.flush_to_vec::<FlushNoGap>(&mut mp3)?;
    out.write_all(&mp3)?;
    out.flush()?;

    Ok(())
}

/// LAME writes ID3 text as Latin-1, so tags go through the id3 crate to keep non-Latin titles.
fn id3_tag(tags: &Tags) -> Tag {
    let mut tag = Tag::new();
    for (field, value) in tags.fields() {
        match field {
            Field::Title => tag.set_title(value),
            Field::Artist => tag.set_artist(value),
        }
    }

    tag
}

fn bitrate(kbps: u16) -> Bitrate {
    match kbps {
        320.. => Bitrate::Kbps320,
        256.. => Bitrate::Kbps256,
        224.. => Bitrate::Kbps224,
        192.. => Bitrate::Kbps192,
        160.. => Bitrate::Kbps160,
        128.. => Bitrate::Kbps128,
        112.. => Bitrate::Kbps112,
        96.. => Bitrate::Kbps96,
        80.. => Bitrate::Kbps80,
        64.. => Bitrate::Kbps64,
        48.. => Bitrate::Kbps48,
        40.. => Bitrate::Kbps40,
        _ => Bitrate::Kbps32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::source::Source;
    use crate::testing::{fixture, temp};

    #[test]
    fn encodes_webm_to_tagged_mp3() {
        let input = fixture("alarm.webm");
        let output = temp("alarm.mp3");

        let tags = Tags {
            title: "นาฬิกาปลุก".into(),
            artist: "TimerTube".into(),
        };
        encode(Source::Opus.decoder(&input).unwrap(), &output, 200, &tags).unwrap();

        let tag = Tag::read_from_path(&output).unwrap();
        let mp3 = std::fs::read(&output).unwrap();
        // The ID3v2 size is 4 bytes of 7 bits each, after a 10-byte header.
        let frame = 10 + mp3[6..10].iter().fold(0, |n, b| n << 7 | usize::from(*b));

        assert_eq!(tag.title(), Some("นาฬิกาปลุก"));
        assert_eq!(tag.artist(), Some("TimerTube"));
        assert_eq!(mp3[frame..frame + 2], [0xff, 0xfb]);
        // MPEG-1 Layer III bitrate index 11 is 192 kbps: 200 rounds down to it.
        assert_eq!(mp3[frame + 2] >> 4, 11);
        // 8.57 s at 192 kbps is about 206 kB.
        assert!((190_000..225_000).contains(&mp3.len()), "{}", mp3.len());
    }
}
