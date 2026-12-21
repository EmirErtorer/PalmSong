#!/usr/bin/env python3
"""Puts a release together: the downloads, and latest.json, which tells the
PalmSongs out there what's in it.

  1. Set the version in Cargo.toml, src-tauri/tauri.conf.json and package.json.
  2. Build each system with --config src-tauri/tauri.release.conf.json and the
     signing key in TAURI_SIGNING_PRIVATE_KEY (docs/DEVELOPING.md, Releasing).
  3. Put what the builds made into one folder, in any subfolders.
  4. python3 tools/release.py <folder> --notes notes.md [--downloads "..."]

It checks that everything is there, signed and of this version, and writes
<folder>/release. Nothing is uploaded: it ends by printing the command that
makes a draft release, which people don't see until it's published.

Notes are "## Heading" and "- point" lines; they show in the update window.
--downloads: what this version asks to download besides itself, in a sentence.
"""
import argparse
import base64
import json
import re
import shutil
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "EmirErtorer/PalmSong"
# What a build is called, what it gets called, and its name in latest.json
# (see `targets` in src-tauri/src/updates.rs). The architecture is read from
# the file, or from the folder it's in for the Mac, whose file doesn't say.
KINDS = [
    (r"\.app\.tar\.gz$", "PalmSong-{v}-mac-{a}.app.tar.gz", "darwin-{r}-app"),
    (r"-setup\.exe$", "PalmSong-{v}-windows-{a}-setup.exe", "windows-{r}-nsis"),
    (r"\.AppImage$", "PalmSong-{v}-linux-{a}.AppImage", "linux-{r}-appimage"),
    (r"\.deb$", "PalmSong-{v}-linux-{a}.deb", "linux-{r}-deb"),
]
ARCHS = [("arm64", "aarch64", r"aarch64|arm64"), ("x64", "x86_64", r"x86_64|amd64|x64")]
# Without these there's nobody to update yet, so one may be missing on purpose.
EXPECTED = ["darwin-aarch64-app", "windows-x86_64-nsis", "linux-x86_64-appimage", "linux-x86_64-deb"]


# The form of the songs prepared with 0.1.0, which every version has to read.
FIRST_SONGS = 13


def stop(why):
    sys.exit(f"Not ready: {why}")


def version():
    found = {
        "Cargo.toml": re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1],
        "tauri.conf.json": json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())["version"],
        "package.json": json.loads((ROOT / "package.json").read_text())["version"],
    }
    if len(set(found.values())) > 1:
        stop(f"the version differs: {found}")
    return found["Cargo.toml"]


def signed_for(sig):
    """The version a signature was made for."""
    text = base64.b64decode(sig).decode()
    comment = next(l for l in text.splitlines() if l.startswith("trusted comment:"))
    found = re.search(r"version:(\S+)", comment)
    return found and found[1]


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("folder", type=Path)
    p.add_argument("--notes", type=Path, required=True)
    p.add_argument("--downloads", default=None)
    p.add_argument("--songs-again", action="store_true", help="people have to prepare their songs again, on purpose")
    p.add_argument("--base", default=None, help="where the files will be, to try a release out from somewhere else")
    a = p.parse_args()

    v = version()
    notes = a.notes.read_text().strip()
    if not notes:
        stop("the notes are empty")
    out = a.folder / "release"
    if out.exists():
        stop(f"{out} is there already; remove it first")
    base = a.base or f"https://github.com/{REPO}/releases/download/v{v}"

    platforms, files = {}, []
    for f in sorted(x for x in a.folder.rglob("*") if x.is_file()):
        kind = next((k for k in KINDS if re.search(k[0], f.name)), None)
        if not kind:
            continue
        where = f.name if re.search("|".join(x[2] for x in ARCHS), f.name) else str(f.relative_to(a.folder))
        arch = [x for x in ARCHS if re.search(x[2], where)]
        if len(arch) != 1:
            stop(f"can't tell what {f} runs on: put it in a folder called arm64 or x64")
        short, rust, _ = arch[0]
        sig = f.with_name(f.name + ".sig")
        if not sig.is_file():
            stop(f"{f.name} isn't signed ({sig.name} is missing)")
        signature = sig.read_text().strip()
        if signed_for(signature) != v:
            stop(f"{f.name} was signed for version {signed_for(signature)}, not {v}")
        target = kind[2].format(r=rust)
        if target in platforms:
            stop(f"there are two files for {target}")
        name = kind[1].format(v=v, a=short)
        platforms[target] = {"url": f"{base}/{name}", "signature": signature}
        files.append((f, name))
    if not platforms:
        stop(f"there are no builds in {a.folder}")

    songs = re.search(r"FIRST_KEPT: u32 = (\d+)", (ROOT / "crates/engine/src/song/store.rs").read_text())[1]
    if int(songs) > FIRST_SONGS and not a.songs_again:
        stop("this version can't use the songs people prepared (FIRST_KEPT went up). Preparing a library takes hours: read the old form too")
    least = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())["bundle"]["macOS"]["minimumSystemVersion"]
    latest = {
        "version": v,
        "notes": notes,
        "pub_date": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": platforms,
        "minimum": {"macos": least},
        "songs": int(songs),
    }
    if a.downloads:
        latest["downloads"] = a.downloads

    out.mkdir()
    for f, name in files:
        shutil.copy2(f, out / name)
    for zipped in sorted(a.folder.rglob("PalmSong.zip")):
        shutil.copy2(zipped, out / "PalmSong.zip")
    (out / "latest.json").write_text(json.dumps(latest, indent=2, ensure_ascii=False) + "\n")

    print(f"PalmSong {v}, in {out}:")
    for f in sorted(out.iterdir()):
        print(f"  {f.name}  {f.stat().st_size / 1e6:.1f} MB")
    for t in EXPECTED:
        if t not in platforms:
            print(f"  ! nothing for {t}: PalmSong there won't be offered this version")
    if not (out / "PalmSong.zip").exists():
        print("  ! no PalmSong.zip, which the README tells Mac users to download")
    pre = " --prerelease" if "-" in v else ""
    print(f'\nTo make a draft release of it:\n\ngh release create v{v} --draft{pre} --title "PalmSong {v}" --notes-file "{a.notes}" "{out}"/*')


if __name__ == "__main__":
    main()
