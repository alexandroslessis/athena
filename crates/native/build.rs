//! Windows gives the main thread a 1 MB stack by default; GPUI's element tree overflows it in
//! debug builds (the spike crashed with "main has overflowed its stack" before its first frame).
//! Zed links its binary with an 8 MB stack for the same reason (`crates/zed/build.rs`).
//!
//! The app icon (`assets/athena/athena.ico`, made by `scripts/make-app-icon.py`) goes into both
//! binaries as resource 1: GPUI's window class loads that id, so the title bar, the taskbar and
//! Alt+Tab show it, and Explorer shows it on the exe.

fn main() {
    let target = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && target == "msvc" {
        println!("cargo:rustc-link-arg-bins=/STACK:{}", 8 * 1024 * 1024);
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/athena/athena.rc");
        println!("cargo:rerun-if-changed=assets/athena/athena.ico");
        embed_resource::compile_for(
            "assets/athena/athena.rc",
            ["athena", "athena-gallery"],
            embed_resource::NONE,
        )
        .manifest_required()
        .expect("embedding the app icon");
    }
}
