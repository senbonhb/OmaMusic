//! Track lists from Spotify's public embed page. Only names and lengths are read;
//! no account is used and no audio comes from Spotify.

use anyhow::{Context, Result, bail};
use serde_json::Value;

use super::process;

/// The embed page lists no more than this.
pub const LIMIT: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub duration_ms: u64,
}

#[derive(Debug)]
pub struct Listing {
    pub title: String,
    /// A single song gets no playlist.
    pub is_single: bool,
    pub tracks: Vec<Track>,
}

pub fn is_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `kind` is `playlist`, `album` or `track`, and `id` has passed `is_id`.
pub fn list(kind: &str, id: &str) -> Result<Listing> {
    let url = format!("https://open.spotify.com/embed/{kind}/{id}");
    let out = process::run(
        "curl",
        "OMAMUSIC_CURL",
        &["-sSfL", "--proto", "=https", "--max-time", "30", "--max-filesize", "5000000", "-A", "Mozilla/5.0", &url],
    )?;
    if !out.status.success() {
        bail!("could not reach Spotify");
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

fn parse(page: &str) -> Result<Listing> {
    let changed = "Spotify's page has changed; importing from it needs an update";
    let data = page
        .split_once(r#"<script id="__NEXT_DATA__""#)
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .context(changed)?
        .0;
    let data: Value = serde_json::from_str(data).context(changed)?;
    let entity = &data["props"]["pageProps"]["state"]["data"]["entity"];
    if entity.is_null() {
        bail!("Spotify has no public playlist, album or song at that link");
    }
    let title = entity["name"].as_str().context(changed)?.to_string();
    let is_single = entity["type"] == "track";

    let track = |v: &Value| {
        let id = v["uri"].as_str()?.strip_prefix("spotify:track:").filter(|id| is_id(id))?;
        let artists = match v["artists"].as_array() {
            Some(all) => all.iter().filter_map(|a| a["name"].as_str().map(String::from)).collect(),
            // In lists they arrive as one string, separated by a comma and a no-break space.
            None => v["subtitle"].as_str()?.split(",\u{a0}").map(String::from).collect(),
        };
        Some(Track {
            id: id.to_string(),
            title: v["title"].as_str().or_else(|| v["name"].as_str())?.to_string(),
            artists,
            duration_ms: v["duration"].as_u64()?,
        })
    };
    let tracks: Vec<Track> = if is_single {
        track(entity).into_iter().collect()
    } else {
        entity["trackList"].as_array().context(changed)?.iter().filter_map(track).collect()
    };
    if tracks.is_empty() {
        bail!("no songs found at that link");
    }
    Ok(Listing { title, is_single, tracks })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(entity: &str) -> String {
        format!(
            r#"<html><script id="__NEXT_DATA__" type="application/json">{{"props":{{"pageProps":{{"state":{{"data":{{"entity":{entity}}}}}}}}}}}</script></html>"#
        )
    }

    #[test]
    fn reads_lists_and_single_songs() {
        let list = parse(&page(
            r#"{"type":"playlist","name":"Mix","trackList":[{"uri":"spotify:track:aaaaaaaaaaaaaaaaaaaaaa","title":"Song","subtitle":"Tyler, The Creator,\u00a0Guest","duration":198840}]}"#,
        ))
        .unwrap();
        assert_eq!((list.title.as_str(), list.is_single), ("Mix", false));
        assert_eq!(list.tracks[0].artists, ["Tyler, The Creator", "Guest"]);

        let one = parse(&page(
            r#"{"type":"track","name":"Song","title":"Song","uri":"spotify:track:aaaaaaaaaaaaaaaaaaaaaa","duration":1000,"artists":[{"name":"A"}]}"#,
        ))
        .unwrap();
        assert!(one.is_single);
        assert_eq!(one.tracks[0].artists, ["A"]);
    }

    #[test]
    fn explains_missing_and_changed_pages() {
        assert!(parse(&page("null")).unwrap_err().to_string().contains("no public"));
        assert!(parse("<html></html>").unwrap_err().to_string().contains("changed"));
    }
}
