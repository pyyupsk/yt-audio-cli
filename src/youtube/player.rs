use std::error::Error;

use serde_json::json;

use super::client::Client;
use crate::audio::source::Source;

pub struct Audio {
    pub source: Source,
    pub title: String,
    pub author: String,
    pub url: String,
    pub size: u64,
}

impl Client {
    /// The first of `sources` the video has.
    pub fn audio(&self, id: &str, sources: &[Source]) -> Result<Audio, Box<dyn Error>> {
        let body = json!({
            "videoId": id,
            "contentCheckOk": true,
            "racyCheckOk": true,
        });
        let player = self.innertube("player", body)?;

        let status = &player["playabilityStatus"];
        if status["status"] != "OK" {
            let reason = status["reason"].as_str().unwrap_or("video is not playable");
            return Err(reason.into());
        }

        let formats = player["streamingData"]["adaptiveFormats"]
            .as_array()
            .ok_or("video has no streams")?;
        let (source, format) = sources
            .iter()
            .find_map(|s| Some((*s, formats.iter().find(|f| f["itag"] == itag(*s))?)))
            .ok_or_else(|| {
                let names: Vec<String> = sources.iter().map(ToString::to_string).collect();
                format!("video has no {} audio stream", names.join(" or "))
            })?;
        let url = format["url"].as_str().ok_or("stream URL is missing")?;
        let size = format["contentLength"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or("stream size is missing")?;

        let details = &player["videoDetails"];
        Ok(Audio {
            source,
            title: details["title"].as_str().unwrap_or(id).to_owned(),
            author: details["author"].as_str().unwrap_or_default().to_owned(),
            url: url.to_owned(),
            size,
        })
    }
}

fn itag(source: Source) -> u64 {
    match source {
        Source::Opus => 251,
        Source::Aac => 140,
    }
}
