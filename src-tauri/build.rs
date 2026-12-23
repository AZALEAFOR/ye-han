use std::process::Command;

fn main() {
    // Build identifier shown in 设置 › 关于 and in diagnostics: short git hash,
    // or "dev" outside a repository. Runs at build time only.
    let hash = Command::new("git")
        .args(["rev-parse", "--short=10", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "dev".to_string());
    println!("cargo:rustc-env=YEHAN_BUILD={hash}");
    // HEAD only names the branch; the reflog changes with every commit on it.
    println!("cargo:rerun-if-changed=../.git/HEAD");
    println!("cargo:rerun-if-changed=../.git/logs/HEAD");
    // Embedded in the program; tauri-build does not watch them.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
