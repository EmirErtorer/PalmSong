"""Cuts the raw window recordings into the README GIFs (ffmpeg -> PNG frames -> gifski).

  python3 tools/readme/clips.py <dir> [hero song sub listen game]

<dir>/raw holds feel.mov, sub.mov, listen.mov and game.mov from target/rec,
and lights.png (the window's top-left 160x70 from a screenshot: the
recordings show the recording sign where the traffic lights are). The GIFs go
to <dir>/gif; copy them to assets/readme."""
import os, subprocess, sys, shutil

S = sys.argv[1] if len(sys.argv) > 1 else "."
R, G = f"{S}/raw", f"{S}/gif"

def run(cmd):
    print(" ".join(cmd[:3]), "...", flush=True)
    subprocess.run(cmd, check=True)

def smooth(a, b):
    """0 before a, 1 after b, eased between (ffmpeg expression in t)."""
    e = f"clip((t-{a})/({b}-{a}),0,1)"
    return f"({e}*{e}*(3-2*{e}))"

def gif(name, graph, inputs, fps, width, quality=90):
    frames = f"{G}/{name}_frames"
    shutil.rmtree(frames, ignore_errors=True); os.makedirs(frames)
    args = ["ffmpeg", "-loglevel", "error", "-y"]
    for i in inputs:
        args += i
    args += ["-filter_complex", graph, "-map", "[out]", f"{frames}/f%04d.png"]
    run(args)
    pngs = sorted(os.listdir(frames))
    run(["gifski", "--quiet", "--fps", str(fps), "--width", str(width), "--quality", str(quality),
         "-o", f"{G}/{name}.gif"] + [f"{frames}/{p}" for p in pngs])
    print(name, len(pngs), "frames", round(os.path.getsize(f"{G}/{name}.gif") / 1e6, 2), "MB")

def fix(src, out):
    """Real traffic lights over the recording indicator."""
    return f"[{src}][lights]overlay=0:0[{out}]"

FPS = 25
W, H = 1000, 656            # hero size
S0 = W / 2560

def hero():
    Z, CX, CY = 2.5, 1000, 705
    p = smooth(2.4, 3.8)
    z = f"(1+({Z}-1)*{p})"
    fx, fy = f"(1280+({CX}-1280)*{p})", f"(840+({CY}-840)*{p})"
    graph = ";".join([
        "[3:v]split=2[l2][l3]",
        f"[0:v]trim=0:7.2,setpts=PTS-STARTPTS,fps={FPS}[a0]",
        "[a0][l2]overlay=0:0[a1]",
        f"[a1]scale=w='2*trunc({W}*{z}/2)':h='2*trunc({W}*{z}*1680/2560/2)':eval=frame:flags=lanczos[a2]",
        # t in crop is the frame's time; keep the focus point under the crop
        f"[a2]crop={W}:{H}:x='clip({fx}*{S0}*{z}-{W}/2,0,{W}*{z}-{W}-2)':y='clip({fy}*{S0}*{z}-{H}/2,0,{W}*{z}*1680/2560-{H}-2)',setsar=1,format=yuv444p[A]",
        f"[1:v]trim=1.0:6.0,setpts=PTS-STARTPTS,fps={FPS}[b0]",
        "[b0][l3]overlay=0:0,scale=" + f"{W}:{H}:flags=lanczos,setsar=1,format=yuv444p[B]",
        # first frame of the hero again, to loop on
        f"[2:v]fps={FPS},scale={W}:{H}:flags=lanczos,trim=0:0.6,setpts=PTS-STARTPTS,setsar=1,format=yuv444p[C]",
        "[A][B]xfade=transition=zoomin:duration=0.6:offset=6.6[AB]",
        "[AB][C]xfade=transition=fade:duration=0.5:offset=11.1,hqdn3d=0:0:10:10,format=rgb24[out]",
    ])
    # input 2: the first frame of feel.mov with lights, held
    first = f"{R}/hero_first.png"
    run(["ffmpeg", "-loglevel", "error", "-y", "-i", f"{R}/feel.mov", "-i", f"{R}/lights.png",
         "-filter_complex", "[0:v][1:v]overlay=0:0", "-frames:v", "1", first])
    gif("hero", graph, [["-i", f"{R}/feel.mov"], ["-i", f"{R}/game.mov"],
                        ["-loop", "1", "-t", "1", "-i", first], ["-i", f"{R}/lights.png"]], FPS, 840, 80)

def clip(name, src, start, dur, box, fps=25, w=640, h=480):
    x, y, cw, ch = box
    graph = ";".join([
        "[1:v]null[lights]",
        f"[0:v]trim={start}:{start + dur},setpts=PTS-STARTPTS,fps={fps}[v0]",
        fix("v0", "v1"),
        f"[v1]crop={cw}:{ch}:{x}:{y},scale={w}:{h}:flags=lanczos,split[m][e]",
        # end on the first frame, so the loop doesn't jump
        f"[e]trim=0:0.5,setpts=PTS-STARTPTS[head]",
        f"[m]trim=0.5:{dur},setpts=PTS-STARTPTS[body]",
        f"[body][head]xfade=transition=fade:duration=0.4:offset={dur - 0.5 - 0.4},hqdn3d=0:0:10:10,format=rgb24[out]",
    ])
    gif(name, graph, [["-i", src], ["-i", f"{R}/lights.png"]], fps, w, 80)

if __name__ == "__main__":
    want = sys.argv[2:] or ["hero", "song", "sub", "listen", "game"]
    if "hero" in want: hero()
    # song.mov, sub.mov and listen.mov are the 12 s takes with clicks: Focus
    # Voice, Bass, Drums, All; presets Deep, Rumble, Clean, Punchy; Beat, Hybrid.
    # Song and Subwoofer show the stage and the panel beside it; Any sound
    # keeps 4:3 to match Play along in its row and shows the player bar.
    if "song" in want: clip("song", f"{R}/song.mov", 1.0, 10.5, (205, 70, 2290, 1399), fps=20, w=720, h=440)
    if "sub" in want: clip("sub", f"{R}/sub.mov", 1.0, 10.5, (205, 70, 2290, 1399), fps=20, w=720, h=440)
    if "listen" in want: clip("listen", f"{R}/listen.mov", 1.5, 10.0, (214, 0, 2240, 1680), fps=20)
    if "game" in want: clip("game", f"{R}/game.mov", 7, 5.5, (480, 300, 1600, 1200))
