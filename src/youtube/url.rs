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

/// A Mix (`list=RD...`) is made per viewer, so it cannot be listed.
pub fn is_mix(list: &str) -> bool {
    list.starts_with("RD")
}

pub fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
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
    fn watch_url_round_trips() {
        assert_eq!(video_id(&watch_url("E-TVrIwwmpc")), Some("E-TVrIwwmpc"));
    }
}
