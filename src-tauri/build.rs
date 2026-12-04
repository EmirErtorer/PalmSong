fn main() {
    // Before tauri_build, which wants to find it.
    #[cfg(target_os = "macos")]
    now_playing_library();
    tauri_build::build()
}

/// The library that reads what other apps play (see `src/nowplaying.rs`).
/// Apple's perl loads it, so it needs the kinds of code perl has: arm64e and
/// x86_64, whatever the app is built for.
#[cfg(target_os = "macos")]
fn now_playing_library() {
    use std::process::Command;
    const SOURCE: &str = "native/nowplaying.m";
    println!("cargo:rerun-if-changed={SOURCE}");
    let dir = std::path::absolute("../target/native").expect("path");
    std::fs::create_dir_all(&dir).expect("create target/native");
    let lib = dir.join("libpalmsong_nowplaying.dylib");
    let ok = Command::new("clang")
        .args(["-dynamiclib", "-fobjc-arc", "-Os", "-Wall", "-Werror"])
        .args(["-arch", "arm64e", "-arch", "x86_64", "-mmacosx-version-min=13.4"])
        .args(["-framework", "Foundation", "-install_name", "@rpath/libpalmsong_nowplaying.dylib"])
        .arg(SOURCE)
        .arg("-o")
        .arg(&lib)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "couldn't build {SOURCE}");
    println!("cargo:rustc-env=PALMSONG_NOWPLAYING={}", lib.display());
}
