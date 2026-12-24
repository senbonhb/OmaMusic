//! Needs `ffmpeg` to generate media. Audio goes to the silent sink.
// Uses shell scripts and file modes to stand in for the helper programs.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use omamusic_protocol::{Command, PlaybackState, PlayerState, QualityTag, Repeat, Response};
use omamusicd::audio::decode::Source;
use omamusicd::audio::probe::probe;

const SECS: u64 = 3;

fn media() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("media");
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/make-test-media.sh");
        let status = Process::new(script).arg(&dir).arg(SECS.to_string()).status().unwrap();
        assert!(status.success(), "media generation failed");
        dir
    })
}

fn file(name: &str) -> PathBuf {
    media().join(name)
}

fn decode_all(source: &mut Source) -> Vec<i32> {
    let mut all = Vec::new();
    while let Some(chunk) = source.next_chunk().unwrap() {
        all.extend_from_slice(chunk);
    }
    all
}

fn ffmpeg_pcm(path: &Path) -> Vec<i32> {
    let out = Process::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-vn", "-f", "s32le", "-"])
        .output()
        .unwrap();
    assert!(out.status.success());
    out.stdout.as_chunks::<4>().0.iter().map(|&b| i32::from_le_bytes(b)).collect()
}

#[test]
fn probe_reports_quality_and_video() {
    use QualityTag::{Compressed, Lossless};
    let cases = [
        ("cd.flac", "flac", Lossless, false, 44_100, Some(16)),
        ("hires.flac", "flac", Lossless, false, 96_000, Some(24)),
        ("lossy.mp3", "mp3", Compressed, false, 44_100, None),
        ("video-aac.mp4", "aac", Compressed, true, 48_000, None),
        ("audio-alac.mp4", "alac", Lossless, false, 44_100, Some(16)),
        ("hires.wav", "pcm_s24le", Lossless, false, 96_000, Some(24)),
        ("cd.aiff", "pcm_s16be", Lossless, false, 44_100, Some(16)),
        ("vorbis.ogg", "vorbis", Compressed, false, 44_100, None),
        ("opus.opus", "opus", Compressed, false, 48_000, None),
    ];
    for (name, codec, tag, video, rate, depth) in cases {
        let t = probe(&file(name)).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!(
            (t.codec.as_str(), t.quality_tag, t.has_video, t.sample_rate, t.bit_depth),
            (codec, tag, video, rate, depth),
            "{name}"
        );
        let ms = t.duration_ms.expect(name);
        assert!(ms.abs_diff(SECS * 1000) < 150, "{name}: {ms} ms");
    }
}

#[test]
fn rejects_unplayable_files() {
    // Right content, disallowed extension.
    let wav = file("renamed.wma");
    std::fs::copy(file("cd.flac"), &wav).unwrap();
    assert!(probe(&wav).is_err());

    let junk = file("junk.mp3");
    std::fs::write(&junk, b"not audio at all").unwrap();
    assert!(probe(&junk).is_err());

    assert!(probe(&file("missing.flac")).is_err());
}

#[test]
fn video_without_sound_plays_as_silence() {
    let path = file("video-only.mp4");
    let t = probe(&path).unwrap();
    assert!(t.has_video);
    assert_eq!(t.codec, "no audio");
    assert!(t.duration_ms.unwrap().abs_diff(SECS * 1000) < 150);

    let mut source = Source::open(&path).unwrap();
    let all = decode_all(&mut source);
    assert!(all.iter().all(|&s| s == 0));
    assert_eq!(all.len() as u64, t.duration_ms.unwrap() * 48 * 2);
    source.seek(1000).unwrap();
    assert_eq!(decode_all(&mut source).len(), all.len() - 48_000 * 2);
}

#[test]
fn tag_follows_codec_not_extension() {
    let path = file("actually-flac.mp3");
    std::fs::copy(file("cd.flac"), &path).unwrap();
    assert_eq!(probe(&path).unwrap().quality_tag, QualityTag::Lossless);
}

#[test]
fn lossless_decode_is_bit_exact() {
    for name in ["cd.flac", "hires.flac", "audio-alac.mp4", "hires.wav", "cd.aiff"] {
        let ours = decode_all(&mut Source::open(&file(name)).unwrap());
        let reference = ffmpeg_pcm(&file(name));
        assert_eq!(ours.len(), reference.len(), "{name}");
        assert!(ours == reference, "{name}: samples differ");
    }
}

#[test]
fn seek_is_sample_accurate() {
    let names = ["cd.flac", "hires.flac", "audio-alac.mp4", "lossy.mp3", "video-aac.mp4"];
    for name in names.into_iter().chain(["hires.wav", "cd.aiff", "vorbis.ogg", "opus.opus"]) {
        let mut source = Source::open(&file(name)).unwrap();
        let full = decode_all(&mut Source::open(&file(name)).unwrap());
        let (rate, channels) = (u64::from(source.sample_rate()), u64::from(source.channels()));
        for ms in [1500, 250, 0] {
            source.seek(ms).unwrap();
            let rest = decode_all(&mut source);
            let expected = full.len() as u64 - ms * rate / 1000 * channels;
            // Within one millisecond.
            assert!(
                (rest.len() as u64).abs_diff(expected) <= rate / 1000 * channels,
                "{name} at {ms} ms: {} samples, expected {expected}",
                rest.len()
            );
            source.seek(0).unwrap();
        }
        source.seek(60_000).unwrap();
        assert!(decode_all(&mut source).len() < full.len() / 10, "{name}: seek past end");
    }
}

struct Daemon {
    child: Child,
    socket: PathBuf,
}

impl Daemon {
    fn start(name: &str) -> Self {
        let socket = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.sock"));
        // A fresh, empty library for every run.
        let _ = std::fs::remove_dir_all(socket.with_extension("home"));
        let _ = std::fs::remove_dir_all(socket.with_extension("music"));
        std::fs::create_dir_all(socket.with_extension("music")).unwrap();
        let child = Self::spawn(&socket);
        let daemon = Daemon { child, socket };
        daemon.wait(|| UnixStream::connect(&daemon.socket).is_ok(), "socket");
        daemon
    }

    /// Same home, new process.
    fn restart(mut self) -> Self {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.child = Self::spawn(&self.socket);
        self.wait(|| UnixStream::connect(&self.socket).is_ok(), "restart");
        self
    }

    fn spawn(socket: &Path) -> Child {
        Process::new(env!("CARGO_BIN_EXE_omamusicd"))
            .env("OMAMUSIC_YTDLP", socket.with_extension("ytdlp"))
            .env("OMAMUSIC_CURL", socket.with_extension("curl"))
            .env("OMAMUSIC_SOCK", socket)
            .env("OMAMUSIC_OUTPUT", "null")
            .env("OMAMUSIC_NO_DESKTOP", "1")
            .env("OMAMUSIC_HOME", socket.with_extension("home"))
            .env("OMAMUSIC_MUSIC_DIR", socket.with_extension("music"))
            .spawn()
            .unwrap()
    }

    fn wait(&self, mut done: impl FnMut() -> bool, what: &str) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(15), "timed out: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn send_line(&self, line: &str) -> Response {
        let mut stream = UnixStream::connect(&self.socket).unwrap();
        writeln!(stream, "{line}").unwrap();
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap()
    }

    fn send(&self, command: Command) -> Response {
        self.send_line(&serde_json::to_string(&command).unwrap())
    }

    fn state(&self, command: Command) -> PlayerState {
        self.send(command).state.unwrap()
    }

    fn until(&self, what: &str, check: impl Fn(&PlayerState) -> bool) -> PlayerState {
        let mut state = PlayerState::default();
        self.wait(
            || {
                state = self.state(Command::Status);
                check(&state)
            },
            what,
        );
        state
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn paths(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| file(n).to_string_lossy().into_owned()).collect()
}

#[test]
fn transport_controls() {
    use PlaybackState::{Paused, Playing, Stopped};
    let daemon = Daemon::start("transport");

    let reply = daemon.send(Command::Play { paths: paths(&["video-aac.mp4", "missing.flac", "cd.flac"]) });
    assert!(reply.ok);
    assert!(reply.message.unwrap().contains("missing.flac"));
    let state = reply.state.unwrap();
    assert_eq!((state.state, state.queue.len()), (Playing, 2));
    assert!(state.track.unwrap().has_video);
    daemon.until("position advances", |s| s.position_ms > 100);

    let paused = daemon.state(Command::Pause);
    assert_eq!(paused.state, Paused);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(daemon.state(Command::Status).position_ms, paused.position_ms);

    let sought = daemon.state(Command::Seek { position_ms: 2000 });
    assert_eq!((sought.state, sought.position_ms), (Paused, 2000));

    let next = daemon.state(Command::Next);
    assert_eq!((next.state, next.queue_index, next.position_ms), (Paused, Some(1), 0));
    assert_eq!(next.track.unwrap().quality_tag, QualityTag::Lossless);

    assert_eq!(daemon.state(Command::Prev).queue_index, Some(0));
    assert_eq!(daemon.state(Command::Toggle).state, Playing);
    assert_eq!(daemon.state(Command::SetVolume { volume: 7.0 }).volume, 1.0);
    assert!(daemon.state(Command::SetBitPerfect { enabled: true }).bit_perfect);
    assert_eq!(daemon.state(Command::Stop).state, Stopped);

    assert!(!daemon.send_line("{nonsense").ok);
    assert!(daemon.send(Command::Rescan).ok);
    let bad = daemon.send(Command::Play { paths: paths(&["missing.flac"]) });
    assert!(!bad.ok);
    assert_eq!(daemon.state(Command::Status).queue.len(), 2, "queue survives a bad play");
}

/// Same-format tracks chain in one stream; a format change rebuilds it.
#[test]
fn queue_plays_through() {
    let daemon = Daemon::start("queue");
    daemon.send(Command::Play { paths: paths(&["cd.flac"]) });
    let state = daemon.state(Command::Enqueue { paths: paths(&["audio-alac.mp4", "hires.flac"]) });
    assert_eq!(state.queue.len(), 3);

    let second = daemon.until("second track", |s| s.queue_index == Some(1));
    assert!(second.position_ms < 500, "{}", second.position_ms);
    assert_eq!(second.track.unwrap().codec, "alac");

    let third = daemon.until("third track", |s| s.queue_index == Some(2));
    assert_eq!(third.track.unwrap().sample_rate, 96_000);

    let end = daemon.until("end of queue", |s| s.state == PlaybackState::Stopped);
    assert_eq!((end.queue_index, end.error), (Some(0), None));
}

#[test]
fn single_instance_and_subscribe() {
    let daemon = Daemon::start("single");
    assert!(!Daemon::spawn(&daemon.socket).wait().unwrap().success());

    let mut stream = UnixStream::connect(&daemon.socket).unwrap();
    writeln!(stream, r#"{{"cmd":"subscribe"}}"#).unwrap();
    let mut lines = BufReader::new(stream).lines();
    let mut next = || -> Response { serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap() };
    assert_eq!(next().state.unwrap().state, PlaybackState::Stopped);
    daemon.send(Command::Play { paths: paths(&["lossy.mp3"]) });
    let update = next().state.unwrap();
    assert_eq!(update.track.unwrap().quality_tag, QualityTag::Compressed);
}

#[test]
fn library_indexes_watches_and_keeps_playlists() {
    let daemon = Daemon::start("library");
    let music = daemon.socket.with_extension("music");
    let library = || daemon.send(Command::Library).library.unwrap();

    // The watcher picks up new files, including nested and tagged ones.
    std::fs::create_dir(music.join("album")).unwrap();
    let tagged = music.join("album/song.flac");
    // The picture is made first: limiting it to one frame in the same run cuts the audio short.
    let picture = daemon.socket.with_extension("png");
    let status = Process::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=red:s=64x64"])
        .args(["-frames:v", "1"])
        .arg(&picture)
        .status()
        .unwrap();
    assert!(status.success());
    let status = Process::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-i"])
        .arg(file("cd.flac"))
        .arg("-i")
        .arg(&picture)
        .args(["-map", "0:a", "-map", "1:v", "-c:v", "copy", "-disposition:v", "attached_pic"])
        .args(["-metadata", "title=Song", "-metadata", "artist=Artist"])
        .args(["-metadata", "album=Album", "-metadata", "track=3", "-metadata", "date=1982"])
        .arg(&tagged)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::copy(file("video-aac.mp4"), music.join("clip.mp4")).unwrap();
    // Same album, no picture of its own.
    let bare = music.join("album/bare.flac");
    let status = Process::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-i"])
        .arg(file("cd.flac"))
        .args(["-metadata", "title=Bare", "-metadata", "artist=Artist", "-metadata", "album=Album"])
        .arg(&bare)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::copy(file("cd.flac"), music.join("ignored.wma")).unwrap();
    daemon.wait(|| library().tracks.len() == 3, "watcher");

    let tracks = library().tracks;
    let song = tracks.iter().find(|t| t.title == "Song").unwrap();
    assert!(song.duration_ms.unwrap().abs_diff(SECS * 1000) < 100, "all the audio is there");
    assert_eq!(
        (song.artist.as_deref(), song.album.as_deref(), song.track_no, song.year),
        (Some("Artist"), Some("Album"), Some(3), Some(1982))
    );
    assert!(Path::new(song.art_path.as_ref().unwrap()).is_file());
    assert!(!song.has_video);
    let borrowed = tracks.iter().find(|t| t.title == "Bare").unwrap();
    assert_eq!(borrowed.art_path, song.art_path, "album art is shared");
    let clip = tracks.iter().find(|t| t.has_video).unwrap();
    assert!(clip.art_path.is_some(), "poster frame");

    assert!(daemon.send(Command::CreatePlaylist { name: "Mix".into() }).ok);
    assert!(!daemon.send(Command::CreatePlaylist { name: "Mix".into() }).ok);
    let id = library().playlists[0].id;
    let order = vec![clip.id, song.id, clip.id];
    assert!(daemon.send(Command::SetPlaylist { id, track_ids: order.clone() }).ok);
    assert_eq!(library().playlists[0].track_ids, order);

    let state = daemon.state(Command::PlayTracks { ids: order, start: 1 });
    assert_eq!((state.queue.len(), state.queue_index), (3, Some(1)));
    assert_eq!(state.track.unwrap().title, "Song");
    let jumped = daemon.state(Command::Jump { index: 0 });
    assert!(jumped.track.unwrap().video_url.unwrap().starts_with("http://127.0.0.1:"));
    let removed = daemon.state(Command::Remove { index: 0 });
    assert_eq!((removed.queue.len(), removed.track.unwrap().title.as_str()), (2, "Song"));

    std::fs::remove_file(&tagged).unwrap();
    daemon.wait(|| library().tracks.len() == 2, "removal");
    assert_eq!(library().playlists[0].track_ids.len(), 2);

    let folder = library().folders[0].clone();
    assert!(daemon.send(Command::RemoveFolder { path: folder }).ok);
    daemon.wait(|| library().tracks.is_empty(), "folder removal");
}

/// No Xing header: symphonia only guesses the length, and must not cut by it.
#[test]
fn headerless_vbr_mp3_plays_to_the_end() {
    let path = file("vbr-noxing.mp3");
    let status = Process::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=440:sample_rate=44100:duration={SECS}"))
        .args(["-ac", "2", "-q:a", "2", "-write_xing", "0"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());

    let mut source = Source::open(&path).unwrap();
    let (rate, channels) = (u64::from(source.sample_rate()), u64::from(source.channels()));
    let decoded = decode_all(&mut source).len() as u64 * 1000 / channels / rate;
    assert!((SECS * 1000..SECS * 1000 + 120).contains(&decoded), "decoded {decoded} ms");
    let reported = source.track().duration_ms.unwrap();
    assert!(reported.abs_diff(decoded) < 30, "reported {reported} ms, decoded {decoded} ms");
    source.seek(2000).unwrap();
    let rest = decode_all(&mut source).len() as u64 * 1000 / channels / rate;
    assert!(rest.abs_diff(decoded - 2000) < 60, "after seek {rest} ms");
}

#[test]
fn queue_edits_covers_and_settings() {
    let daemon = Daemon::start("edits");
    let music = daemon.socket.with_extension("music");
    let library = || daemon.send(Command::Library).library.unwrap();
    for name in ["a.flac", "b.flac", "c.flac"] {
        std::fs::copy(file("cd.flac"), music.join(name)).unwrap();
    }
    daemon.wait(|| library().tracks.len() == 3, "indexed");

    // Removing an entry that is not playing leaves playback alone.
    let ids: Vec<u64> = library().tracks.iter().map(|t| t.id).collect();
    daemon.send(Command::PlayTracks { ids, start: 1 });
    daemon.until("playing", |s| s.position_ms > 300);
    let after = daemon.state(Command::Remove { index: 0 });
    assert_eq!((after.queue.len(), after.queue_index), (2, Some(0)));
    assert!(after.position_ms >= 300, "restarted: {}", after.position_ms);
    let after = daemon.state(Command::Remove { index: 1 });
    assert!(after.position_ms >= 300, "restarted: {}", after.position_ms);
    daemon.state(Command::Stop);

    // Deleted files leave the queue.
    daemon.send(Command::Play { paths: vec![music.join("c.flac").to_string_lossy().into()] });
    daemon.send(Command::Enqueue { paths: vec![music.join("a.flac").to_string_lossy().into()] });
    std::fs::remove_file(music.join("a.flac")).unwrap();
    daemon.until("pruned", |s| s.queue.len() == 1);

    // A cover dropped in later is picked up.
    assert!(library().tracks[0].art_path.is_none());
    let status = Process::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "color=blue:s=32x32"])
        .args(["-frames:v", "1"])
        .arg(music.join("cover.jpg"))
        .status()
        .unwrap();
    assert!(status.success());
    daemon.wait(|| library().tracks.iter().all(|t| t.art_path.is_some()), "late cover");

    // Volume and bit-perfect survive a restart.
    daemon.send(Command::SetVolume { volume: 0.25 });
    daemon.send(Command::SetBitPerfect { enabled: true });
    let daemon = daemon.restart();
    let state = daemon.state(Command::Status);
    assert_eq!((state.volume, state.bit_perfect), (0.25, true));
}

/// The queued files' names, without the folder and extension.
fn titles(state: &PlayerState) -> Vec<String> {
    state.queue.iter().map(|t| Path::new(&t.path).file_stem().unwrap().to_string_lossy().into_owned()).collect()
}

/// A daemon with copies of one song in its library, named as given, and their ids.
fn with_songs(name: &str, songs: &[&str]) -> (Daemon, Vec<u64>) {
    let daemon = Daemon::start(name);
    let music = daemon.socket.with_extension("music");
    for song in songs {
        std::fs::copy(file("cd.flac"), music.join(format!("{song}.flac"))).unwrap();
    }
    let library = || daemon.send(Command::Library).library.unwrap();
    daemon.wait(|| library().tracks.len() == songs.len(), "indexed");
    let ids = library().tracks.iter().map(|t| t.id).collect();
    (daemon, ids)
}

#[test]
fn repeat_wraps_the_queue_or_replays_the_song() {
    use PlaybackState::{Playing, Stopped};
    let daemon = Daemon::start("repeat");
    daemon.send(Command::Play { paths: paths(&["cd.flac", "audio-alac.mp4"]) });

    let state = daemon.state(Command::SetRepeat { repeat: Repeat::All });
    assert_eq!(state.repeat, Repeat::All);
    assert_eq!(daemon.state(Command::Prev).queue_index, Some(1), "back from the first goes to the last");
    assert_eq!(daemon.state(Command::Next).queue_index, Some(0), "on from the last goes to the first");
    daemon.until("second", |s| s.queue_index == Some(1));
    let again = daemon.until("wrapped", |s| s.queue_index == Some(0));
    assert_eq!(again.state, Playing);

    daemon.send(Command::SetRepeat { repeat: Repeat::One });
    daemon.until("near the end", |s| s.position_ms > SECS * 1000 - 500);
    let replayed = daemon.until("replayed", |s| s.position_ms < 500);
    assert_eq!((replayed.state, replayed.queue_index), (Playing, Some(0)));

    // Turned off with the next round already buffered, the queue still ends where it should.
    daemon.send(Command::SetRepeat { repeat: Repeat::All });
    daemon.send(Command::Jump { index: 1 });
    daemon.until("last second", |s| s.position_ms > SECS * 1000 - 500);
    daemon.send(Command::SetRepeat { repeat: Repeat::Off });
    let end = daemon.until("end", |s| s.state == Stopped);
    assert_eq!((end.queue_index, end.error), (Some(0), None));
}

#[test]
fn shuffle_mixes_what_is_to_come_and_puts_it_back() {
    let songs = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let (daemon, ids) = with_songs("shuffle", &songs);
    daemon.send(Command::PlayTracks { ids: ids.clone(), start: 2 });
    daemon.until("playing", |s| s.position_ms > 200);

    let mixed = daemon.state(Command::SetShuffle { enabled: true });
    assert!(mixed.shuffle);
    assert_eq!((mixed.queue_index, &titles(&mixed)[..3]), (Some(2), &["a", "b", "c"].map(String::from)[..]));
    assert!(mixed.position_ms >= 200, "restarted: {}", mixed.position_ms);
    let mut sorted = titles(&mixed);
    sorted.sort();
    assert_eq!(sorted, songs);

    let back = daemon.state(Command::SetShuffle { enabled: false });
    assert_eq!((back.shuffle, back.queue_index), (false, Some(2)));
    assert_eq!(titles(&back), songs);

    // A new queue starts with the chosen song while shuffle stays on.
    daemon.send(Command::SetShuffle { enabled: true });
    let fresh = daemon.state(Command::PlayTracks { ids, start: 5 });
    assert_eq!((fresh.queue_index, titles(&fresh)[0].as_str()), (Some(0), "f"));
    assert_eq!(titles(&daemon.state(Command::SetShuffle { enabled: false })), songs);
}

#[test]
fn play_next_and_move_keep_the_song_playing() {
    let (daemon, ids) = with_songs("reorder", &["a", "b", "c"]);
    daemon.send(Command::PlayTracks { ids: ids[..2].to_vec(), start: 0 });
    daemon.until("playing", |s| s.position_ms > 200);

    let state = daemon.state(Command::PlayNext { ids: vec![ids[2]] });
    assert_eq!(titles(&state), ["a", "c", "b"]);
    assert!(state.position_ms >= 200, "restarted: {}", state.position_ms);

    let state = daemon.state(Command::Move { from: 0, to: 2 });
    assert_eq!((titles(&state), state.queue_index), (["c", "b", "a"].map(String::from).to_vec(), Some(2)));
    assert!(state.position_ms >= 200, "restarted: {}", state.position_ms);

    // Out of range changes nothing.
    assert_eq!(daemon.state(Command::Move { from: 0, to: 9 }).queue_rev, state.queue_rev);
}

#[test]
fn the_queue_and_position_survive_a_restart() {
    use PlaybackState::{Paused, Playing, Stopped};
    let (daemon, ids) = with_songs("resume", &["a", "b", "c"]);
    daemon.send(Command::PlayTracks { ids, start: 1 });
    daemon.send(Command::SetRepeat { repeat: Repeat::All });
    daemon.send(Command::SetShuffle { enabled: true });
    daemon.send(Command::Seek { position_ms: 1500 });
    let before = daemon.state(Command::Pause);

    let daemon = daemon.restart();
    let after = daemon.state(Command::Status);
    assert_eq!((after.state, after.queue_index, after.position_ms), (Paused, before.queue_index, before.position_ms));
    assert_eq!((titles(&after), after.repeat, after.shuffle), (titles(&before), Repeat::All, true));
    assert_eq!(titles(&daemon.state(Command::SetShuffle { enabled: false })), ["a", "b", "c"]);

    let resumed = daemon.state(Command::Play { paths: vec![] });
    assert!(resumed.state == Playing && resumed.position_ms >= before.position_ms);

    // Stopped stays stopped, and a file that has gone is left out.
    daemon.state(Command::Stop);
    let daemon = daemon.restart();
    std::fs::remove_file(daemon.socket.with_extension("music").join("a.flac")).unwrap();
    daemon.until("pruned", |s| s.queue.len() == 2);
    let daemon = daemon.restart();
    let state = daemon.state(Command::Status);
    assert_eq!((state.state, state.position_ms, titles(&state)), (Stopped, 0, vec!["b".into(), "c".into()]));
}

#[test]
fn a_stopped_queue_comes_back_on_the_same_song() {
    let (daemon, ids) = with_songs("resume-stopped", &["a", "b", "c"]);
    daemon.send(Command::PlayTracks { ids, start: 0 });
    daemon.state(Command::Stop);
    let daemon = daemon.restart();
    assert_eq!(daemon.state(Command::Status).queue_index, Some(0));

    // With the current file gone, the one after it takes its place.
    daemon.send(Command::Jump { index: 1 });
    daemon.state(Command::Pause);
    let music = daemon.socket.with_extension("music");
    std::fs::remove_file(music.join("b.flac")).unwrap();
    let daemon = daemon.restart();
    // The scan finds the file gone; only then is it dropped.
    let state = daemon.until("pruned", |s| s.queue.len() == 2);
    assert_eq!((state.queue_index, state.position_ms, titles(&state)), (Some(1), 0, vec!["a".into(), "c".into()]));
}

/// An unmounted drive leaves its mount point behind, empty. Nothing must be forgotten.
#[test]
fn an_emptied_music_folder_keeps_songs_playlists_and_queue() {
    let (daemon, ids) = with_songs("unmounted", &["a", "b"]);
    let music = daemon.socket.with_extension("music");
    let away = daemon.socket.with_extension("away");
    let _ = std::fs::remove_dir_all(&away);
    std::fs::create_dir(&away).unwrap();
    daemon.send(Command::CreatePlaylist { name: "Mix".into() });
    let list = daemon.send(Command::Library).library.unwrap().playlists[0].id;
    daemon.send(Command::SetPlaylist { id: list, track_ids: ids.clone() });
    daemon.send(Command::PlayTracks { ids: ids.clone(), start: 1 });
    daemon.state(Command::Stop);

    for song in ["a.flac", "b.flac"] {
        std::fs::rename(music.join(song), away.join(song)).unwrap();
    }
    let daemon = daemon.restart();
    daemon.until("scanned", |s| !s.scanning);
    let library = daemon.send(Command::Library).library.unwrap();
    assert_eq!((library.tracks.len(), &library.playlists[0].track_ids), (2, &ids));
    let state = daemon.state(Command::Status);
    assert_eq!((state.queue_index, titles(&state)), (Some(1), vec!["a".into(), "b".into()]));

    // Playing what is not there says so and stops; repeating does not make it spin.
    daemon.send(Command::SetRepeat { repeat: Repeat::All });
    daemon.send(Command::Play { paths: Vec::new() });
    let state = daemon.state(Command::Status);
    assert!(state.error.is_some());
    assert_eq!(state.state, PlaybackState::Stopped);

    // A name with a line break in it is shown on one line.
    std::fs::copy(file("cd.flac"), music.join("two\nlines.flac")).unwrap();
    daemon.send(Command::Rescan);
    daemon
        .wait(|| daemon.send(Command::Library).library.unwrap().tracks.iter().any(|t| t.title == "two lines"), "tidy");

    // Taking the folder out of the library is how to forget them.
    daemon.send(Command::RemoveFolder { path: library.folders[0].clone() });
    daemon.wait(|| daemon.send(Command::Library).library.unwrap().tracks.is_empty(), "removed");
}

/// Quitting notes the position first; stopping afterwards would have lost it.
#[test]
fn quit_keeps_the_position() {
    let (daemon, ids) = with_songs("quit", &["a"]);
    daemon.send(Command::PlayTracks { ids, start: 0 });
    daemon.until("playing", |s| s.position_ms > 400);
    daemon.send(Command::Quit);
    std::thread::sleep(Duration::from_millis(900));
    let state = daemon.restart().state(Command::Status);
    assert!(state.state == PlaybackState::Paused && state.position_ms >= 400, "{state:?}");
}

#[test]
fn an_output_device_choice_is_kept() {
    let daemon = Daemon::start("device");
    assert!(daemon.send(Command::Devices).devices.is_some());
    let chosen = Some("pipewire:some-dac".to_string());
    assert_eq!(daemon.state(Command::SetDevice { id: chosen.clone() }).device, chosen);
    let daemon = daemon.restart();
    assert_eq!(daemon.state(Command::Status).device, chosen);
    assert_eq!(daemon.state(Command::SetDevice { id: None }).device, None);
}

#[test]
fn removing_the_last_entry_while_it_plays_stops() {
    let daemon = Daemon::start("remove-last");
    daemon.send(Command::Play { paths: paths(&["cd.flac", "hires.flac"]) });
    daemon.state(Command::Next);
    let after = daemon.state(Command::Remove { index: 1 });
    assert_eq!((after.state, after.queue.len(), after.queue_index), (PlaybackState::Stopped, 1, Some(0)));
}

#[test]
fn an_unreadable_subfolder_keeps_its_tracks() {
    use std::os::unix::fs::PermissionsExt;
    let daemon = Daemon::start("unreadable");
    let album = daemon.socket.with_extension("music").join("album");
    let library = || daemon.send(Command::Library).library.unwrap();
    std::fs::create_dir(&album).unwrap();
    std::fs::copy(file("cd.flac"), album.join("a.flac")).unwrap();
    daemon.wait(|| library().tracks.len() == 1, "indexed");
    daemon.until("scan done", |s| !s.scanning);

    let mode = |bits| std::fs::set_permissions(&album, std::fs::Permissions::from_mode(bits)).unwrap();
    mode(0o000);
    daemon.send(Command::Rescan);
    std::thread::sleep(Duration::from_millis(500));
    daemon.until("rescan done", |s| !s.scanning);
    let kept = library().tracks.len();
    mode(0o755);
    assert_eq!(kept, 1);
}

const PLAYLIST_LINK: &str = "https://www.youtube.com/playlist?list=PLtest";

/// A stand-in for `yt-dlp`: it lists whatever `.json` holds and "downloads" a local file.
fn fake_ytdlp(daemon: &Daemon, listing: &str) {
    use std::os::unix::fs::PermissionsExt;
    let source = file("audio-alac.mp4");
    let json = daemon.socket.with_extension("json");
    let log = daemon.socket.with_extension("log");
    std::fs::write(&json, listing).unwrap();
    let _ = std::fs::remove_file(&log);
    let script = format!(
        r#"#!/bin/sh
for last; do :; done
case " $* " in *" -J "*) cat '{json}'; exit;; esac
id=${{last#*v=}}
echo "$id" >> '{log}'
while [ "$1" != "-P" ]; do shift; done
if [ "$id" = bbbbbbbbbbb ]; then echo 'ERROR: Private video' >&2; exit 1; fi
if [ "$id" = sssssssssss ]; then sleep 30; fi
cp '{source}' "$2/Song $id [$id].m4a"
"#,
        json = json.display(),
        log = log.display(),
        source = source.display(),
    );
    let program = daemon.socket.with_extension("ytdlp");
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn listing(ids: &[&str]) -> String {
    let entries: Vec<String> = ids.iter().map(|id| format!(r#"{{"id":"{id}","title":"Title {id}"}}"#)).collect();
    format!(r#"{{"_type":"playlist","id":"PLtest","title":"Road/Trip","entries":[{}]}}"#, entries.join(","))
}

fn import(daemon: &Daemon) -> omamusic_protocol::ImportStatus {
    assert!(daemon.send(Command::Import { url: PLAYLIST_LINK.into() }).ok);
    daemon.until("import finished", |s| s.import.as_ref().is_some_and(|i| !i.running)).import.unwrap()
}

/// Titles of the files in the first playlist, in order.
fn playlist_files(daemon: &Daemon) -> Vec<String> {
    let library = daemon.send(Command::Library).library.unwrap();
    library.playlists[0]
        .track_ids
        .iter()
        .map(|id| {
            let path = &library.tracks.iter().find(|t| t.id == *id).unwrap().path;
            path.rsplit_once('[').unwrap().1.split_once(']').unwrap().0.to_string()
        })
        .collect()
}

#[test]
fn import_mirrors_a_playlist_and_fetches_only_new_songs() {
    let daemon = Daemon::start("import");
    let calls = || std::fs::read_to_string(daemon.socket.with_extension("log")).unwrap_or_default();

    fake_ytdlp(&daemon, &listing(&["ccccccccccc", "bbbbbbbbbbb", "aaaaaaaaaaa"]));
    let first = import(&daemon);
    assert_eq!((first.done, first.total, first.error), (3, 3, None));
    assert_eq!(first.failed, ["Title bbbbbbbbbbb: Private video"]);
    let library = daemon.send(Command::Library).library.unwrap();
    assert_eq!(library.playlists[0].name, "Road/Trip");
    assert!(library.tracks.iter().all(|t| t.path.contains("/YouTube/Road Trip/")));
    assert_eq!(playlist_files(&daemon), ["ccccccccccc", "aaaaaaaaaaa"]);

    // Upstream drops one song and adds another.
    fake_ytdlp(&daemon, &listing(&["aaaaaaaaaaa", "ddddddddddd"]));
    import(&daemon);
    assert_eq!(calls(), "ddddddddddd\n");
    assert_eq!(playlist_files(&daemon), ["aaaaaaaaaaa", "ddddddddddd"]);
    let library = daemon.send(Command::Library).library.unwrap();
    assert_eq!((library.playlists.len(), library.tracks.len()), (1, 3), "removed songs stay on disk");

    let state = daemon.state(Command::PlayTracks { ids: library.playlists[0].track_ids.clone(), start: 0 });
    assert_eq!(state.state, PlaybackState::Playing);
    daemon.until("m4a plays", |s| s.position_ms > 100);
}

#[test]
fn import_can_be_cancelled_and_rejects_other_links() {
    let daemon = Daemon::start("cancel");
    assert!(!daemon.send(Command::Import { url: "https://example.com/watch?v=a".into() }).ok);

    fake_ytdlp(&daemon, &listing(&["aaaaaaaaaaa", "sssssssssss", "ddddddddddd"]));
    assert!(daemon.send(Command::Import { url: PLAYLIST_LINK.into() }).ok);
    daemon.until("on the slow song", |s| s.import.as_ref().is_some_and(|i| i.done == 1));
    assert!(!daemon.send(Command::Import { url: PLAYLIST_LINK.into() }).ok, "one at a time");
    daemon.send(Command::CancelImport);
    let end = daemon.until("stopped", |s| s.import.as_ref().is_some_and(|i| !i.running)).import.unwrap();
    assert_eq!((end.done, end.error, end.failed.len()), (1, None, 0));
    assert_eq!(playlist_files(&daemon), ["aaaaaaaaaaa"]);
}

/// Writes an executable shell script for the daemon to call in place of a tool.
fn stand_in(path: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, format!("#!/bin/sh\n{script}")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn spotify_import_takes_only_matching_songs() {
    let daemon = Daemon::start("spotify");
    let dir = daemon.socket.with_extension("fake");
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("log");
    let _ = std::fs::remove_file(&log);

    let song = |c: &str, title: &str| {
        format!(r#"{{"uri":"spotify:track:{}","title":"{title}","subtitle":"Band","duration":3000}}"#, c.repeat(22))
    };
    let entity = format!(
        r#"{{"type":"playlist","name":"Mix","trackList":[{},{}]}}"#,
        song("a", "Kept"),
        song("b", "Only Remixed")
    );
    std::fs::write(
        dir.join("page"),
        format!(r#"<script id="__NEXT_DATA__">{{"props":{{"pageProps":{{"state":{{"data":{{"entity":{entity}}}}}}}}}}}</script>"#),
    )
    .unwrap();
    stand_in(&daemon.socket.with_extension("curl"), &format!("cat '{}'", dir.join("page").display()));

    // Each search finds one video whose title matches; the second turns out to be by someone else.
    for (query, id, title, artist) in
        [("Kept", "kkkkkkkkkkk", "Kept", "Band"), ("Only", "ooooooooooo", "Only Remixed", "Other")]
    {
        std::fs::write(
            dir.join(format!("search-{query}")),
            format!(r#"{{"entries":[{{"id":"{id}","title":"{title}"}}]}}"#),
        )
        .unwrap();
        std::fs::write(dir.join(id), format!(r#"{{"track":"{title}","artists":["{artist}"],"duration":3}}"#)).unwrap();
    }
    stand_in(
        &daemon.socket.with_extension("ytdlp"),
        &format!(
            r#"for last; do :; done
echo "$last" >> '{log}'
case "$last" in
  *search?q=Kept*) cat '{dir}/search-Kept'; exit;;
  *search?q=Only*) cat '{dir}/search-Only'; exit;;
esac
id=${{last#*v=}}
case " $* " in *" -J "*) cat '{dir}/'"$id"; exit;; esac
while [ "$1" != "-P" ]; do shift; done
cp '{source}' "$2/Song [$id].m4a"
"#,
            log = log.display(),
            dir = dir.display(),
            source = file("audio-alac.mp4").display(),
        ),
    );

    let import = || {
        let url = format!("https://open.spotify.com/playlist/{}?si=x", "p".repeat(22));
        assert!(daemon.send(Command::Import { url }).ok);
        daemon.until("import finished", |s| s.import.as_ref().is_some_and(|i| !i.running)).import.unwrap()
    };
    let first = import();
    assert_eq!((first.done, first.total, first.error, first.note), (2, 2, None, None));
    assert_eq!(first.failed, ["Only Remixed: the artist differs"]);
    let library = daemon.send(Command::Library).library.unwrap();
    assert_eq!((library.playlists[0].name.as_str(), library.playlists[0].track_ids.len()), ("Mix", 1));
    assert!(library.tracks[0].path.contains("/Spotify/Mix/"), "{}", library.tracks[0].path);

    // The song already saved is not searched for again.
    std::fs::remove_file(&log).unwrap();
    import();
    assert!(!std::fs::read_to_string(&log).unwrap().contains("Kept"));
}

#[test]
fn lyrics_come_from_files_first_and_are_downloaded_once() {
    let daemon = Daemon::start("lyrics");
    let dir = daemon.socket.with_extension("music");
    let song = dir.join("song.flac");
    let status = Process::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=duration=30"])
        .args(["-metadata", "title=Words", "-metadata", "artist=Band"])
        .arg(&song)
        .status()
        .unwrap();
    assert!(status.success());
    let log = daemon.socket.with_extension("requests");
    let _ = std::fs::remove_file(&log);
    // The exact lookup knows nothing; the search has one result of the wrong length and one that fits.
    stand_in(
        &daemon.socket.with_extension("curl"),
        &format!(
            r#"for last; do :; done
echo "$last" >> '{}'
case "$last" in
  */get) printf '{{}}\n404' ;;
  *) printf '[{{"duration":200,"syncedLyrics":"[00:01.00]other"}},{{"duration":30,"syncedLyrics":"[00:02.00]mine"}}]\n200' ;;
esac"#,
            log.display()
        ),
    );
    daemon.send(Command::Play { paths: vec![song.to_str().unwrap().into()] });
    daemon.until("playing", |s| s.track.is_some());
    let ask = |online| daemon.send(Command::Lyrics { online }).lyrics.unwrap();

    assert!(ask(false).lines.is_empty(), "nothing is looked up with online off");
    assert!(!log.exists());
    let found = ask(true);
    assert_eq!(found.lines.len(), 1);
    assert_eq!((found.lines[0].at_ms, found.lines[0].text.as_str()), (Some(2000), "mine"));
    assert_eq!(found.path, song.to_str().unwrap());
    assert_eq!(ask(false), found, "kept after the first download");
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 2);

    std::fs::write(song.with_extension("lrc"), "[00:03.00]from my file").unwrap();
    assert_eq!(ask(true).lines[0].text, "from my file");
}

#[test]
fn a_song_counts_as_played_once_half_of_it_is_heard() {
    let (daemon, ids) = with_songs("plays", &["a"]);
    let played = || daemon.send(Command::Listening { days: Some(7) }).listening.unwrap();

    // Seeking near the end hears nothing.
    daemon.send(Command::PlayTracks { ids: ids.clone(), start: 0 });
    daemon.send(Command::Seek { position_ms: SECS * 1000 - 100 });
    daemon.until("over", |s| s.state == PlaybackState::Stopped);
    assert!(played().is_empty());

    for round in 1..=2 {
        daemon.send(Command::PlayTracks { ids: ids.clone(), start: 0 });
        daemon.until("over", |s| s.state == PlaybackState::Stopped);
        assert_eq!(played()[0].plays, round);
    }
    assert_eq!(daemon.send(Command::Listening { days: None }).listening.unwrap(), played());
}

#[test]
fn a_youtube_search_lists_what_can_be_saved() {
    let daemon = Daemon::start("search");
    let reply = r#"{"entries":[{"id":"aaaaaaaaaaa","title":"Song","channel":"Band","duration":61.0},{"id":"short","title":"A channel"}]}"#;
    fake_ytdlp(&daemon, reply);
    let videos = daemon.send(Command::YoutubeSearch { query: " song ".into() }).videos.unwrap();
    assert_eq!(videos.len(), 1);
    assert_eq!(videos[0].url, "https://www.youtube.com/watch?v=aaaaaaaaaaa");
    assert_eq!((videos[0].channel.as_deref(), videos[0].seconds), (Some("Band"), Some(61)));
    assert!(!daemon.send(Command::YoutubeSearch { query: "  ".into() }).ok);
}

#[test]
fn dropped_folders_and_playlists_are_imported_and_songs_can_be_rated() {
    let (daemon, ids) = with_songs("open", &["a", "b"]);
    let music = daemon.socket.with_extension("music");
    let list = daemon.socket.with_extension("m3u");
    let lines = format!("{0}/b.flac\n{0}/a.flac\n/elsewhere/gone.flac\n", music.display());
    std::fs::write(&list, lines).unwrap();

    let open = || daemon.send(Command::Open { paths: vec![list.to_string_lossy().into_owned()] });
    let reply = open();
    assert!(reply.ok);
    let said = reply.message.unwrap();
    assert!(said.starts_with("Imported 1 playlist with 2 songs. 1 song not in your library"), "{said}");
    open();
    let library = daemon.send(Command::Library).library.unwrap();
    assert_eq!(library.playlists.len(), 1, "importing again adds nothing");
    assert_eq!(library.playlists[0].track_ids, [ids[1], ids[0]]);

    let rating =
        || daemon.send(Command::Library).library.unwrap().tracks.iter().find(|t| t.id == ids[0]).unwrap().rating;
    daemon.send(Command::SetRating { id: ids[0], stars: 4 });
    assert_eq!(rating(), Some(4));
    assert!(!daemon.send(Command::SetRating { id: ids[0], stars: 6 }).ok);
    daemon.send(Command::SetRating { id: ids[0], stars: 0 });
    assert_eq!(rating(), None);

    let songs = vec![music.join("a.flac").to_string_lossy().into_owned()];
    assert_eq!(daemon.state(Command::Open { paths: songs }).state, PlaybackState::Playing);
}

/// Writes audio with ffmpeg: `args` are the input and its encoding.
fn render(out: &Path, args: &[&str]) {
    let status = Process::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y"]).args(args).arg(out).status();
    assert!(status.unwrap().success(), "ffmpeg {args:?}");
}

#[test]
fn a_quality_check_tells_real_lossless_from_made_up() {
    let daemon = Daemon::start("quality");
    let music = daemon.socket.with_extension("music");
    let made = daemon.socket.with_extension("made");
    std::fs::create_dir_all(&made).unwrap();
    let noise = "anoisesrc=sample_rate=44100:duration=4:amplitude=0.3:seed=7";
    let flac = |name: &str| music.join(format!("{name}.flac"));
    let source = made.join("source.wav");
    render(&source, &["-f", "lavfi", "-i", noise, "-ac", "2", "-c:a", "pcm_s16le"]);
    let source = source.to_str().unwrap();

    render(&flac("genuine"), &["-i", source]);
    render(&made.join("lossy.mp3"), &["-i", source, "-b:a", "128k"]);
    render(&flac("from-mp3"), &["-i", made.join("lossy.mp3").to_str().unwrap(), "-sample_fmt", "s16"]);
    render(&flac("padded"), &["-i", source, "-sample_fmt", "s32", "-bits_per_raw_sample", "24"]);
    render(&flac("upsampled"), &["-i", source, "-af", "aresample=96000:filter_size=256:cutoff=0.99"]);
    // A soft resampler's edge sits higher.
    render(&flac("upsampled-soft"), &["-i", source, "-af", "aresample=96000"]);
    // Cut short: the header still promises the whole song.
    let whole = std::fs::read(flac("genuine")).unwrap();
    std::fs::write(flac("cut"), &whole[..whole.len() / 2]).unwrap();

    let tracks = || daemon.send(Command::Library).library.unwrap().tracks;
    daemon.wait(|| tracks().len() == 6, "indexed");
    assert!(daemon.send(Command::CheckQuality { ids: vec![], again: false }).ok);
    daemon.until("checked", |s| s.quality.as_ref().is_some_and(|q| !q.running && q.done == 6));

    let results = daemon.send(Command::QualityResults).quality.unwrap();
    let report = |name: &str| {
        let id = tracks().iter().find(|t| t.path.ends_with(&format!("{name}.flac"))).unwrap().id;
        results.iter().find(|r| r.track_id == id).unwrap().report.clone()
    };
    let genuine = report("genuine");
    assert_eq!((genuine.score, genuine.checksum, genuine.edge_hz), (Some(10), Some(true), None), "{genuine:?}");
    let lossy = report("from-mp3");
    assert!(lossy.score <= Some(4) && lossy.edge_hz.is_some_and(|hz| hz < 19_500), "{lossy:?}");
    assert_eq!(report("padded").score, Some(6), "{:?}", report("padded"));
    for name in ["upsampled", "upsampled-soft"] {
        assert_eq!(report(name).score, Some(4), "{name}: {:?}", report(name));
    }
    assert_eq!(report("cut").score, Some(2), "{:?}", report("cut"));

    let id = tracks()[0].id;
    let picture = daemon.send(Command::Spectrogram { id }).spectrogram.unwrap();
    assert_eq!(picture.values.len(), (picture.columns * picture.rows) as usize);
    let lossy_only = daemon.send(Command::CheckQuality { ids: vec![u64::MAX >> 1], again: true });
    assert!(!lossy_only.ok);
}

#[test]
fn levelling_turns_loud_songs_down_and_is_kept() {
    let (daemon, ids) = with_songs("levelling", &["a"]);
    assert!(!daemon.state(Command::Status).levelling, "off until asked for");
    assert!(daemon.state(Command::SetLevelling { enabled: true }).levelling);
    daemon.state(Command::PlayTracks { ids, start: 0 });
    daemon.until("plays", |s| s.position_ms > 200);
    let off = daemon.state(Command::SetLevelling { enabled: false });
    assert_eq!((off.levelling, off.state), (false, PlaybackState::Playing));
}

#[test]
fn songs_are_measured_even_after_a_check_is_cancelled() {
    let (daemon, _) = with_songs("measured", &["a", "b", "c"]);
    assert!(daemon.send(Command::CheckQuality { ids: vec![], again: false }).ok);
    assert!(daemon.send(Command::CancelQuality).ok);
    daemon.state(Command::SetLevelling { enabled: true });
    let db = daemon.socket.with_extension("home").join("data/library.db");
    let measured = || {
        let db = rusqlite::Connection::open(&db).unwrap();
        let sql = "SELECT count(*) FROM loudness WHERE lufs IS NOT NULL";
        db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap()
    };
    daemon.wait(|| measured() == 3, "measured");

    let check = || daemon.send(Command::CheckQuality { ids: vec![], again: false });
    assert!(check().ok);
    daemon.until("checked", |s| s.quality.as_ref().is_some_and(|q| !q.running));
    assert_eq!(check().message.as_deref(), Some("Every lossless song has been checked already."));
}

/// A list row as YouTube Music sends it.
fn music_row(title: &str, about: &str, video: &str) -> String {
    let text = |text: &str| {
        format!(r#"{{"musicResponsiveListItemFlexColumnRenderer":{{"text":{{"runs":[{{"text":"{text}"}}]}}}}}}"#)
    };
    format!(
        r#"{{"musicResponsiveListItemRenderer":{{"flexColumns":[{},{}],"playlistItemData":{{"videoId":"{video}"}},
            "thumbnail":{{"musicThumbnailRenderer":{{"thumbnail":{{"thumbnails":
            [{{"url":"https://yt3.googleusercontent.com/{video}=w120-h120-l90-rj"}}]}}}}}}}}}}"#,
        text(title),
        text(about)
    )
}

/// Unix only: it stands a script in for `curl`.
#[cfg(unix)]
#[test]
fn a_chart_song_is_taken_from_its_album_and_then_owned() {
    use std::os::unix::fs::PermissionsExt;
    let daemon = Daemon::start("charts");
    let chart = daemon.socket.with_extension("chart");
    let found = daemon.socket.with_extension("found");
    let rows =
        [music_row("Wanted Song", "Singer & Friend", "vvvvvvvvvvv"), music_row("bbbbbbbbbbb", "Singer", "bbbbbbbbbbb")];
    std::fs::write(&chart, format!("[{}]", rows.join(","))).unwrap();
    std::fs::write(&found, format!("[{}]", music_row("Wanted Song", "Singer • First Light • 0:03", "aaaaaaaaaaa")))
        .unwrap();
    let curl = daemon.socket.with_extension("curl");
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in\n*'\"browseId\"'*) cat '{}'; exit;;\n*'\"query\":\"Wanted'*) cat '{}'; exit;;\n\
         *'\"query\"'*) echo '{{}}'; exit;;\nesac\n\
         while [ $# -gt 0 ]; do if [ \"$1\" = -o ]; then echo picture > \"$2\"; fi; shift; done\n",
        chart.display(),
        found.display()
    );
    std::fs::write(&curl, script).unwrap();
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    fake_ytdlp(&daemon, "{}");

    let chart = || daemon.send(Command::Chart { country: "in".into(), genre: None }).chart.unwrap();
    let first = chart();
    assert_eq!((first.songs.len(), first.stale), (2, false));
    // The one with an album version takes it; the other stays as the chart has it.
    assert_eq!((first.songs[0].video.as_str(), first.songs[0].album.as_deref()), ("aaaaaaaaaaa", Some("First Light")));
    assert_eq!((first.songs[1].video.as_str(), first.songs[1].album.as_deref()), ("bbbbbbbbbbb", None));
    let cover = first.songs[0].cover.clone().expect("cover saved");
    assert!(Path::new(&cover).is_file());
    assert_eq!(first.songs[0].track_id, None);
    assert!(!daemon.send(Command::Chart { country: "../x".into(), genre: None }).ok);
    assert!(!daemon.send(Command::Chart { country: "us".into(), genre: Some("Polka".into()) }).ok);

    let get = |at: usize| {
        let song = &first.songs[at];
        let command =
            Command::GetSong { title: song.title.clone(), artist: song.artist.clone(), video: song.video.clone() };
        assert!(daemon.send(command).ok);
        daemon.until("finished", |s| s.import.as_ref().is_some_and(|i| !i.running)).import.unwrap()
    };
    let saved = get(0);
    assert_eq!((saved.done, saved.error), (1, None));
    assert_eq!(std::fs::read_to_string(daemon.socket.with_extension("log")).unwrap(), "aaaaaaaaaaa\n");
    assert!(chart().songs[0].track_id.is_some(), "owned once downloaded");
    let private = get(1);
    assert_eq!(private.error.as_deref(), Some("bbbbbbbbbbb was not saved: Private video"));

    // Out of date, and YouTube out of reach: what was saved is shown, and said to be old.
    let saved = daemon.socket.with_extension("home").join("cache/charts/youtube-in.json");
    let mut old: serde_json::Value = serde_json::from_slice(&std::fs::read(&saved).unwrap()).unwrap();
    old["fetched_at"] = 0.into();
    std::fs::write(&saved, old.to_string()).unwrap();
    std::fs::write(&curl, "#!/bin/sh\nexit 6\n").unwrap();
    let offline = chart();
    assert_eq!((offline.songs.len(), offline.stale), (2, true));
    let never_saved = daemon.send(Command::Chart { country: "us".into(), genre: None });
    assert_eq!(never_saved.message.as_deref(), Some("could not reach YouTube Music"));
}
