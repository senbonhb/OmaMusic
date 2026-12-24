//! Running the download tools, one at a time, so a cancel can stop whichever is busy.

use std::io::ErrorKind;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

use anyhow::{Result, anyhow};

use crate::paths::hide_console;

/// The call in progress, so it can be stopped with its helpers. 0 if none.
static RUNNING: AtomicU32 = AtomicU32::new(0);

pub fn kill() {
    let running = RUNNING.load(SeqCst);
    if running != 0 {
        let _ = hide_console(&mut stop(running)).status();
    }
}

/// The program has its own process group, named after it.
#[cfg(unix)]
fn stop(id: u32) -> Command {
    let mut command = Command::new("kill");
    command.args(["-TERM", "--", &format!("-{id}")]);
    command
}

#[cfg(windows)]
fn stop(id: u32) -> Command {
    let mut command = Command::new("taskkill");
    command.args(["/T", "/F", "/PID", &id.to_string()]);
    command
}

/// Runs `name`, or the program the variable `stand_in` points to (used by tests).
pub fn run(name: &str, stand_in: &str, args: &[&str]) -> Result<Output> {
    start(name, stand_in, args, true)
}

/// The same, out of `kill`'s reach and without taking the place of a call that is in it.
pub fn run_aside(name: &str, stand_in: &str, args: &[&str]) -> Result<Output> {
    start(name, stand_in, args, false)
}

fn start(name: &str, stand_in: &str, args: &[&str], cancellable: bool) -> Result<Output> {
    let program = std::env::var_os(stand_in).unwrap_or_else(|| name.into());
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let child = hide_console(&mut command).spawn().map_err(|e| match e.kind() {
        ErrorKind::NotFound => anyhow!("{name} is not installed"),
        _ => anyhow!("cannot run {name}: {e}"),
    })?;
    if cancellable {
        RUNNING.store(child.id(), SeqCst);
    }
    let out = child.wait_with_output();
    if cancellable {
        RUNNING.store(0, SeqCst);
    }
    Ok(out?)
}
