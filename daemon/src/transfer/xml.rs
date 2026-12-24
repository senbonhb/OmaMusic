//! The library files of iTunes (or Apple Music) and Rhythmbox.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use roxmltree::{Document, Node, ParsingOptions};

use super::{Found, Song, location, text};

pub(super) fn read(path: &Path) -> Result<Found> {
    let content = text(path)?;
    let document = parse(&content)?;
    match document.root_element().tag_name().name() {
        "plist" => Ok(itunes(document.root_element(), path)),
        // Rhythmbox keeps songs and playlists apart; either file brings both.
        "rhythmdb" | "rhythmdb-playlists" => {
            let folder = path.parent().unwrap_or(Path::new("/"));
            let beside = |name: &str| text(&folder.join(name)).ok();
            let rhythmdb = document.root_element().has_tag_name("rhythmdb");
            let songs = if rhythmdb { Some(content.clone()) } else { beside("rhythmdb.xml") };
            let lists = if rhythmdb { beside("playlists.xml") } else { Some(content.clone()) };
            rhythmbox(songs.as_deref(), lists.as_deref(), folder)
        }
        _ => bail!("not an iTunes or Rhythmbox library"),
    }
}

fn parse(content: &str) -> Result<Document<'_>> {
    // iTunes declares its document type; nothing outside the file is ever fetched.
    let options = ParsingOptions { allow_dtd: true, ..ParsingOptions::default() };
    Document::parse_with_options(content, options).context("the file is damaged")
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &'static str) -> Option<&'a str> {
    node.children().find(|child| child.has_tag_name(name))?.text()
}

/// The pairs of a property list's `<dict>`: each `<key>` with the element after it.
fn pairs<'a, 'i>(dict: Node<'a, 'i>) -> HashMap<&'a str, Node<'a, 'i>> {
    let mut elements = dict.children().filter(Node::is_element);
    let mut pairs = HashMap::new();
    while let (Some(key), Some(value)) = (elements.next(), elements.next()) {
        if let Some(key) = key.text() {
            pairs.insert(key, value);
        }
    }
    pairs
}

fn itunes(plist: Node, path: &Path) -> Found {
    let folder = path.parent().unwrap_or(Path::new("/"));
    let mut found = Found::default();
    let Some(root) = plist.children().find(|node| node.has_tag_name("dict")) else { return found };
    let root = pairs(root);
    let mut places = HashMap::new();
    for (id, dict) in root.get("Tracks").map(|tracks| pairs(*tracks)).unwrap_or_default() {
        let song = pairs(dict);
        let value = |key: &str| song.get(key).and_then(|node| node.text());
        // A computed rating was guessed from the album's, not given by anyone.
        let rating = value("Rating").filter(|_| !song.contains_key("Rating Computed"));
        places.insert(id.to_string(), found.songs.len());
        found.songs.push(Song {
            path: value("Location").and_then(|at| location(at, folder)),
            title: value("Name").map(String::from),
            artist: value("Artist").map(String::from),
            stars: rating.and_then(|r| r.parse::<u8>().ok()).map(|r| r / 20).filter(|s| (1..=5).contains(s)),
            plays: value("Play Count").and_then(|n| n.parse().ok()).unwrap_or(0),
        });
    }
    let lists = root.get("Playlists").into_iter().flat_map(|array| array.children().filter(Node::is_element));
    for list in lists {
        let list = pairs(list);
        // The whole library, the built-in lists and folders of lists are not playlists.
        if ["Master", "Distinguished Kind", "Folder"].iter().any(|key| list.contains_key(key)) {
            continue;
        }
        let name = list.get("Name").and_then(|node| node.text()).unwrap_or("Imported");
        let items = list.get("Playlist Items").into_iter().flat_map(|array| array.children().filter(Node::is_element));
        let songs = items.filter_map(|item| places.get(pairs(item).get("Track ID")?.text()?).copied()).collect();
        found.playlists.push((name.to_string(), songs));
    }
    found
}

fn rhythmbox(songs: Option<&str>, lists: Option<&str>, folder: &Path) -> Result<Found> {
    let mut found = Found::default();
    let mut places = HashMap::new();
    if let Some(content) = songs {
        let document = parse(content)?;
        let entries = document.root_element().children().filter(|entry| entry.attribute("type") == Some("song"));
        for entry in entries {
            let Some(at) = child(entry, "location") else { continue };
            places.insert(at.to_string(), found.songs.len());
            found.songs.push(Song {
                path: location(at, folder),
                title: child(entry, "title").map(String::from),
                artist: child(entry, "artist").map(String::from),
                stars: child(entry, "rating").and_then(|r| r.parse().ok()).filter(|s| (1..=5).contains(s)),
                plays: child(entry, "play-count").and_then(|n| n.parse().ok()).unwrap_or(0),
            });
        }
    }
    if let Some(content) = lists {
        let document = parse(content)?;
        // Automatic playlists hold a query, not songs.
        let lists = document.root_element().children().filter(|list| list.attribute("type") == Some("static"));
        for list in lists {
            let mut entries = Vec::new();
            for at in list.children().filter(|c| c.has_tag_name("location")).filter_map(|c| c.text()) {
                let place = *places.entry(at.to_string()).or_insert_with(|| {
                    found.songs.push(Song { path: location(at, folder), ..Song::default() });
                    found.songs.len() - 1
                });
                entries.push(place);
            }
            found.playlists.push((list.attribute("name").unwrap_or("Imported").to_string(), entries));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_itunes_library() {
        let xml = r#"<?xml version="1.0"?>
<!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
 <key>Tracks</key><dict>
  <key>7</key><dict><key>Track ID</key><integer>7</integer><key>Name</key><string>One &amp; Two</string>
   <key>Artist</key><string>Band</string><key>Rating</key><integer>80</integer><key>Play Count</key><integer>3</integer>
   <key>Location</key><string>file:///m/a%20b.mp3</string></dict>
 </dict>
 <key>Playlists</key><array>
  <dict><key>Name</key><string>Library</string><key>Master</key><true/></dict>
  <dict><key>Name</key><string>Mine</string><key>Playlist Items</key><array>
   <dict><key>Track ID</key><integer>7</integer></dict></array></dict>
 </array>
</dict></plist>"#;
        let document = parse(xml).unwrap();
        let found = itunes(document.root_element(), Path::new("/x/Library.xml"));
        let song = Song {
            path: Some("/m/a b.mp3".into()),
            title: Some("One & Two".into()),
            artist: Some("Band".into()),
            stars: Some(4),
            plays: 3,
        };
        assert_eq!(found, Found { songs: vec![song], playlists: vec![("Mine".into(), vec![0])] });
    }

    #[test]
    fn reads_rhythmbox_songs_and_playlists() {
        let songs = r#"<rhythmdb version="2.0"><entry type="song"><title>One</title><artist>Band</artist>
            <location>file:///m/a.flac</location><rating>5</rating><play-count>2</play-count></entry>
            <entry type="iradio"><location>http://x</location></entry></rhythmdb>"#;
        let lists = r#"<rhythmdb-playlists><playlist name="Mine" type="static">
            <location>file:///m/a.flac</location><location>file:///m/gone.flac</location></playlist>
            <playlist name="Recently Added" type="automatic"/></rhythmdb-playlists>"#;
        let found = rhythmbox(Some(songs), Some(lists), Path::new("/x")).unwrap();
        assert_eq!(found.playlists, [("Mine".to_string(), vec![0, 1])]);
        assert_eq!((found.songs.len(), found.songs[0].stars, found.songs[0].plays), (2, Some(5), 2));
    }
}
