//! The links an import accepts: YouTube and Spotify, nothing else.

use anyhow::{Result, bail};

use super::spotify;

const HOSTS: [&str; 5] = ["www.youtube.com", "youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be"];

const REFUSED: &str = "paste an https link to a YouTube or Spotify song, album or playlist";

#[derive(Debug, PartialEq)]
pub enum Link {
    YouTube(String),
    Spotify { kind: &'static str, id: String },
}

/// Accepts one song, album or playlist. Channels and artists are refused, as they can be enormous.
pub fn check(url: &str) -> Result<Link> {
    let url = url.trim();
    if let Some(path) = url.strip_prefix("https://open.spotify.com/") {
        return spotify_link(path);
    }
    let parts = url.strip_prefix("https://").and_then(|rest| rest.split_once('/'));
    let allowed = parts.is_some_and(|(host, path)| {
        let page = path.split(['?', '#', '/']).next().unwrap_or("");
        HOSTS.contains(&host)
            && (matches!(page, "playlist" | "watch" | "shorts") || (host == "youtu.be" && is_id(page)))
    });
    if !allowed || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        bail!(REFUSED);
    }
    Ok(Link::YouTube(url.to_string()))
}

fn spotify_link(path: &str) -> Result<Link> {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let mut parts = path.trim_end_matches('/').split('/').peekable();
    // Shared links sometimes carry a language: /intl-de/track/...
    parts.next_if(|p| p.starts_with("intl-"));
    let kind = ["playlist", "album", "track"].into_iter().find(|k| parts.peek() == Some(k));
    parts.next();
    match (kind, parts.next(), parts.next()) {
        (Some(kind), Some(id), None) if spotify::is_id(id) => Ok(Link::Spotify { kind, id: id.into() }),
        _ => bail!(REFUSED),
    }
}

pub fn is_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A title made safe to use as one folder name.
pub fn folder_name(title: &str) -> String {
    let name: String = title.chars().map(|c| if c == '/' || c.is_control() { ' ' } else { c }).take(60).collect();
    name.trim_start_matches(|c: char| c == '.' || c.is_whitespace()).trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_youtube_videos_and_playlists() {
        for ok in [
            "https://www.youtube.com/playlist?list=PL123",
            "https://music.youtube.com/watch?v=mGpFFxNOiII&list=PL123",
            "https://youtu.be/mGpFFxNOiII?si=x",
        ] {
            assert!(check(ok).is_ok(), "{ok}");
        }
        for no in [
            "http://www.youtube.com/watch?v=a",
            "https://youtube.com.evil.test/watch?v=a",
            "https://user@www.youtube.com/watch?v=a",
            "https://www.youtube.com/@someone",
            "https://open.spotify.com/playlist/abc",
            "https://open.spotify.com/artist/6P5NO5hzJbuOqSdyPB7SJM",
            "https://open.spotify.com.evil.test/track/3zOYmiNOuyDL0ClxJcEJ0T",
            "--exec=rm",
            "https://www.youtube.com/watch?v=a b",
        ] {
            assert!(check(no).is_err(), "{no}");
        }
    }

    #[test]
    fn spotify_links_keep_only_kind_and_id() {
        for link in [
            "https://open.spotify.com/track/3zOYmiNOuyDL0ClxJcEJ0T?si=abc",
            "https://open.spotify.com/intl-de/track/3zOYmiNOuyDL0ClxJcEJ0T",
        ] {
            let expected = Link::Spotify { kind: "track", id: "3zOYmiNOuyDL0ClxJcEJ0T".into() };
            assert_eq!(check(link).unwrap(), expected, "{link}");
        }
    }

    #[test]
    fn folder_names_cannot_escape() {
        for hostile in ["../../etc", "/etc", ".hidden", "a/b"] {
            let name = folder_name(hostile);
            assert!(!name.contains('/') && !name.starts_with('.'), "{name}");
        }
        assert_eq!(folder_name("..."), "");
    }
}
