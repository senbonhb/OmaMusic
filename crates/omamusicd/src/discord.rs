//! Discord Rich Presence: "Listening to OmaMusic" while a song plays.
//!
//! Talks to the desktop client's local socket. Its calls can block, so they stay
//! on their own thread, away from the audio engine.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use discord_rich_presence::activity::{Activity, ActivityType, Assets, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use omamusic_protocol::{PlaybackState, PlayerState};

use crate::engine::{Handle, Request};

const APPLICATION_ID: &str = "1584165160422219808";
/// Name of the picture uploaded under the application's Art Assets.
const LOGO: &str = "logo";

/// Discord drops updates that come too fast.
const MIN_GAP: Duration = Duration::from_secs(4);
/// Resending now and then is how a restarted Discord gets noticed.
const REFRESH: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq)]
struct Presence {
    title: String,
    artist: String,
    album: String,
    /// Unix milliseconds at which the song would have started, and will end.
    start: i64,
    end: Option<i64>,
}

impl Presence {
    /// `None` when there is nothing to show: paused or stopped.
    fn of(state: &PlayerState, now: i64) -> Option<Self> {
        let track = state.track.as_ref().filter(|_| state.state == PlaybackState::Playing)?;
        let start = now - state.position_ms as i64;
        Some(Presence {
            title: fit(&track.title),
            artist: fit(track.artist.as_deref().unwrap_or("Unknown artist")),
            album: fit(track.album.as_deref().unwrap_or("OmaMusic")),
            start,
            end: track.duration_ms.map(|d| start + d as i64),
        })
    }

    /// Whether Discord already shows this. The clock jitters; a seek does not.
    fn matches(&self, other: &Self) -> bool {
        (&self.title, &self.artist, &self.album) == (&other.title, &other.artist, &other.album)
            && self.start.abs_diff(other.start) < 2000
    }

    fn activity(&self) -> Activity<'_> {
        let mut time = Timestamps::new().start(self.start);
        if let Some(end) = self.end {
            time = time.end(end);
        }
        Activity::new()
            .activity_type(ActivityType::Listening)
            .details(self.title.as_str())
            .state(self.artist.as_str())
            .assets(Assets::new().large_image(LOGO).large_text(self.album.as_str()))
            .timestamps(time)
    }
}

/// Discord rejects text shorter than 2 or longer than 128 characters.
fn fit(text: &str) -> String {
    let mut text: String = text.chars().take(128).collect();
    while text.chars().count() < 2 {
        text.push(' ');
    }
    text
}

pub fn start(engine: Handle, enabled: Arc<AtomicBool>) {
    std::thread::spawn(move || run(engine, enabled));
}

fn run(engine: Handle, enabled: Arc<AtomicBool>) {
    let mut client: Option<DiscordIpcClient> = None;
    // What Discord was last told, and when.
    let mut shown: Option<(Presence, Instant)> = None;
    let mut sent_at: Option<Instant> = None;
    let mut failed_at: Option<Instant> = None;

    while let Ok(state) = engine.call(Request::Status) {
        std::thread::sleep(Duration::from_millis(500));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let wanted = Presence::of(&state, now).filter(|_| enabled.load(Relaxed));
        let current = match (&wanted, &shown) {
            (None, None) => true,
            (Some(new), Some((old, at))) => new.matches(old) && at.elapsed() < REFRESH,
            _ => false,
        };
        // Clearing is never held back: a paused song must not keep counting.
        if current
            || (wanted.is_some() && sent_at.is_some_and(|t| t.elapsed() < MIN_GAP))
            || failed_at.is_some_and(|t| t.elapsed() < RETRY)
        {
            continue;
        }
        match send(&mut client, wanted.as_ref()) {
            Ok(()) => {
                sent_at = Some(Instant::now());
                shown = wanted.map(|p| (p, Instant::now()));
                failed_at = None;
            }
            // Discord is closed or restarting; dropping the socket clears the activity.
            Err(_) => {
                client = None;
                shown = None;
                failed_at = Some(Instant::now());
            }
        }
    }
}

fn send(
    client: &mut Option<DiscordIpcClient>,
    presence: Option<&Presence>,
) -> Result<(), discord_rich_presence::error::Error> {
    let client = match client {
        Some(client) => client,
        None => {
            let mut fresh = DiscordIpcClient::new(APPLICATION_ID);
            fresh.connect()?;
            client.insert(fresh)
        }
    };
    match presence {
        Some(presence) => client.set_activity(presence.activity())?,
        None => client.clear_activity()?,
    }
    // Read the answer, so replies do not pile up in the socket.
    let (_, reply) = client.recv()?;
    if reply["evt"] == "ERROR" {
        eprintln!("Discord refused the activity: {}", reply["data"]["message"]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fits_discords_limits() {
        assert_eq!(fit("A"), "A ");
        assert_eq!(fit(&"é".repeat(200)).chars().count(), 128);
    }
}
