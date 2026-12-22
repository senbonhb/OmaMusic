//! Preferences and downloaded lyrics: what survives a restart besides the library.

use super::Library;

impl Library {
    /// Saved volume and bit-perfect choice.
    pub fn settings(&self) -> (f32, bool) {
        let db = self.0.db.lock().unwrap();
        let get = |key: &str| {
            db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get::<_, String>(0)).ok()
        };
        let volume = get("volume").and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite());
        (volume.map_or(1.0, |v| v.clamp(0.0, 1.0)), get("bit_perfect").is_some_and(|v| v == "true"))
    }

    pub fn save_settings(&self, volume: f32, bit_perfect: bool) {
        let db = self.0.db.lock().unwrap();
        for (key, value) in [("volume", volume.to_string()), ("bit_perfect", bit_perfect.to_string())] {
            if let Err(e) = db.execute("INSERT OR REPLACE INTO settings VALUES (?1, ?2)", [key, &value]) {
                eprintln!("cannot save {key}: {e}");
            }
        }
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        let db = self.0.db.lock().unwrap();
        db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).ok()
    }

    pub fn save_setting(&self, key: &str, value: &str) {
        let db = self.0.db.lock().unwrap();
        if let Err(e) = db.execute("INSERT OR REPLACE INTO settings VALUES (?1, ?2)", [key, value]) {
            eprintln!("cannot save {key}: {e}");
        }
    }
}

impl Library {
    /// A downloaded reply for `song`. "Not found" is asked again after a week.
    pub fn cached_lyrics(&self, song: &str) -> Option<String> {
        let db = self.0.db.lock().unwrap();
        let sql = "SELECT reply FROM lyrics WHERE song = ?1 AND (reply != 'null' OR saved > unixepoch() - 604800)";
        db.query_row(sql, [song], |r| r.get(0)).ok()
    }

    pub fn cache_lyrics(&self, song: &str, reply: &str) {
        let db = self.0.db.lock().unwrap();
        let sql = "INSERT OR REPLACE INTO lyrics (song, reply) VALUES (?1, ?2)";
        if let Err(e) = db.execute(sql, [song, reply]) {
            eprintln!("cannot save lyrics: {e}");
        }
    }
}
