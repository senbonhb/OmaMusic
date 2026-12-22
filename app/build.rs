use std::path::Path;
use std::process::Command;

fn main() {
    // The window embeds the built UI, so a fresh checkout has to build it first.
    if !Path::new("../ui/dist/index.html").exists() {
        if !Path::new("../ui/node_modules").exists() {
            npm(&["ci", "--no-fund", "--no-audit"]);
        }
        npm(&["run", "build"]);
    }
    tauri_build::build();
}

fn npm(args: &[&str]) {
    let status = Command::new("npm").args(args).current_dir("../ui").status();
    assert!(status.is_ok_and(|s| s.success()), "`npm {}` failed in ui/ (is Node.js installed?)", args.join(" "));
}
