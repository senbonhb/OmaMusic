//! Running the download tools, one at a time, so a cancel can stop whichever is busy.

use std::io::ErrorKind;
use std::os::unix::process::CommandExt;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

use anyhow::{Result, anyhow};

/// Process group of the call in progress, so it can be stopped with its helpers. 0 if none.
static RUNNING: AtomicU32 = AtomicU32::new(0);

pub fn kill() {
    let group = RUNNING.load(SeqCst);
    if group != 0 {
        let _ = Command::new("kill").args(["-TERM", "--", &format!("-{group}")]).status();
    }
}

/// Runs `name`, or the program the variable `stand_in` points to (used by tests).
pub fn run(name: &str, stand_in: &str, args: &[&str]) -> Result<Output> {
    let program = std::env::var_os(stand_in).unwrap_or_else(|| name.into());
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| match e.kind() {
            ErrorKind::NotFound => anyhow!("{name} is not installed"),
            _ => anyhow!("cannot run {name}: {e}"),
        })?;
    RUNNING.store(child.id(), SeqCst);
    let out = child.wait_with_output();
    RUNNING.store(0, SeqCst);
    Ok(out?)
}
