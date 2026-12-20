//! Loopback-only HTTP server for the active `.mp4`, because WebKitGTK cannot
//! play `<video>` through Tauri's asset protocol.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;

/// The served file and a counter that changes the URL with it.
#[derive(Default)]
struct Active {
    path: Option<PathBuf>,
    serial: u64,
}

#[derive(Clone)]
pub struct MediaServer {
    base: String,
    token: Arc<str>,
    active: Arc<Mutex<Active>>,
}

impl MediaServer {
    pub fn start() -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|e| anyhow::anyhow!("no session token: {e}"))?;
        let server = MediaServer {
            base: format!("http://{}", listener.local_addr()?),
            token: random.iter().map(|b| format!("{b:02x}")).collect::<String>().into(),
            active: Arc::default(),
        };
        let shared = server.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let server = shared.clone();
                std::thread::spawn(move || {
                    let _ = server.serve(stream);
                });
            }
        });
        Ok(server)
    }

    /// Makes `path` the only servable file and returns its URL.
    pub fn publish(&self, path: Option<&Path>) -> Option<String> {
        let mut active = self.active.lock().unwrap();
        if active.path.as_deref() != path {
            active.path = path.map(Path::to_path_buf);
            active.serial += 1;
        }
        path.map(|_| format!("{}/video/{}/{}", self.base, self.token, active.serial))
    }

    fn serve(&self, stream: TcpStream) -> Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(30)))?;
        let mut reader = BufReader::new((&stream).take(16 * 1024));
        let mut request = String::new();
        reader.read_line(&mut request)?;
        let mut range = None;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header)? == 0 {
                return Ok(());
            }
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("range")
            {
                range = Some(value.trim().to_string());
            }
        }

        let mut out = &stream;
        let mut parts = request.split_whitespace();
        let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if !matches!(method, "GET" | "HEAD") {
            return Ok(empty(&mut out, "405 Method Not Allowed", "")?);
        }
        let path = {
            let active = self.active.lock().unwrap();
            let expected = format!("/video/{}/{}", self.token, active.serial);
            active.path.clone().filter(|_| target == expected)
        };
        let Some(path) = path else { return Ok(empty(&mut out, "404 Not Found", "")?) };
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();

        let (status, start, end) = match range.as_deref().map(|r| parse_range(r, size)) {
            Some(None) => {
                let extra = format!("Content-Range: bytes */{size}\r\n");
                return Ok(empty(&mut out, "416 Range Not Satisfiable", &extra)?);
            }
            Some(Some((start, end))) => ("206 Partial Content", start, end),
            None => ("200 OK", 0, size.saturating_sub(1)),
        };
        let length = if size == 0 { 0 } else { end - start + 1 };
        write!(
            out,
            "HTTP/1.1 {status}\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\n\
             Content-Length: {length}\r\nCache-Control: no-store\r\nConnection: close\r\n"
        )?;
        if status.starts_with("206") {
            write!(out, "Content-Range: bytes {start}-{end}/{size}\r\n")?;
        }
        write!(out, "\r\n")?;
        if method == "GET" {
            file.seek(SeekFrom::Start(start))?;
            std::io::copy(&mut file.take(length), &mut out)?;
        }
        Ok(())
    }
}

fn empty(out: &mut impl Write, status: &str, extra: &str) -> std::io::Result<()> {
    write!(out, "HTTP/1.1 {status}\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n")
}

/// A single `bytes=` range as inclusive offsets; `None` if unsatisfiable.
fn parse_range(header: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = header.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (start, end) = if from.is_empty() {
        let suffix: u64 = to.parse().ok().filter(|&n| n > 0)?;
        (size.saturating_sub(suffix), last)
    } else {
        let end = if to.is_empty() { last } else { to.parse::<u64>().ok()?.min(last) };
        (from.parse().ok()?, end)
    };
    (start <= end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 10), Some((0, 9)));
        assert_eq!(parse_range("bytes=2-4", 10), Some((2, 4)));
        assert_eq!(parse_range("bytes=5-99", 10), Some((5, 9)));
        assert_eq!(parse_range("bytes=-3", 10), Some((7, 9)));
        for bad in ["bytes=10-", "bytes=4-2", "bytes=-0", "bytes=a-b", "items=0-1"] {
            assert_eq!(parse_range(bad, 10), None, "{bad}");
        }
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    #[test]
    fn serves_only_the_published_file_with_its_token() {
        let server = MediaServer::start().unwrap();
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let url = server.publish(Some(&file)).unwrap();
        let get = |url: &str, range: &str| {
            let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
            let mut s = TcpStream::connect(host).unwrap();
            write!(s, "GET /{path} HTTP/1.1\r\n{range}\r\n").unwrap();
            let mut reply = String::new();
            s.read_to_string(&mut reply).unwrap();
            reply
        };
        let part = get(&url, "Range: bytes=0-8\r\n");
        assert!(part.starts_with("HTTP/1.1 206"), "{part}");
        assert!(part.ends_with("\r\n\r\n[package]"), "{part}");
        assert!(get(&url.replace(&*server.token, "wrong"), "").starts_with("HTTP/1.1 404"));
        server.publish(None);
        assert!(get(&url, "").starts_with("HTTP/1.1 404"));
    }
}
