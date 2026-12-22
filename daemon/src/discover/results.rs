//! Turns what users answer a search with into folders of FLAC files.

use std::collections::{BTreeMap, HashMap};

use omamusic_protocol::{Folder, RemoteFile};
use soulseek_rs::SearchResult;

const MAX_FOLDERS: usize = 60;
const MAX_FILES: usize = 100;

/// Where one listed file really is.
#[derive(Debug, Clone)]
pub struct Hit {
    pub user: String,
    pub path: String,
    pub size: u64,
    /// The folder it is saved under.
    pub folder: String,
}

/// Ids handed out for one search, so they hold while more answers arrive.
#[derive(Default)]
pub struct Hits {
    pub by_id: HashMap<u64, Hit>,
    ids: HashMap<(String, String), u64>,
}

/// A name from another computer, made safe to use as one folder or file.
pub fn safe_name(name: &str) -> String {
    let cleaned: String =
        name.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { ' ' } else { c }).take(60).collect();
    let cleaned = cleaned.trim_start_matches(|c: char| c == '.' || c.is_whitespace()).trim_end();
    if cleaned.is_empty() { "Unknown".into() } else { cleaned.into() }
}

/// Free users first, then higher resolution, then faster.
pub fn group(results: &[SearchResult], hits: &mut Hits, next_id: &mut u64) -> Vec<Folder> {
    let mut folders: BTreeMap<(&str, &str), Folder> = BTreeMap::new();
    for result in results {
        for file in &result.files {
            let (parent, name) = file.name.rsplit_once(['\\', '/']).unwrap_or(("", &file.name));
            if !name.to_lowercase().ends_with(".flac") || name.starts_with('.') {
                continue;
            }
            let title = safe_name(parent.rsplit(['\\', '/']).next().unwrap_or_default());
            let folder = folders.entry((&result.username, parent)).or_insert_with(|| Folder {
                user: result.username.clone(),
                name: title.clone(),
                free: result.slots > 0,
                speed: result.speed,
                files: Vec::new(),
            });
            if folder.files.len() == MAX_FILES || folder.files.iter().any(|f| f.name == name) {
                continue;
            }
            let id = *hits.ids.entry((result.username.clone(), file.name.clone())).or_insert_with(|| {
                *next_id += 1;
                *next_id
            });
            hits.by_id.insert(
                id,
                Hit { user: result.username.clone(), path: file.name.clone(), size: file.size, folder: title },
            );
            folder.files.push(RemoteFile {
                id,
                name: name.to_string(),
                size: file.size,
                seconds: file.attribs.get(&1).copied(),
                sample_rate: file.attribs.get(&4).copied(),
                bit_depth: file.attribs.get(&5).copied(),
            });
        }
    }
    let mut folders: Vec<Folder> = folders.into_values().collect();
    for folder in &mut folders {
        folder.files.sort_by(|a, b| a.name.cmp(&b.name));
    }
    let best = |f: &Folder| f.files.iter().map(|x| (x.bit_depth, x.sample_rate)).max();
    folders.sort_by_key(|f| std::cmp::Reverse((f.free, best(f), f.speed)));
    folders.truncate(MAX_FOLDERS);
    folders
}

#[cfg(test)]
mod tests {
    use soulseek_rs::File;

    use super::*;

    fn answer(user: &str, slots: u8, names: &[&str]) -> SearchResult {
        let files = names
            .iter()
            .map(|name| File { username: user.into(), name: (*name).into(), size: 9, attribs: HashMap::new() })
            .collect();
        SearchResult { token: 1, files, slots, speed: 1, username: user.into() }
    }

    #[test]
    fn only_flac_grouped_by_folder_free_users_first() {
        let results = [
            answer("busy", 0, &[r"m\Album\02.flac"]),
            answer("free", 1, &[r"m\Album\02.flac", r"m\Album\01.FLAC", r"m\Album\cover.jpg", r"m\Album\x.mp3"]),
        ];
        let (mut hits, mut next) = (Hits::default(), 0);
        let folders = group(&results, &mut hits, &mut next);
        assert_eq!(folders.iter().map(|f| f.user.as_str()).collect::<Vec<_>>(), ["free", "busy"]);
        assert_eq!(folders[0].name, "Album");
        assert_eq!(folders[0].files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["01.FLAC", "02.flac"]);
        // Ids do not move when the same answers are read again.
        assert_eq!(group(&results, &mut hits, &mut next), folders);
        assert_eq!(hits.by_id.len(), 3);
    }

    #[test]
    fn remote_names_cannot_escape() {
        for hostile in ["..", "../../etc", r"a\..\b", "/abs", ""] {
            let name = safe_name(hostile);
            assert!(!name.contains(['/', '\\']) && !name.starts_with('.') && !name.is_empty(), "{name}");
        }
    }
}
