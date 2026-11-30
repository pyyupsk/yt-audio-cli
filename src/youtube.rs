use std::error::Error;

use serde_json::{Value, json};
use ureq::Agent;

pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

pub struct Audio {
    pub title: String,
    pub author: String,
    pub url: String,
    pub size: u64,
}

pub fn video_id(input: &str) -> Option<&str> {
    let rest = input
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let rest = ["www.", "m.", "music."]
        .iter()
        .find_map(|p| rest.strip_prefix(p))
        .unwrap_or(rest);

    let id = if let Some(r) = rest.strip_prefix("youtu.be/") {
        r
    } else if let Some(r) = rest.strip_prefix("youtube.com/watch?") {
        r.split('&').find_map(|p| p.strip_prefix("v="))?
    } else {
        ["shorts/", "embed/", "live/"]
            .iter()
            .find_map(|p| rest.strip_prefix("youtube.com/")?.strip_prefix(p))?
    };
    let id = id.split(['?', '&', '#', '/']).next()?;

    let valid = id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid.then_some(id)
}

/// Uses the visionOS client: its stream URLs carry no `n` or signature, so no player.js is needed.
pub fn audio(agent: &Agent, id: &str, itag: u64) -> Result<Audio, Box<dyn Error>> {
    let visitor = visitor_data(agent)?;
    let body = json!({
        "context": {"client": {
            "clientName": "VISIONOS",
            "clientVersion": "1.02",
            "deviceMake": "Apple",
            "deviceModel": "RealityDevice17,1",
            "userAgent": USER_AGENT,
            "osName": "visionOS",
            "osVersion": "26.5.23O471",
            "hl": "en",
        }},
        "videoId": id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });

    let player: Value = agent
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("User-Agent", USER_AGENT)
        .header("X-YouTube-Client-Name", "101")
        .header("X-YouTube-Client-Version", "1.02")
        .header("Origin", "https://www.youtube.com")
        .header("X-Goog-Visitor-Id", &visitor)
        .send_json(&body)?
        .body_mut()
        .read_json()?;

    let status = &player["playabilityStatus"];
    if status["status"] != "OK" {
        let reason = status["reason"].as_str().unwrap_or("video is not playable");
        return Err(reason.into());
    }

    let format = player["streamingData"]["adaptiveFormats"]
        .as_array()
        .and_then(|f| f.iter().find(|f| f["itag"] == itag))
        .ok_or_else(|| format!("no audio stream {itag}"))?;
    let url = format["url"].as_str().ok_or("stream URL is missing")?;
    let size = format["contentLength"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or("stream size is missing")?;

    Ok(Audio {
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

fn visitor_data(agent: &Agent) -> Result<String, Box<dyn Error>> {
    let text = agent
        .get("https://www.youtube.com/sw.js_data")
        .header("User-Agent", USER_AGENT)
        .call()?
        .body_mut()
        .read_to_string()?;

    let data: Value = serde_json::from_str(text.trim_start_matches(")]}'"))?;
    find_visitor(&data)
        .map(str::to_owned)
        .ok_or_else(|| "visitor data not found".into())
}

fn find_visitor(value: &Value) -> Option<&str> {
    match value {
        Value::String(s) if s.starts_with("Cg") && s.len() > 20 => Some(s),
        Value::Array(items) => items.iter().find_map(find_visitor),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_video_id_in_url_forms() {
        for url in [
            "https://www.youtube.com/watch?v=E-TVrIwwmpc",
            "https://youtube.com/watch?feature=share&v=E-TVrIwwmpc&t=3",
            "https://m.youtube.com/watch?v=E-TVrIwwmpc",
            "https://music.youtube.com/watch?v=E-TVrIwwmpc&list=RD",
            "https://youtu.be/E-TVrIwwmpc?si=abc",
            "https://www.youtube.com/shorts/E-TVrIwwmpc",
            "https://www.youtube.com/embed/E-TVrIwwmpc",
            "https://www.youtube.com/live/E-TVrIwwmpc?feature=share",
            "youtube.com/watch?v=E-TVrIwwmpc",
        ] {
            assert_eq!(video_id(url), Some("E-TVrIwwmpc"), "{url}");
        }

        assert_eq!(video_id("https://example.com/watch?v=E-TVrIwwmpc"), None);
        assert_eq!(video_id("https://youtu.be/short"), None);
        assert_eq!(video_id("alarm.webm"), None);
    }

    #[test]
    fn finds_visitor_data_in_sw_js_data() {
        let data = json!([[
            "yt.sw.adr",
            null,
            [[["th", "TH", null, "", "CgthdWQ4SThOSi1XayjpqbXYBjIK"]]]
        ]]);

        assert_eq!(find_visitor(&data), Some("CgthdWQ4SThOSi1XayjpqbXYBjIK"));
        assert_eq!(find_visitor(&json!([["Cg"]])), None);
    }
}
