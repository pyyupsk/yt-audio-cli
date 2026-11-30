use std::error::Error;

use serde_json::{Value, json};

use super::client::Client;

impl Client {
    /// Video IDs of a playlist, 20 per request.
    pub fn playlist(&self, id: &str) -> Result<Vec<String>, Box<dyn Error>> {
        let mut body = json!({"browseId": format!("VL{id}")});
        let mut ids = Vec::new();
        loop {
            let page = self.innertube("browse", body).map_err(|e| {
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
            body = json!({"continuation": token});
        }

        if ids.is_empty() {
            return Err("playlist is empty, private or does not exist".into());
        }
        Ok(ids)
    }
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
}
