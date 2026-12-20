//! Probes, decodes and seeks every file given; reports panics and hangs.
//! Usage: cargo run --release --example stress -- <files...>

use std::path::Path;

use omamusicd::decode::Source;

fn main() {
    let mut panics = 0;
    for path in std::env::args().skip(1) {
        let outcome = std::panic::catch_unwind(|| -> anyhow::Result<String> {
            let mut source = Source::open(Path::new(&path))?;
            let track = source.track().clone();
            let mut samples = 0usize;
            while let Some(chunk) = source.next_chunk()? {
                samples += chunk.len();
            }
            for ms in [1000, 0, 2500, u64::MAX / 2] {
                source.seek(ms)?;
                let _ = source.next_chunk()?;
            }
            Ok(format!(
                "{} {} Hz video={} duration={:?} decoded={}ms",
                track.codec,
                track.sample_rate,
                track.has_video,
                track.duration_ms,
                samples as u64 * 1000 / u64::from(source.channels()) / u64::from(track.sample_rate)
            ))
        });
        let name = Path::new(&path).file_name().unwrap_or_default().to_string_lossy();
        match outcome {
            Ok(Ok(line)) => println!("ok    {name}: {line}"),
            Ok(Err(e)) => println!("error {name}: {e:#}"),
            Err(_) => {
                panics += 1;
                println!("PANIC {name}");
            }
        }
    }
    println!("panics: {panics}");
}
