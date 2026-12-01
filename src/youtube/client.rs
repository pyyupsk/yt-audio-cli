use std::error::Error;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use ureq::Agent;

use crate::net::download;
use crate::net::retry::Retry;

const CLIENT_NAME: &str = "VISIONOS";
const CLIENT_ID: &str = "101";
const CLIENT_VERSION: &str = "1.02";
/// Also used for the stream download: googlevideo URLs are tied to the client that asked for them.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

/// Talks to YouTube as the visionOS app: its stream URLs carry no `n` or signature, so no
/// player.js is needed.
pub struct Client {
    agent: Agent,
    visitor: Mutex<Option<String>>,
    retry: Retry,
}

impl Client {
    /// Every request is retried with `retry`.
    pub fn new(retry: Retry) -> Self {
        let agent = Agent::config_builder()
            .user_agent(USER_AGENT)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .timeout_per_write(Some(Duration::from_secs(30)))
            .build()
            .into();

        Client {
            agent,
            visitor: Mutex::new(None),
            retry,
        }
    }

    /// Saves `size` bytes of a stream URL from this client to `path`. `progress` gets each written
    /// byte count.
    pub fn download(
        &self,
        url: &str,
        size: u64,
        path: &Path,
        progress: &dyn Fn(u64),
    ) -> Result<(), Box<dyn Error>> {
        download::fetch(&self.agent, url, size, path, &self.retry, progress)
    }

    /// Sends `body` with the client context added.
    pub(super) fn innertube(
        &self,
        endpoint: &str,
        mut body: Value,
    ) -> Result<Value, Box<dyn Error>> {
        body["context"] = json!({"client": {
            "clientName": CLIENT_NAME,
            "clientVersion": CLIENT_VERSION,
            "deviceMake": "Apple",
            "deviceModel": "RealityDevice17,1",
            "userAgent": USER_AGENT,
            "osName": "visionOS",
            "osVersion": "26.5.23O471",
            "hl": "en",
        }});

        let url = format!("https://www.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false");
        self.retry.run(|| {
            let visitor = self.visitor()?;
            Ok(self
                .agent
                .post(&url)
                .header("X-YouTube-Client-Name", CLIENT_ID)
                .header("X-YouTube-Client-Version", CLIENT_VERSION)
                .header("Origin", "https://www.youtube.com")
                .header("X-Goog-Visitor-Id", &visitor)
                .send_json(&body)?
                .body_mut()
                .read_json()?)
        })
    }

    /// Asked once per run, so a playlist does not send one request per video.
    fn visitor(&self) -> Result<String, Box<dyn Error>> {
        let mut visitor = self.visitor.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(v) = visitor.as_ref() {
            return Ok(v.clone());
        }

        let text = self
            .agent
            .get("https://www.youtube.com/sw.js_data")
            .call()?
            .body_mut()
            .read_to_string()?;
        let data: Value = serde_json::from_str(text.trim_start_matches(")]}'"))?;
        let found = find_visitor(&data)
            .ok_or("visitor data not found")?
            .to_owned();

        *visitor = Some(found.clone());
        Ok(found)
    }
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
