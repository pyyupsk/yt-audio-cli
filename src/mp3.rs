use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use id3::{Tag, TagLike, Version};
use mp3lame_encoder::{
    Bitrate, Builder, FlushNoGap, InterleavedPcm, MonoPcm, Quality, max_required_buffer_size,
};

use crate::webm::Pcm;

/// Encodes the Opus audio of a WebM file. `kbps` rounds down to the nearest MP3 bitrate.
pub fn from_webm(
    input: &Path,
    output: &Path,
    kbps: u16,
    tags: &[(&str, &str)],
) -> Result<(), Box<dyn Error>> {
    let mut pcm = Pcm::open(input)?;

    let mut lame = Builder::new().ok_or("LAME failed to start")?;
    lame.set_num_channels(u8::try_from(pcm.channels())?)?;
    lame.set_sample_rate(48_000)?;
    lame.set_brate(bitrate(kbps))?;
    // LAME and FFmpeg default to 3, which is what v0.2.3 used.
    lame.set_quality(Quality::VeryNice)?;
    let mut lame = lame.build()?;

    let mut out = BufWriter::new(File::create(output)?);
    if !tags.is_empty() {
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
    mp3.reserve(7200);
    lame.flush_to_vec::<FlushNoGap>(&mut mp3)?;
    out.write_all(&mp3)?;
    out.flush()?;

    Ok(())
}

/// LAME writes ID3 text as Latin-1, so tags go through the id3 crate to keep non-Latin titles.
fn id3_tag(tags: &[(&str, &str)]) -> Tag {
    let mut tag = Tag::new();
    for (key, value) in tags {
        match *key {
            "TITLE" => tag.set_title(*value),
            "ARTIST" => tag.set_artist(*value),
            _ => {}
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

    #[test]
    fn rounds_bitrate_down() {
        assert!(matches!(bitrate(320), Bitrate::Kbps320));
        assert!(matches!(bitrate(200), Bitrate::Kbps192));
        assert!(matches!(bitrate(56), Bitrate::Kbps48));
        assert!(matches!(bitrate(32), Bitrate::Kbps32));
    }

    #[test]
    fn encodes_webm_to_tagged_mp3() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/alarm.webm");
        let output = std::env::temp_dir().join("yt-audio-cli-test-alarm.mp3");

        from_webm(
            &input,
            &output,
            128,
            &[("TITLE", "นาฬิกาปลุก"), ("ARTIST", "TimerTube")],
        )
        .unwrap();

        let tag = Tag::read_from_path(&output).unwrap();
        let mp3 = std::fs::read(&output).unwrap();
        let first_frame = mp3
            .windows(2)
            .position(|w| w[0] == 0xff && w[1] & 0xe0 == 0xe0);

        assert_eq!(tag.title(), Some("นาฬิกาปลุก"));
        assert_eq!(tag.artist(), Some("TimerTube"));
        assert!(first_frame.is_some());
        // 8.57 s at 128 kbps is about 137 kB.
        assert!((120_000..160_000).contains(&mp3.len()), "{}", mp3.len());
    }
}
