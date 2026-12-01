"""The PalmSong logo: a DualSense seen from the front with a song running
through it, peaking in each grip where the palms sit.

Builds the geometry (one smooth outline, bumper caps, seams that end on
the outline, a rounded touchpad and a smooth song line) and writes the
icon sources:

  assets/icon.svg        app icon (macOS grid: 824 px body on 1024)
  assets/icon-small.svg  the app icon for 32 px and below (bold)
  public/logo.svg        sidebar logo (bold, for its small size)
  assets/tray.svg        menu-bar template icon (silhouette)
  assets/tray-pulse.svg  menu-bar beat flash (song cut out of it)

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

# The seam between white wing and dark core: from the top edge beside the
# touchpad, down past it, curving out to the inside of the grip's foot.
top = on_body(20.6, True)
foot = on_body(38.6, False)
seam_r = [top, (21.4, -22), (22.0, -13), (24.6, -5), (29.4, 4.5), (33.4, 14), (36.4, 24), foot]
seams = [centripetal(seam_r, False), centripetal([(-x, y) for x, y in seam_r], False)]

# Touchpad: rounded trapezoid sitting just below the top edge.
pt, pb, hwt, hwb, r = -28.0, -11.8, 17.0, 14.0, 2.8
def pad_path():
    f = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")
    # Corners rounded with quadratic curves along each edge.
    pts = [(-hwt, pt), (hwt, pt), (hwb, pb), (-hwb, pb)]
    d = ""
    for i in range(4):
        a, b, c = pts[i-1], pts[i], pts[(i+1) % 4]
        la, lc = math.dist(a, b), math.dist(b, c)
        s = (b[0] + (a[0]-b[0])*r/la, b[1] + (a[1]-b[1])*r/la)
        e = (b[0] + (c[0]-b[0])*r/lc, b[1] + (c[1]-b[1])*r/lc)
        d += (f"M{f(s[0])} {f(s[1])}" if i == 0 else f"L{f(s[0])} {f(s[1])}") + f"Q{f(b[0])} {f(b[1])} {f(e[0])} {f(e[1])}"
    return d + "Z"

# The song: bass through the left grip (a few slow, broad swells), the
# melody through the right (quicker peaks of uneven height), a gentle
# swell between them. Each detail level keeps its peaks far enough apart
# not to merge at the size it's drawn: "full" for big icons, "small" for
# the sidebar, "tiny" for 32 px and below and the menu bar.
y0 = 1.0
SONGS = {
    # (bass extremes, melody extremes): (offset from grip centre, height)
    "full": ([(-7.5, -4), (-2.5, 8.5), (2.5, -9), (7.5, 4)],
             [(-8, -3), (-4.8, 7), (-1.6, -11.5), (1.6, 6), (4.8, -8.5), (8, 3)]),
    "small": ([(-6, -6), (0, 8.5), (6, -5)],
              [(-5.5, -4), (-1.5, -12), (2.5, 7), (6.5, -5)]),
    "tiny": ([(-4.5, -7), (4.5, 7)],
             [(-3, 5), (2, -12)]),
}

def song(level, centre=37.0):
    bass, melody = SONGS[level]
    pts = [(-62, y0), (-52, y0), (-centre - 10, y0)]
    pts += [(-centre + dx, y0 + a) for dx, a in bass]
    pts += [(-centre + 10, y0), (-24, y0)]
    if level != "tiny":
        pts += [(x, y0 + 2.2*math.sin((x+20)/40*3*math.pi) * math.sin((x+20)/40*math.pi)) for x in range(-20, 21, 4)]
    pts += [(24, y0), (centre - 10, y0)]
    pts += [(centre + dx, y0 + a) for dx, a in melody]
    pts += [(centre + 10, y0), (52, y0), (62, y0)]
    return centripetal(sorted(pts), False)

wave = song("full")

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
    "seams": path(seams[0], False) + path(seams[1], False),
    "pad": pad_path(),
    "wave": path(wave, False),
    "wave_small": path(song("small"), False),
    "wave_tiny": path(song("tiny"), False),
}

INK, CHERRY, CREAM = "#120c0d", "#ff3d7f", "#f4ecea"


def outline(line, song, k=1.0):
    """The drawn version: outline, caps, faint seams and pad, the song."""
    return f"""<g fill="none" stroke-linejoin="round" stroke-linecap="round">
<path d="{P['seams']}" stroke="{line}" stroke-width="{1.7*k:g}" stroke-opacity="0.45"/>
<path d="{P['pad']}" stroke="{line}" stroke-width="{1.9*k:g}" stroke-opacity="0.6"/>
<path d="{P['body']}" stroke="{line}" stroke-width="{3.2*k:g}"/>
<path d="{P['bumpers']}" stroke="{line}" stroke-width="{3.2*k:g}"/>
<path d="{P['wave']}" stroke="{song}" stroke-width="{2.1*k:g}"/>
</g>"""


def bold(fill, cut, cut_width, level="small"):
    """The filled version for small sizes: silhouette with the song cut out."""
    return f"""<g stroke-linejoin="round" stroke-linecap="round">
<path d="{P['bumpers']}" fill="none" stroke="{fill}" stroke-width="3.6"/>
<path d="{P['body']}" fill="{fill}"/>
<path d="{P['wave_' + level]}" fill="none" stroke="{cut}" stroke-width="{cut_width:g}"/>
</g>"""


def write(name, svg):
    with open(name, "w") as f:
        f.write(svg)


# App icon on Apple's grid: an 824 px rounded square centred on 1024.
write("assets/icon.svg", f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
<rect x="100" y="100" width="824" height="824" rx="185" fill="{INK}"/>
<g transform="translate(512 518) scale(6.1)">{outline(CHERRY, CREAM, 1.1)}</g>
</svg>
""")

# The same icon for 32 px and smaller, where thin lines fade: bold version.
write("assets/icon-small.svg", f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
<rect x="100" y="100" width="824" height="824" rx="185" fill="{INK}"/>
<g transform="translate(512 522) scale(6.4)">{bold(CHERRY, INK, 4.4, "tiny")}</g>
</svg>
""")

# Sidebar logo: shown at about 34 px, so the bold version.
write("public/logo.svg", f"""<svg xmlns="http://www.w3.org/2000/svg" width="140" height="140" viewBox="-70 -70 140 140">
<rect x="-70" y="-70" width="140" height="140" rx="31" fill="{INK}"/>
<g transform="translate(0 1.5) scale(1.06)">{bold(CHERRY, INK, 3.6, "small")}</g>
</svg>
""")

# Menu bar: template images (black + transparency, macOS tints them).
# The flash cuts the song out of the silhouette with a mask.
TRAY = 'viewBox="-54 -54 108 108" width="36" height="36"'
write("assets/tray.svg", f"""<svg xmlns="http://www.w3.org/2000/svg" {TRAY}>
<path d="{P['bumpers']}" fill="none" stroke="#000" stroke-width="4.5" stroke-linecap="round"/>
<path d="{P['body']}" fill="#000"/>
</svg>
""")
write("assets/tray-pulse.svg", f"""<svg xmlns="http://www.w3.org/2000/svg" {TRAY}>
<defs><mask id="m"><rect x="-54" y="-54" width="108" height="108" fill="#fff"/>
<path d="{P['wave_tiny']}" fill="none" stroke="#000" stroke-width="5.5" stroke-linejoin="round" stroke-linecap="round"/></mask></defs>
<g mask="url(#m)">
<path d="{P['bumpers']}" fill="none" stroke="#000" stroke-width="4.5" stroke-linecap="round"/>
<path d="{P['body']}" fill="#000"/>
</g>
</svg>
""")
print("wrote assets/icon.svg, assets/icon-small.svg, public/logo.svg, assets/tray.svg, assets/tray-pulse.svg")
