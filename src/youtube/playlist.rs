use std::error::Error;

use serde_json::json;
use ureq::Agent;

use super::client::{context, find_all, innertube, visitor_data};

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
