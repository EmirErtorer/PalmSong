"""The PalmSong logo: a DualSense seen from the front, drawn in neon. A song
runs through it, beating in each grip where the palms sit, and in the middle
the sun sets behind it with a palm tree in front.

Builds the geometry (one smooth outline, bumper caps, the song line, the sun
and the palm) and writes the icon sources:

  assets/icon.svg             app icon (macOS grid: 824 px body on 1024)
  assets/icon-small.svg       the app icon for 32 px and below (bold, no palm or glow)
  public/logo.svg             the logo inside the app (no glow, for small sizes)
  assets/tray.svg             menu-bar template icon (outline and sun)
  assets/tray-pulse.svg       menu-bar beat flash (the song runs through it)
  assets/tray-colour.svg      the same two for Windows and Linux, in colour
  assets/tray-pulse-colour.svg

Run from the repository root:  python3 tools/logo.py && tools/make-icons.sh
"""
import math

def centripetal(P, closed, alpha=0.5):
    """Centripetal Catmull-Rom through P, as cubic Bezier segments
    [(p1, c1, c2, p2)]. No loops or cusps between unevenly spaced points."""
    n = len(P)
    if closed:
        ext = [P[-1]] + P + [P[0], P[1]]
    else:
        ext = [(2*P[0][0]-P[1][0], 2*P[0][1]-P[1][1])] + P + [(2*P[-1][0]-P[-2][0], 2*P[-1][1]-P[-2][1])]
    segs = []
    count = n if closed else n - 1
    for i in range(count):
        p0, p1, p2, p3 = ext[i], ext[i+1], ext[i+2], ext[i+3]
        d = lambda a, b: max(1e-6, math.dist(a, b) ** alpha)
        t01, t12, t23 = d(p0, p1), d(p1, p2), d(p2, p3)
        m1 = [(p2[k]-p1[k] + t12*((p1[k]-p0[k])/t01 - (p2[k]-p0[k])/(t01+t12))) for k in (0, 1)]
        m2 = [(p2[k]-p1[k] + t12*((p3[k]-p2[k])/t23 - (p3[k]-p1[k])/(t12+t23))) for k in (0, 1)]
        c1 = (p1[0]+m1[0]/3, p1[1]+m1[1]/3)
        c2 = (p2[0]-m2[0]/3, p2[1]-m2[1]/3)
        segs.append((p1, c1, c2, p2))
    return segs

def path(segs, closed):
    f = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")
    d = f"M{f(segs[0][0][0])} {f(segs[0][0][1])}"
    for _, c1, c2, p2 in segs:
        d += f"C{f(c1[0])} {f(c1[1])} {f(c2[0])} {f(c2[1])} {f(p2[0])} {f(p2[1])}"
    return d + ("Z" if closed else "")

# Right half of the outline, front view, centre x = 0, width 100.
RIGHT = [(0, -31.7), (13.4, -31.3), (21.5, -30.5), (28.5, -29.8), (34.2, -29.0),
         (39.0, -27.4), (42.2, -24.0), (44.6, -18.5), (46.6, -11.5), (48.4, 0.5),
         (49.6, 12.5), (49.7, 21.5), (48.3, 28.2), (45.6, 31.8), (41.6, 33.4),
         (37.6, 32.8), (34.6, 29.2), (32.2, 23.4), (29.8, 17.4), (27.2, 12.6),
         (23.6, 10.6), (17, 10.2), (8, 10.5), (0, 10.7)]
LOOP = RIGHT + [(-x, y) for x, y in reversed(RIGHT[1:-1])]
body = centripetal(LOOP, True)

def on_body(target_x, side_top):
    """A point on the outline at x = target_x (top edge or grip foot)."""
    best = None
    for seg in body:
        for k in range(41):
            t = k / 40
            p = [(1-t)**3*seg[0][j] + 3*(1-t)**2*t*seg[1][j] + 3*(1-t)*t**2*seg[2][j] + t**3*seg[3][j] for j in (0, 1)]
            if side_top and (p[1] > -25 or p[0] < 0): continue
            if not side_top and (p[1] < 28 or p[0] < 0): continue
            if best is None or abs(p[0]-target_x) < abs(best[0]-target_x): best = p
    return tuple(best)

# The song: beats that swell and fade in each grip, a calm swell between them.
# (x, height) of every peak and dip. Smaller sizes have fewer, bolder ones,
# so they don't run together.
CALM = [(-24, 1), (-12, 2.2), (0, -1.2), (12, 2.2), (24, 1)]
SONGS = {
    "full": [(-57, 1), (-49, 1), (-44.5, -7), (-40, 13), (-35.3, -18), (-30.8, 9), (-27, -4)] + CALM
            + [(27, -4), (30.8, 8), (35.3, -21), (40, 17), (44.5, -8), (49, 1), (57, 1)],
    "small": [(-57, 1), (-49, 1), (-43.5, -10), (-37, 15), (-30, -15)] + CALM
             + [(30, 10), (36.5, -19), (43, 13), (49, 1), (57, 1)],
    "tiny": [(-57, 1), (-48, 1), (-40, -15), (-31, 13), (-24, 1), (24, 1), (31, -17), (40, 14), (48, 1), (57, 1)],
}

def smooth(points):
    """One line through peaks and dips, level at each of them."""
    d = f"M{points[0][0]:g} {points[0][1]:g}"
    for (x0, y0), (x1, y1) in zip(points, points[1:]):
        h = (x1 - x0) * .42
        d += f"C{x0+h:.2f} {y0:g} {x1-h:.2f} {y1:g} {x1:g} {y1:g}"
    return d

# The palm, with its foot on the song line. Leaves: (degrees up from the
# right, length, how far the tip hangs), the last two as parts of 12.1.
def curve(a, b, c, t):
    p = [(1-t)**2*a[k] + 2*(1-t)*t*b[k] + t*t*c[k] for k in (0, 1)]
    d = [2*(1-t)*(b[k]-a[k]) + 2*t*(c[k]-b[k]) for k in (0, 1)]
    n = math.hypot(*d) or 1
    return p, (d[0]/n, d[1]/n)

def shape(a, b, c, width, steps):
    """A band along a curve, width(t) wide."""
    left, right = [], []
    for k in range(steps + 1):
        t = k / steps
        (x, y), (dx, dy) = curve(a, b, c, t)
        w = width(t) / 2
        left.append((x - dy*w, y + dx*w))
        right.append((x + dy*w, y - dx*w))
    return "M" + "L".join(f"{x:.2f} {y:.2f}" for x, y in left + right[::-1]) + "Z"

def leaf(o, angle, length, hang, fat):
    dx, dy = math.cos(math.radians(angle)), -math.sin(math.radians(angle))
    bend = (o[0] + dx*length*.6, o[1] + dy*length*1.05 - length*.16)
    tip = (o[0] + dx*length, o[1] + dy*length*.75 + hang*length)
    return shape(o, bend, tip, lambda t: fat*length*math.sin(math.pi*t**.8)**.8 if 0 < t < 1 else 0, 24)

CROWN = (0.76, -10.45)
LEAVES = [(190, .90, .56), (161, 1.08, .30), (127, .98, .12), (53, .98, .12), (19, 1.08, .30), (-10, .90, .56)]

def palm(k=1.0):
    """k: how thick it is."""
    trunk = lambda t: k * (2.27 - .91*t**.8) * (1 + .5*(1-t/.12)**2 if t < .12 else 1)
    return shape((-3.03, 3.1), (-2.58, -4.55), CROWN, trunk, 30) + "".join(leaf(CROWN, a, 12.12*l, h, .19*k) for a, l, h in LEAVES)

SUN = 23.94   # its radius; it sets behind the song line, at a height of 1

# Bumpers: a cap on each shoulder, rising and dropping steeply onto the
# flat of the top edge (clear of the corner, so no slivers).
bl = on_body(23.4, True); br = on_body(37.8, True)
def cap(m):
    """Two exact curves: straight up from each foot, over a flat top."""
    a, b = (m*bl[0], bl[1]), (m*br[0], br[1])
    top = -33.9
    mid = (m*30.6, top)
    return [(a, (a[0], top + 1.3), (m*25.6, top), mid), (mid, (m*35.4, top), (b[0], top + 1.3), b)]
bump_r, bump_l = cap(1), cap(-1)


P = {
    "body": path(body, True),
    "bumpers": path(bump_r, False) + path(bump_l, False),
    "palm": palm(),
    "palm_bold": palm(1.35),
    **{f"song_{level}": smooth(points) for level, points in SONGS.items()},
}
# Everything over the calm part of the song: the sun and the palm end there.
SKY = smooth(CALM) + "L24 -60L-24 -60Z"

INK, PINK, ROSE, ORANGE, CORAL, BLUE = "#120c0d", "#ff3d7f", "#ff8fb4", "#ffb45e", "#ff7a62", "#19e6e0"
SUNSET = f'<linearGradient id="sun" gradientUnits="userSpaceOnUse" x1="0" y1="{1-SUN:g}" x2="0" y2="1">%s</linearGradient>'


def draw(d, colour, width, extra=""):
    return f'<path d="{d}" fill="none" stroke="{colour}" stroke-width="{width:.4g}" stroke-linecap="round" stroke-linejoin="round"{extra}/>'


def caps(colour, width):
    """The bumpers filled, so no slivers are left in them."""
    return draw(P["bumpers"], colour, width).replace('fill="none"', f'fill="{colour}"')


def halo(d, colour, width):
    """The wide, soft light around a neon tube."""
    return draw(d, colour, width*2.6, ' opacity=".55" filter="url(#wide)"')


def tube(d, colour, width, core):
    """A neon tube: a glow close to it, its colour, and its bright middle."""
    return draw(d, colour, width*1.3, ' opacity=".9" filter="url(#near)"') + draw(d, colour, width) + draw(d, core, width*.42, ' opacity=".92"')


def neon():
    """The whole logo in neon, for big sizes. The song's wide glow lies under
    the sun and the outline, so it doesn't turn their colours grey."""
    outline = lambda d, w: halo(d, PINK, w) + tube(d, PINK, w, ROSE)
    song = P["song_full"]
    return f"""<defs>
<filter id="wide" x="-40%" y="-150%" width="180%" height="400%"><feGaussianBlur stdDeviation="2.6"/></filter>
<filter id="near" x="-40%" y="-150%" width="180%" height="400%"><feGaussianBlur stdDeviation=".9"/></filter>
<clipPath id="sky"><path d="{SKY}"/></clipPath>
{SUNSET % f'<stop offset="0" stop-color="{ORANGE}"/><stop offset=".42" stop-color="{CORAL}"/><stop offset="1" stop-color="{PINK}"/>'}
</defs>
{outline(P["bumpers"], 2.6)}
<path d="{P["body"]}" fill="{INK}"/>
{halo(song, BLUE, 2.64)}
<g clip-path="url(#sky)"><circle cy="1" r="{SUN}" fill="url(#sun)"/><path d="{P["palm"]}" fill="{INK}"/></g>
{outline(P["body"], 2.8)}
{tube(song, BLUE, 2.64, "#fff")}"""


def flat(level, line, song, with_palm):
    """The logo without its glow, for small sizes."""
    tree = f'<path d="{P["palm_bold"]}" fill="{INK}"/>' if with_palm else ""
    sky = SKY if level != "tiny" else "M-24 1H24V-60H-24Z"
    return f"""<defs><clipPath id="sky"><path d="{sky}"/></clipPath>
{SUNSET % f'<stop offset="0" stop-color="{ORANGE}"/><stop offset="1" stop-color="{PINK}"/>'}</defs>
{caps(PINK, line)}
<g clip-path="url(#sky)"><circle cy="1" r="{SUN if with_palm else 20}" fill="url(#sun)"/>{tree}</g>
{draw(P["body"], PINK, line)}
{draw(P["song_" + level], BLUE, song)}"""


def write(name, svg):
    with open(name, "w") as f:
        f.write(svg)


# App icon on Apple's grid: an 824 px rounded square centred on 1024.
write("assets/icon.svg", f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
<rect x="100" y="100" width="824" height="824" rx="185" fill="{INK}"/>
<g transform="translate(512 516) scale(6.6)">{neon()}</g>
</svg>
""")

# The same icon for 32 px and smaller, where thin lines fade: bold version.
write("assets/icon-small.svg", f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
<rect x="100" y="100" width="824" height="824" rx="185" fill="{INK}"/>
<g transform="translate(512 516) scale(6.5)">{flat("tiny", 5.6, 5.6, False)}</g>
</svg>
""")

# In the app: about 34 px in the sidebar, 42 to 52 on saved pictures.
write("public/logo.svg", f"""<svg xmlns="http://www.w3.org/2000/svg" width="140" height="140" viewBox="-70 -70 140 140">
<rect x="-70" y="-70" width="140" height="140" rx="31" fill="{INK}"/>
<g transform="scale(1.1)">{flat("small", 4.2, 4, True)}</g>
</svg>
""")

# Menu bar: template images (black + transparency, macOS tints them), and in
# colour for Windows and Linux. The song runs through on each beat.
def tray(beat, line, sun, song):
    """The song keeps a clear gap around it, or it would melt into the rest."""
    gap = f'<mask id="gap"><rect x="-60" y="-60" width="120" height="120" fill="#fff"/>{draw(P["song_tiny"], "#000", 12.5)}</mask>' if beat else ""
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="-60 -60 120 120" width="36" height="36">
<defs>{gap}{SUNSET % f'<stop offset="0" stop-color="{ORANGE}"/><stop offset="1" stop-color="{PINK}"/>'}</defs>
<g{' mask="url(#gap)"' if beat else ""}>
{caps(line, 6)}
{draw(P["body"], line, 7)}
<path d="M-20 1A20 20 0 0 1 20 1Z" fill="{sun}"/>
</g>
{draw(P["song_tiny"], song, 6) if beat else ""}
</svg>
"""

for beat, name in ((False, "tray"), (True, "tray-pulse")):
    write(f"assets/{name}.svg", tray(beat, "#000", "#000", "#000"))
    write(f"assets/{name}-colour.svg", tray(beat, PINK, "url(#sun)", BLUE))
print("wrote assets/icon.svg, icon-small.svg, tray.svg, tray-pulse.svg, tray-colour.svg, tray-pulse-colour.svg and public/logo.svg")
