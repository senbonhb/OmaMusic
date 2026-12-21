//! Preferences that survive a restart.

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
