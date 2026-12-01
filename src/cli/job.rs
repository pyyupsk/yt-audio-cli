use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

use super::inputs::Input;
use super::output::{skip, write_to};
use super::progress;
use crate::audio::encoding::Encoding;
use crate::audio::source::Source;
use crate::audio::tags::Tags;
use crate::utils::filename;
use crate::youtube::client::Client;
use crate::youtube::url;

pub struct Settings {
    pub output: PathBuf,
    pub encoding: Encoding,
    pub force: bool,
    pub tags: bool,
}

/// The title and the saved path, or `None` when the output already exists.
pub fn save(
    client: &Client,
    input: &Input,
    settings: &Settings,
) -> Result<Option<(String, PathBuf)>, Box<dyn Error>> {
    match input {
        Input::Video(id) => save_video(client, id, settings),
        Input::Local(path, source) => save_local(path, *source, settings),
    }
}

fn save_video(
    client: &Client,
    id: &str,
    settings: &Settings,
) -> Result<Option<(String, PathBuf)>, Box<dyn Error>> {
    let encoding = settings.encoding;
    let audio = client.audio(id, encoding.sources())?;
    let name = format!("{}.{}", filename::sanitize(&audio.title), encoding.ext());
    let output = settings.output.join(name);
    if skip(&output, settings.force) {
        return Ok(None);
    }

    let preferred = encoding.sources()[0];
    if audio.source != preferred {
        progress::info(format!(
            "{}: no {preferred} stream, using {}",
            url::watch_url(id),
            audio.source
        ));
    }
    let tags = if settings.tags {
        Tags {
            title: audio.title.clone(),
            artist: audio.author.clone(),
        }
    } else {
        Tags::default()
    };

    // Kept next to the output, because /tmp is often in RAM.
    let stream = settings
        .output
        .join(format!(".{id}-{}.{}", process::id(), audio.source.ext()));
    let bar = progress::download_bar(audio.size, &audio.title);
    let fetched = client.download(&audio.url, audio.size, &stream, &|bytes| bar.inc(bytes));
    if fetched.is_ok() {
        progress::converting(&bar, encoding.ext());
    }
    let result = fetched.and_then(|()| {
        write_to(&output, settings.force, |part| {
            encoding.write(audio.source, &stream, part, &tags)
        })
    });
    bar.finish_and_clear();
    let _ = fs::remove_file(&stream);

    result.map(|path| Some((audio.title, path)))
}

/// Remuxes without re-encoding and without tags, since a local file has no title to use.
fn save_local(
    path: &Path,
    source: Source,
    settings: &Settings,
) -> Result<Option<(String, PathBuf)>, Box<dyn Error>> {
    let encoding = Encoding::remux_of(source);
    let stem = path.file_stem().ok_or("local file has no name")?;
    let title = stem.to_string_lossy().into_owned();
    let name = format!("{title}.{}", encoding.ext());
    let output = settings.output.join(name);
    if skip(&output, settings.force) {
        return Ok(None);
    }

    write_to(&output, settings.force, |part| {
        encoding.write(source, path, part, &Tags::default())
    })
    .map(|path| Some((title, path)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{client, fixture, temp};

    #[test]
    fn remuxes_local_files_and_numbers_repeats() {
        let output = temp("job");
        fs::create_dir_all(&output).unwrap();
        let dotted = output.join("my.song.webm");
        fs::copy(fixture("alarm.webm"), &dotted).unwrap();
        let settings = Settings {
            output: output.join("out"),
            encoding: Encoding::Mp3 { kbps: 128 },
            force: false,
            tags: true,
        };
        fs::create_dir_all(&settings.output).unwrap();
        let client = client();
        let save_local = |path: PathBuf, source| {
            save(&client, &Input::Local(path, source), &settings)
                .unwrap()
                .map(|(_, path)| path)
        };

        assert_eq!(
            save_local(dotted.clone(), Source::Opus),
            Some(settings.output.join("my.song.opus"))
        );
        assert_eq!(
            save_local(fixture("alarm.m4a"), Source::Aac),
            Some(settings.output.join("alarm.aac"))
        );
        assert_eq!(
            save_local(dotted, Source::Opus),
            Some(settings.output.join("my.song (1).opus"))
        );
        assert_eq!(fs::read_dir(&settings.output).unwrap().count(), 3);
    }
}
