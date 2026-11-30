use std::error::Error;
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};
use ureq::Agent;

pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

pub struct Audio {
    pub itag: u64,
    pub title: String,
    pub author: String,
    pub url: String,
    pub size: u64,
}

/// The URL without scheme and `www.`, `m.` or `music.`.
fn without_host_prefix(input: &str) -> &str {
    let rest = input
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    ["www.", "m.", "music."]
        .iter()
        .find_map(|p| rest.strip_prefix(p))
        .unwrap_or(rest)
}

pub fn video_id(input: &str) -> Option<&str> {
    let rest = without_host_prefix(input);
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

/// The `list=` value of a youtube.com URL.
pub fn playlist_id(input: &str) -> Option<&str> {
    let rest = without_host_prefix(input).strip_prefix("youtube.com/")?;
    let (_, query) = rest.split_once('?')?;

    query
        .split(['&', '#'])
        .find_map(|p| p.strip_prefix("list="))
        .filter(|id| !id.is_empty())
}

/// Video IDs of a playlist, 20 per request.
pub fn playlist(agent: &Agent, id: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let visitor = visitor_data(agent)?;
    let mut body = json!({"context": context(), "browseId": format!("VL{id}")});
    let mut ids = Vec::new();
    loop {
        let page = innertube(agent, "browse", &visitor, &body).map_err(|e| {
            if matches!(e.downcast_ref(), Some(ureq::Error::StatusCode(400 | 404))) {
                "playlist does not exist or is private".into()
            } else {
                e
            }
        })?;
        let mut videos = Vec::new();
        find_all(&page, "playlistVideoRenderer", &mut videos);
        ids.extend(
            videos
                .iter()
                .filter_map(|v| v["videoId"].as_str())
                .map(str::to_owned),
        );

        let mut next = Vec::new();
        find_all(&page, "nextContinuationData", &mut next);
        let Some(token) = next.first().and_then(|n| n["continuation"].as_str()) else {
            break;
        };
        body = json!({"context": context(), "continuation": token});
    }

    if ids.is_empty() {
        return Err("playlist is empty, private or does not exist".into());
    }
    Ok(ids)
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

fn context() -> Value {
    json!({"client": {
        "clientName": "VISIONOS",
        "clientVersion": "1.02",
        "deviceMake": "Apple",
        "deviceModel": "RealityDevice17,1",
        "userAgent": USER_AGENT,
        "osName": "visionOS",
        "osVersion": "26.5.23O471",
        "hl": "en",
    }})
}

fn innertube(
    agent: &Agent,
    endpoint: &str,
    visitor: &str,
    body: &Value,
) -> Result<Value, Box<dyn Error>> {
    Ok(agent
        .post(format!(
            "https://www.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false"
        ))
        .header("User-Agent", USER_AGENT)
        .header("X-YouTube-Client-Name", "101")
        .header("X-YouTube-Client-Version", "1.02")
        .header("Origin", "https://www.youtube.com")
        .header("X-Goog-Visitor-Id", visitor)
        .send_json(body)?
        .body_mut()
        .read_json()?)
}

fn find_all<'a>(value: &'a Value, key: &str, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if k == key {
                    found.push(v);
                }
                find_all(v, key, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|v| find_all(v, key, found)),
        _ => {}
    }
}

/// Fetched once per run and shared by all workers, so a playlist sends one request for it, not one per video.
fn visitor_data(agent: &Agent) -> Result<String, Box<dyn Error>> {
    static VISITOR: Mutex<Option<String>> = Mutex::new(None);

    let mut visitor = VISITOR.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(v) = visitor.as_ref() {
        return Ok(v.clone());
    }

    let fetched = fetch_visitor_data(agent)?;
    *visitor = Some(fetched.clone());
    Ok(fetched)
}

fn fetch_visitor_data(agent: &Agent) -> Result<String, Box<dyn Error>> {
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
    fn finds_playlist_id() {
        let id = "PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI";

        assert_eq!(
            playlist_id(&format!("https://www.youtube.com/playlist?list={id}")),
            Some(id)
        );
        assert_eq!(
            playlist_id(&format!(
                "https://youtube.com/watch?v=E-TVrIwwmpc&list={id}&index=2"
            )),
            Some(id)
        );
        assert_eq!(
            playlist_id(&format!("https://music.youtube.com/playlist?list={id}#x")),
            Some(id)
        );
        assert_eq!(
            playlist_id("https://www.youtube.com/watch?v=E-TVrIwwmpc"),
            None
        );
        assert_eq!(playlist_id("https://www.youtube.com/playlist?list="), None);
        assert_eq!(
            playlist_id(&format!("https://example.com/?list={id}")),
            None
        );
    }

    #[test]
    fn finds_nested_keys() {
        let page = json!({"a": [{"playlistVideoRenderer": {"videoId": "x"}}, {"b": {"playlistVideoRenderer": {"videoId": "y"}}}]});
        let mut found = Vec::new();

        find_all(&page, "playlistVideoRenderer", &mut found);

        assert_eq!(
            found
                .iter()
                .map(|v| v["videoId"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["x", "y"]
        );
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
