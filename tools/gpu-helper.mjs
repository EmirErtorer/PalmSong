// Builds palmsong-gpu, which writes lyrics on the graphics card, for the installers of Windows
// and Linux (tauri.windows.conf.json and tauri.linux.conf.json run this first). By itself, as the
// app would need Vulkan to start if they were built together.
//
// Needs the Vulkan SDK (docs/DEVELOPING.md). PALMSONG_NO_VULKAN=1 builds one that finds no cards.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import path from "node:path";

const host = /host: (\S+)/.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))[1];
const target = process.env.TAURI_ENV_TARGET_TRIPLE || host;
const exe = target.includes("windows") ? ".exe" : "";
const vulkan = process.env.PALMSONG_NO_VULKAN ? [] : ["--features", "vulkan"];
// Windows allows 260 letters in a path and the shaders' folders nearly take that alone, so there it's
// built in a short folder beside the drive's others, such as C:\pg.
const built = process.platform === "win32" ? path.join(path.parse(process.cwd()).root, "pg") : "target";
const args = ["build", "--release", "-p", "palmsong-gpu", "--target", target, "--target-dir", built, ...vulkan];
execFileSync("cargo", args, { stdio: "inherit" });
mkdirSync("target/native", { recursive: true });
copyFileSync(path.join(built, target, "release", `palmsong-gpu${exe}`), `target/native/palmsong-gpu-${target}${exe}`);
