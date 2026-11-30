use std::error::Error;

use serde_json::json;
use ureq::Agent;

use super::client::{context, innertube, visitor_data};

pub struct Audio {
    pub itag: u64,
    pub title: String,
    pub author: String,
    pub url: String,
    pub size: u64,
}

/// Uses the visionOS client: its stream URLs carry no `n` or signature, so no player.js is needed.
/// `itags` are tried in order.
pub fn audio(agent: &Agent, id: &str, itags: &[u64]) -> Result<Audio, Box<dyn Error>> {
    let visitor = visitor_data(agent)?;
    let body = json!({
        "context": context(),
        "videoId": id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    let player = innertube(agent, "player", &visitor, &body)?;

    let status = &player["playabilityStatus"];
    if status["status"] != "OK" {
        let reason = status["reason"].as_str().unwrap_or("video is not playable");
        return Err(reason.into());
    }

    let formats = player["streamingData"]["adaptiveFormats"]
        .as_array()
        .ok_or("video has no streams")?;
    let (itag, format) = itags
        .iter()
        .find_map(|i| Some((*i, formats.iter().find(|f| f["itag"] == *i)?)))
        .ok_or_else(|| format!("no audio stream {itags:?}"))?;
    let url = format["url"].as_str().ok_or("stream URL is missing")?;
    let size = format["contentLength"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or("stream size is missing")?;

    Ok(Audio {
        itag,
        title: player["videoDetails"]["title"]
            .as_str()
            .unwrap_or(id)
            .to_owned(),
        author: player["videoDetails"]["author"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        url: url.to_owned(),
        size,
    })
}
