use std::path::Path;
use std::process::Command;

fn main() {
    // The window embeds the built UI, so a fresh checkout has to build it first.
    if !Path::new("../dist/index.html").exists() {
        if !Path::new("../node_modules").exists() {
            npm(&["ci", "--no-fund", "--no-audit"]);
        }
        npm(&["run", "build"]);
    }
    tauri_build::build();
}

fn npm(args: &[&str]) {
    let status = Command::new("npm").args(args).current_dir("..").status();
    assert!(
        status.is_ok_and(|s| s.success()),
        "`npm {}` failed in apps/desktop (is Node.js installed?)",
        args.join(" ")
    );
}
