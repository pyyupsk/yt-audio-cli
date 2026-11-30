use std::error::Error;
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};
use ureq::Agent;

pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

pub(super) fn context() -> Value {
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

pub(super) fn innertube(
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

pub(super) fn find_all<'a>(value: &'a Value, key: &str, found: &mut Vec<&'a Value>) {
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
pub(super) fn visitor_data(agent: &Agent) -> Result<String, Box<dyn Error>> {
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
