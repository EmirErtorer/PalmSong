fn main() {
    // Before tauri_build, which wants to find it. Build scripts run on the
    // computer that builds, so ask Cargo which system the app is for.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        now_playing_library();
        media_keys();
    }
    tauri_build::build()
}

/// PalmSong's own song in Control Center (see `src/media.rs`), linked into the
/// app.
fn media_keys() {
    use std::process::Command;
    const SOURCE: &str = "native/mediakeys.m";
    println!("cargo:rerun-if-changed={SOURCE}");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x86_64",
    };
    let object = out.join("mediakeys.o");
    let run = |c: &mut Command| assert!(c.status().is_ok_and(|s| s.success()), "couldn't build {SOURCE}");
    run(Command::new("clang")
        .args(["-c", "-fobjc-arc", "-Os", "-Wall", "-Werror", "-arch", arch, "-mmacosx-version-min=13.4"])
        .arg(SOURCE)
        .arg("-o")
        .arg(&object));
    run(Command::new("libtool")
        .args(["-static", "-o"])
        .arg(out.join("libpalmsong_mediakeys.a"))
        .arg(&object));
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=palmsong_mediakeys");
    println!("cargo:rustc-link-lib=framework=MediaPlayer");
    println!("cargo:rustc-link-lib=framework=AppKit");
}

/// The library that reads what other apps play (see `src/nowplaying.rs`).
/// Apple's perl loads it, so it needs the kinds of code perl has: arm64e and
/// x86_64, whatever the app is built for.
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
