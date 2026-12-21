//! Needs `ffmpeg` to generate media. Audio goes to the silent sink.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use omamusic_protocol::{Command, PlaybackState, PlayerState, QualityTag, Response};
use omamusicd::audio::decode::Source;
use omamusicd::audio::probe::probe;

const SECS: u64 = 3;

fn media() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("media");
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/make-test-media.sh");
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
    let wav = file("renamed.wav");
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
    for name in ["cd.flac", "hires.flac", "audio-alac.mp4"] {
        let ours = decode_all(&mut Source::open(&file(name)).unwrap());
        let reference = ffmpeg_pcm(&file(name));
        assert_eq!(ours.len(), reference.len(), "{name}");
        assert!(ours == reference, "{name}: samples differ");
    }
}

#[test]
fn seek_is_sample_accurate() {
    for name in ["cd.flac", "hires.flac", "audio-alac.mp4", "lossy.mp3", "video-aac.mp4"] {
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
    let status = Process::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-i"])
        .arg(file("cd.flac"))
        .args(["-f", "lavfi", "-i", "color=red:s=64x64", "-map", "0:a", "-map", "1:v"])
        .args(["-frames:v", "1", "-c:v", "png", "-disposition:v", "attached_pic"])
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
    std::fs::copy(file("cd.flac"), music.join("ignored.wav")).unwrap();
    daemon.wait(|| library().tracks.len() == 3, "watcher");

    let tracks = library().tracks;
    let song = tracks.iter().find(|t| t.title == "Song").unwrap();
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
