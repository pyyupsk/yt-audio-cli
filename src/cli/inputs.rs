use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

use super::progress;
use crate::audio::source::{ALL, Source};
use crate::youtube::client::Client;
use crate::youtube::url;

/// One thing to save.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Input {
    /// A YouTube video ID.
    Video(String),
    /// A downloaded stream on disk, such as a `.webm` file.
    Local(PathBuf, Source),
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Input::Video(id) => f.write_str(&url::watch_url(id)),
            Input::Local(path, _) => write!(f, "{}", path.display()),
        }
    }
}

/// Same rules as v0.2.3: one URL per line, blank lines and lines starting with `#` are skipped.
pub fn batch_urls(text: &str) -> impl Iterator<Item = String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
}

/// Keeps the first of each, so the same video from two URLs is saved once.
pub fn unique(inputs: Vec<Input>) -> Vec<Input> {
    let mut seen = HashSet::new();
    inputs
        .into_iter()
        .filter(|input| seen.insert(input.clone()))
        .collect()
}

/// A playlist URL becomes one input per video. For a Mix, only its video is kept.
pub fn expand(client: &Client, text: &str) -> Result<Vec<Input>, Box<dyn Error>> {
    let exts = || {
        let exts: Vec<String> = ALL.iter().map(|s| format!(".{}", s.ext())).collect();
        exts.join(" or ")
    };
    let path = Path::new(text);
    if path.is_file() {
        let source =
            Source::from_path(path).ok_or_else(|| format!("local file must be {}", exts()))?;
        return Ok(vec![Input::Local(path.to_path_buf(), source)]);
    }

    let video = url::video_id(text).map(|id| Input::Video(id.to_owned()));
    let Some(list) = url::playlist_id(text) else {
        return Ok(vec![video.ok_or_else(|| {
            format!("not a YouTube video URL or a {} file", exts())
        })?]);
    };

    if url::is_mix(list) {
        let video = video.ok_or("YouTube Mixes are not supported, use a video or playlist URL")?;
        progress::note(format!(
            "note: {text}: saving only the video, YouTube Mixes are not supported"
        ));
        return Ok(vec![video]);
    }

    let ids = client.playlist(list)?;
    progress::note(format!("playlist {list}: {} videos", ids.len()));

    Ok(ids.into_iter().map(Input::Video).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{client, fixture};

    #[test]
    fn reads_urls_files_and_mixes() {
        let client = client();
        let video = Input::Video("E-TVrIwwmpc".into());
        let local = fixture("alarm.webm");

        assert_eq!(
            expand(&client, "https://youtu.be/E-TVrIwwmpc").unwrap(),
            std::slice::from_ref(&video)
        );
        assert_eq!(
            expand(
                &client,
                "https://www.youtube.com/watch?v=E-TVrIwwmpc&list=RDE-TVrIwwmpc"
            )
            .unwrap(),
            [video]
        );
        assert_eq!(
            expand(&client, local.to_str().unwrap()).unwrap(),
            [Input::Local(local, Source::Opus)]
        );
        assert!(expand(&client, fixture("README.md").to_str().unwrap()).is_err());
        assert!(
            expand(
                &client,
                "https://www.youtube.com/playlist?list=RDE-TVrIwwmpc"
            )
            .is_err()
        );
        assert!(expand(&client, "https://example.com/watch?v=E-TVrIwwmpc").is_err());
    }

    #[test]
    fn reads_batch_file_lines() {
        let text = "# list\n\nhttps://youtu.be/E-TVrIwwmpc\n  https://youtu.be/kJQP7kiw5Fk  \n  # indented comment\n";

        assert_eq!(
            batch_urls(text).collect::<Vec<_>>(),
            [
                "https://youtu.be/E-TVrIwwmpc",
                "https://youtu.be/kJQP7kiw5Fk"
            ]
        );
    }

    #[test]
    fn removes_the_same_video_from_another_url() {
        let client = client();
        let inputs: Vec<Input> = [
            "https://youtu.be/E-TVrIwwmpc",
            "https://www.youtube.com/watch?v=E-TVrIwwmpc&t=3",
            "https://youtu.be/kJQP7kiw5Fk",
        ]
        .iter()
        .flat_map(|u| expand(&client, u).unwrap())
        .collect();

        assert_eq!(
            unique(inputs),
            [
                Input::Video("E-TVrIwwmpc".into()),
                Input::Video("kJQP7kiw5Fk".into())
            ]
        );
    }
}
