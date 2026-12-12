"""Draw the README's title and divider. Text is turned into paths so GitHub
shows it exactly, with no font to load.

Needs fontTools and an italic serif from Google Fonts (SIL OFL 1.1). The title
uses Fraunces Italic at weight 600, optical size 144, SOFT 50, WONK 1; make that
instance from the variable font with fontTools.varLib.instancer first.
    python3 tools/readme/banners.py <font.ttf>              writes assets/readme/
    python3 tools/readme/banners.py --candidates <dir> <a.ttf> <b.ttf> ...
"""
import os, re, sys
from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(REPO, "assets", "readme")
PINK = "#ff3d7f"


def text_path(font_file, text, size, x=0, y=0, tracking=0):
    """The text as one SVG path, baseline at y; returns (d, width)."""
    font = TTFont(font_file)
    glyphs, cmap = font.getGlyphSet(), font.getBestCmap()
    scale = size / font["head"].unitsPerEm
    pen = SVGPathPen(glyphs)
    cx = x
    for ch in text:
        g = glyphs[cmap[ord(ch)]]
        g.draw(TransformPen(pen, (scale, 0, 0, -scale, cx, y)))
        cx += g.width * scale + tracking
    return pen.getCommands(), cx - x - tracking


def logo_parts():
    """The controller body, bumpers and song line from the app's logo."""
    s = open(os.path.join(REPO, "public", "logo.svg")).read()
    paths = re.findall(r'<path d="([^"]+)"', s)
    return paths[0], paths[1], paths[2]   # bumpers, body, song


def mark(cx, cy, scale, uid):
    """The logo mark centred at (cx, cy): the song is cut out of the body,
    so it reads on light and dark pages alike."""
    bumpers, body, song = logo_parts()
    t = f"translate({cx} {cy}) scale({scale})"
    return (f'<defs><mask id="cut{uid}" maskUnits="userSpaceOnUse" x="-80" y="-60" width="160" height="120">'
            f'<rect x="-80" y="-60" width="160" height="120" fill="#fff"/>'
            f'<path d="{song}" fill="none" stroke="#000" stroke-width="3.6" stroke-linecap="round" stroke-linejoin="round"/></mask></defs>'
            f'<g transform="{t}"><g mask="url(#cut{uid})">'
            f'<path d="{bumpers}" fill="none" stroke="{PINK}" stroke-width="3.6" stroke-linecap="round"/>'
            f'<path d="{body}" fill="{PINK}"/></g></g>')


def svg(w, h, body, label=None):
    role = f' role="img" aria-label="{label}"><title>{label}</title>' if label else ' aria-hidden="true">'
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"{role}{body}</svg>'


def divider(uid=""):
    """A song turning into what the hands feel: its bass as a waveform with
    the drum hits as taps through it, fading out to the right. The shape
    comes from 8 s of a real song map (tools/readme/divider-data.json)."""
    import json
    d = json.load(open(os.path.join(os.path.dirname(__file__), "divider-data.json")))
    W, H, mid, x0 = 1000, 54, 30, 4
    bass = d["bass"]
    top = max(bass) or 1
    # light smoothing so it reads as one shape at this size
    sm = [sum(bass[max(0, i - 3):i + 4]) / len(bass[max(0, i - 3):i + 4]) for i in range(len(bass))]
    px = (W - x0) / len(sm)
    amp = lambda v: 1.6 + 9.5 * (v / top) ** 0.8
    up = " ".join(f"L{x0 + i * px:.1f} {mid - amp(v):.1f}" for i, v in enumerate(sm))
    down = " ".join(f"L{x0 + i * px:.1f} {mid + amp(v):.1f}" for i, v in reversed(list(enumerate(sm))))
    wave = f'<path d="M{x0} {mid}{up[1:] and " " + up} {down}Z"/>'
    ticks = []
    for t, strength, kinds in d["drums"]:
        x = x0 + t * 100 * px
        h = 20 if kinds & 1 else 14 if kinds & 2 else 0   # kicks and snares; hats would crowd it
        if h:
            h *= 0.55 + 0.45 * strength
            ticks.append(f'<rect x="{x - 1.3:.1f}" y="{mid - h:.1f}" width="2.6" height="{2 * h:.1f}" rx="1.3"/>')
    grad = (f'<linearGradient id="fade{uid}" gradientUnits="userSpaceOnUse" x1="0" x2="{W}" y1="0" y2="0">'
            f'<stop offset="0" stop-color="{PINK}"/><stop offset="0.35" stop-color="{PINK}"/>'
            f'<stop offset="0.7" stop-color="{PINK}" stop-opacity="0.55"/><stop offset="0.88" stop-color="{PINK}" stop-opacity="0.18"/>'
            f'<stop offset="1" stop-color="{PINK}" stop-opacity="0"/></linearGradient>')
    body = f'<defs>{grad}</defs><g fill="url(#fade{uid})">{wave}{"".join(ticks)}</g>'
    return svg(W, H, body)


def title(font_file, uid=""):
    size = 120
    d, w = text_path(font_file, "PalmSong", size, 150, 112)
    W, H = int(150 + w + 16), 150
    return svg(W, H, mark(66, 78, 1.18, uid) + f'<path d="{d}" fill="{PINK}"/>', "PalmSong")


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    if sys.argv[1] == "--candidates":
        out = sys.argv[2]
        for i, f in enumerate(sys.argv[3:]):
            open(os.path.join(out, f"title-{i}.svg"), "w").write(title(f, str(i)))
        open(os.path.join(out, "divider.svg"), "w").write(divider())
    else:
        open(os.path.join(OUT, "palmsong-title.svg"), "w").write(title(sys.argv[1]))
        open(os.path.join(OUT, "readme-divider.svg"), "w").write(divider())
