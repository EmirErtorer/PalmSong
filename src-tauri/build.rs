fn main() {
    // Before tauri_build, which wants to find it. Build scripts run on the
    // computer that builds, so ask Cargo which system the app is for.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        now_playing_library();
        media_keys();
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        cpp_runtime();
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
    run(Command::new("libtool").args(["-static", "-o"]).arg(out.join("libpalmsong_mediakeys.a")).arg(&object));
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=palmsong_mediakeys");
    println!("cargo:rustc-link-lib=framework=MediaPlayer");
    println!("cargo:rustc-link-lib=framework=AppKit");
}

/// The library that reads what other apps play (see `src/nowplaying.rs`), for arm64e and x86_64
/// whatever the app is built for: Apple's perl loads it.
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

/// Microsoft's C++ runtime, which ONNX Runtime needs and a fresh Windows doesn't have. It's
/// installed beside the app (tauri.windows.conf.json).
fn cpp_runtime() {
    use std::path::{Path, PathBuf};
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x64",
    };
    let target = std::env::var("TARGET").expect("TARGET");
    let compiler = cc::windows_registry::find_tool(&target, "cl.exe").expect("Visual Studio's C++ tools");
    let vc = compiler.path().ancestors().find(|p| p.ends_with("VC")).expect("the VC folder");
    let folders = |p: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
    };
    // VC/Redist/MSVC/<version>/<arch>/Microsoft.VC<n>.CRT, the newest version.
    let from = folders(&vc.join("Redist/MSVC"))
        .into_iter()
        .flat_map(|version| folders(&version.join(arch)))
        .filter(|p| p.to_string_lossy().ends_with(".CRT"))
        .max()
        .expect("the C++ runtime (VC/Redist)");
    let to = Path::new("../target/native");
    std::fs::create_dir_all(to).expect("create target/native");
    for name in ["msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll"] {
        let (file, copy) = (std::fs::read(from.join(name)).expect(name), to.join(name));
        if std::fs::read(&copy).ok().as_ref() != Some(&file) {
            std::fs::write(&copy, file).expect(name);
        }
        // Again when a build for another processor replaced it.
        println!("cargo:rerun-if-changed={}", copy.display());
    }
}
