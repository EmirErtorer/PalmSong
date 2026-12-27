"""Draw the README's title and divider. Text is turned into paths so GitHub
shows it exactly, with no font to load.

Needs fontTools and an italic serif from Google Fonts (SIL OFL 1.1). The title
uses Fraunces Italic at weight 600, optical size 144, SOFT 50, WONK 1; make that
instance from the variable font with fontTools.varLib.instancer first. Without
a font, the word stays as it's drawn in assets/readme/ now.
    python3 tools/readme/banners.py [font.ttf]              writes assets/readme/
    python3 tools/readme/banners.py --candidates <dir> <a.ttf> <b.ttf> ...
"""
import os, re, sys

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(REPO, "assets", "readme")
PINK = "#ff3d7f"
BLUE = "#19e6e0"


def text_path(font_file, text, size, x=0, y=0, tracking=0):
    """The text as one SVG path, baseline at y; returns (d, width)."""
    from fontTools.ttLib import TTFont
    from fontTools.pens.svgPathPen import SVGPathPen
    from fontTools.pens.transformPen import TransformPen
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


def mark(x, y, size, uid):
    """The app icon, its dark square included, so it's the same on light and dark pages."""
    icon = open(os.path.join(REPO, "assets", "icon.svg")).read()
    inside = icon[icon.index(">") + 1:icon.rindex("</svg>")]
    inside = re.sub(r'(id="|url\(#)(\w+)', rf'\g<1>\g<2>{uid}', inside)
    k = size / 824   # the square is 824 px, 100 from each edge
    return f'<g transform="translate({x - 100 * k:g} {y - 100 * k:g}) scale({k:g})">{inside}</g>'


def svg(w, h, body, label=None):
    role = f' role="img" aria-label="{label}"><title>{label}</title>' if label else ' aria-hidden="true">'
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"{role}{body}</svg>'


def divider(uid=""):
    """A song turning into what the hands feel: its bass as a waveform with
    the drum hits as neon blue taps through it, like the logo, fading out to the right. The shape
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
    def fade(name, c):
        return (f'<linearGradient id="{name}{uid}" gradientUnits="userSpaceOnUse" x1="0" x2="{W}" y1="0" y2="0">'
                f'<stop offset="0" stop-color="{c}"/><stop offset="0.35" stop-color="{c}"/>'
                f'<stop offset="0.7" stop-color="{c}" stop-opacity="0.55"/><stop offset="0.88" stop-color="{c}" stop-opacity="0.18"/>'
                f'<stop offset="1" stop-color="{c}" stop-opacity="0"/></linearGradient>')
    glow = (f'<filter id="tap{uid}" filterUnits="userSpaceOnUse" x="-10" y="-10" width="{W + 20}" height="{H + 20}">'
            f'<feGaussianBlur stdDeviation="2.2"/></filter>')
    taps = "".join(ticks)
    body = (f'<defs>{fade("wave", PINK)}{fade("taps", BLUE)}{glow}</defs><g fill="url(#wave{uid})">{wave}</g>'
            f'<g fill="url(#taps{uid})"><g filter="url(#tap{uid})" opacity=".7">{taps}</g>{taps}</g>')
    return svg(W, H, body)


def title(font_file=None, uid=""):
    if font_file:
        d, w = text_path(font_file, "PalmSong", 120, 0, 0)
        word, W = f'transform="translate(168 118)" d="{d}"', int(168 + w + 26)
    else:
        now = open(os.path.join(OUT, "palmsong-title.svg")).read()
        last = re.findall(r'<path [^>]*/>', now)[-1]
        word, W = re.search(r'transform="[^"]*" d="[^"]*"', last)[0], int(re.search(r'width="(\d+)"', now)[1])
    glow = (f'<defs><filter id="glow{uid}" x="-10%" y="-40%" width="120%" height="180%"><feGaussianBlur stdDeviation="8"/></filter></defs>'
            f'<path {word} fill="{PINK}" opacity=".6" filter="url(#glow{uid})"/>')
    return svg(W, 172, mark(4, 19, 134, uid) + glow + f'<path {word} fill="{PINK}"/>', "PalmSong")


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    if sys.argv[1:2] == ["--candidates"]:
        out = sys.argv[2]
        for i, f in enumerate(sys.argv[3:]):
            open(os.path.join(out, f"title-{i}.svg"), "w").write(title(f, str(i)))
        open(os.path.join(out, "divider.svg"), "w").write(divider())
    else:
        new_title = title(*sys.argv[1:2])
        open(os.path.join(OUT, "palmsong-title.svg"), "w").write(new_title)
        open(os.path.join(OUT, "readme-divider.svg"), "w").write(divider())
