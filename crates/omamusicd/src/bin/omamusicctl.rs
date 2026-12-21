//! Command-line test client.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use omamusic_protocol::{Command, PlayerState, QUIT_MESSAGE, Response};

const USAGE: &str = "usage: omamusicctl <command>
  play [files...]   enqueue <files...>   pause   toggle   stop
  next   prev   seek <seconds>   volume <0-100>   bit-perfect <on|off>
  status [--json]   watch   rescan   library   quit
  import <youtube or spotify link>   cancel-import";

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

/// The daemon has its own working directory, so send absolute paths.
fn absolute(args: &[String]) -> Result<Vec<String>> {
    args.iter().map(|a| Ok(std::path::absolute(a)?.to_string_lossy().into_owned())).collect()
}

fn run() -> Result<bool> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((name, rest)) = args.split_first() else { bail!(USAGE) };
    let arg = || rest.first().map(String::as_str).context(USAGE);
    let command = match name.as_str() {
        "play" => Command::Play { paths: absolute(rest)? },
        "enqueue" => Command::Enqueue { paths: absolute(rest)? },
        "pause" => Command::Pause,
        "toggle" => Command::Toggle,
        "stop" => Command::Stop,
        "next" => Command::Next,
        "prev" => Command::Prev,
        "seek" => Command::Seek { position_ms: (arg()?.parse::<f64>()? * 1000.0) as u64 },
        "volume" => Command::SetVolume { volume: arg()?.parse::<f32>()? / 100.0 },
        "bit-perfect" => Command::SetBitPerfect {
            enabled: match arg()? {
                "on" => true,
                "off" => false,
                _ => bail!(USAGE),
            },
        },
        "status" => Command::Status,
        "rescan" => Command::Rescan,
        "library" => Command::Library,
        "quit" => Command::Quit,
        "import" => return follow_import(arg()?),
        "cancel-import" => Command::CancelImport,
        "watch" => Command::Subscribe,
        _ => bail!(USAGE),
    };
    let watch = command == Command::Subscribe;
    let json = rest.iter().any(|a| a == "--json");

    let stream = connect(&command)?;
    for line in BufReader::new(stream).lines() {
        let line = line?;
        let response: Response = serde_json::from_str(&line)?;
        if json {
            println!("{line}");
        } else {
            if let Some(message) = &response.message {
                eprintln!("{}", clean(message));
            }
            if let Some(library) = &response.library {
                for t in &library.tracks {
                    println!("{:>4}  {} — {}", t.id, clean(t.artist.as_deref().unwrap_or("?")), clean(&t.title));
                }
                println!("{} tracks in {}", library.tracks.len(), library.folders.join(", "));
            } else if let Some(state) = &response.state {
                println!("{}", describe(state));
            }
        }
        if !watch {
            return Ok(response.ok);
        }
        if response.message.as_deref() == Some(QUIT_MESSAGE) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn connect(command: &Command) -> Result<UnixStream> {
    let path = omamusic_protocol::socket_path().context("XDG_RUNTIME_DIR is not set")?;
    let mut stream = UnixStream::connect(&path)
        .with_context(|| format!("is omamusicd running? cannot connect to {}", path.display()))?;
    writeln!(stream, "{}", serde_json::to_string(command)?)?;
    Ok(stream)
}

/// Starts an import and reports its progress until it ends.
fn follow_import(url: &str) -> Result<bool> {
    let mut reply = String::new();
    BufReader::new(connect(&Command::Import { url: url.into() })?).read_line(&mut reply)?;
    let reply: Response = serde_json::from_str(&reply)?;
    if !reply.ok {
        bail!(clean(&reply.message.unwrap_or_default()));
    }
    let mut shown = None;
    for line in BufReader::new(connect(&Command::Subscribe)?).lines() {
        let response: Response = serde_json::from_str(&line?)?;
        let Some(status) = response.state.and_then(|s| s.import) else { continue };
        if shown != Some((status.done, status.total)) && status.total > 0 {
            shown = Some((status.done, status.total));
            println!("{} of {}  {}", status.done, status.total, clean(&status.name));
        }
        if !status.running {
            if let Some(note) = &status.note {
                eprintln!("{}", clean(note));
            }
            for failed in &status.failed {
                eprintln!("skipped: {}", clean(failed));
            }
            if let Some(e) = &status.error {
                eprintln!("{}", clean(e));
            }
            return Ok(status.error.is_none() && status.failed.is_empty());
        }
    }
    Ok(false)
}

/// File names and tags must not be able to drive the terminal.
fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}

fn time(ms: u64) -> String {
    format!("{}:{:02}.{}", ms / 60_000, ms / 1000 % 60, ms / 100 % 10)
}

fn describe(s: &PlayerState) -> String {
    let mut out = format!("{:<8}", format!("{:?}", s.state).to_lowercase());
    if let Some(t) = &s.track {
        let tag = serde_json::to_string(&t.quality_tag).unwrap_or_default();
        out += &format!(
            "{} / {}  quality_tag={}  has_video={}  {} {} Hz{}  [{}/{}] {}",
            time(s.position_ms),
            t.duration_ms.map_or("?".into(), time),
            tag.trim_matches('"'),
            t.has_video,
            t.codec,
            t.sample_rate,
            t.bit_depth.map_or(String::new(), |b| format!(" {b}-bit")),
            s.queue_index.map_or(0, |i| i + 1),
            s.queue.len(),
            clean(&t.title),
        );
    }
    out += &format!("  vol={:.0}%{}", s.volume * 100.0, if s.bit_perfect { " bit-perfect" } else { "" });
    if let Some(e) = &s.error {
        out += &format!("\n  last error: {}", clean(e));
    }
    out
}
