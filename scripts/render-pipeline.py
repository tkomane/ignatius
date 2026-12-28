#!/usr/bin/env python3
"""Draw the pictures of docs/operations/pipeline.md.

    scripts/render-pipeline.py            write the twelve files
    scripts/render-pipeline.py --check    exit 1 when a file on disk differs

Three pictures, each wide and narrow, light and dark:
docs/assets/pipeline/{overview,checks,release}-{wide,narrow}-{light,dark}.svg

The words and counts stand once, under "The facts", and every version of a picture reads
them there. They describe .github/workflows, so a change there may need one here. The
look follows scripts/render-banner.py: the same plaque, colours, type and projection.
In all three pictures a blue or teal block is a machine at work, and a terracotta one is
a decision that only the owner makes.

Standard library only, no network, and the same bytes on every run.
"""

from __future__ import annotations

import math
import sys
from pathlib import Path
from xml.sax.saxutils import escape

REPO_ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = REPO_ROOT / "docs" / "assets" / "pipeline"

# --- The facts -----------------------------------------------------------------------

# One stone for each job that a pull request starts: (group, what it asks, jobs).
# A job is (name, second line, the width of its stone in the wide picture).
CHECKS = [
    (
        "Does it work?",
        ["The test suite,", "on three systems"],
        [("Linux", "Ubuntu", 1), ("Windows", "console too", 1), ("macOS", "on Intel", 1)],
    ),
    (
        "With PostgreSQL?",
        ["The database tests,", "on a real server"],
        [
            ("14", "", 1),
            ("15", "", 1),
            ("16", "", 1),
            ("17", "", 1),
            ("18", "", 1),
            ("18", "Unix socket", 1.35),
        ],
    ),
    (
        "Is the code sound?",
        ["Style, the compiler,", "the release rules"],
        [
            ("Style", "format, lints, docs", 1.1),
            ("Rust 1.90", "oldest supported", 1.1),
            ("Lockfile", "and completions", 1),
            ("Release", "what it may hold", 1),
        ],
    ),
    (
        "Is it safe?",
        ["The code, what it uses", "and these checks"],
        [
            ("CodeQL", "Rust", 1),
            ("CodeQL", "Python", 1),
            ("CodeQL", "workflows", 1),
            ("Crates", "and licences", 1.15),
            ("Secrets", "all history", 1.05),
            ("Workflows", "are valid", 1.2),
            ("Workflows", "are secure", 1.2),
        ],
    ),
]
JOBS = sum(len(jobs) for _, _, jobs in CHECKS)

# The stations before a release.
STATIONS = [
    ("Pull request", [f"{JOBS} checks on Linux,", "Windows, macOS and", "PostgreSQL 14 to 18"]),
    ("main", [f"The same {JOBS} checks,", "on the merged result"]),
    ("Apple silicon", ["The owner's Mac tests", "the newest merge in a", "new virtual machine"]),
]
RELEASE = ("Release", ["Three signed archives,", "locked once public"])

# The layers of a release, from the ground up.
LAYERS = [
    "Tested once more",
    "Three archives built",
    "Each repeated twice",
    "Installed and run",
    "Signed separately",
    "Checked again",
]
PICKS = ["The owner picks", "the version"]
PUBLISHES = ["The owner publishes"]
WORK = "Machines test, build and sign."
HOLDS = "One red check holds the merge."
DECIDE = "The owner decides twice."

# A release from the first decision to the public files. Each act is (name, workflow,
# three steps), and each step (what it draws, name, text).
SYSTEMS = ["Linux", "Windows", "macOS"]
TARGETS = ["Linux and Windows x64,", "macOS arm64"]
ACTS = [
    ("Begin", "release.yml", [
        ("keystone", "The owner picks", ["A version tag", "that never moves"]),
        ("commit", "Source check", ["One commit,", "already on main"]),
        ("gate", "Complete gate", ["Linux tests,", "crates, secrets"]),
    ]),
    ("Build", "release.yml", [
        ("archives", "Three archives", ["Compiled with", "no build cache"]),
        ("repeats", "Two repeats of each", ["A pair must match", "to the byte"]),
        ("terminals", "Tried on each system", ["Installed, run", "and rolled back"]),
    ]),
    ("Sign", "release-sign.yml", [
        ("inspect", "Check", ["The very files", "that were built"]),
        ("seal", "Sign, apart", ["It runs no code", "of the project"]),
        ("inspect-sealed", "Confirm", ["Each signature", "fits its archive"]),
    ]),
    ("Publish", "release-publish.yml", [
        ("inspect-sealed", "Check again", ["Checksums,", "signatures, origin"]),
        ("keystone", "The owner publishes", ["No other account", "can start this"]),
        ("locked", "Public, and locked", ["Files and tag", "can't change"]),
    ]),
]

# --- The look ------------------------------------------------------------------------

SERIF = "'New York', 'Iowan Old Style', 'Apple Garamond', Baskerville, Georgia, 'Times New Roman', serif"
SANS = "ui-sans-serif, -apple-system, BlinkMacSystemFont, 'SF Pro Text', 'Inter', 'Helvetica Neue', system-ui, sans-serif"
MONO = "ui-monospace, 'SF Mono', Menlo, Consolas, monospace"

# A material is (top, left, right, lit edge, outline).
THEMES = {
    "light": {
        "ground": ("#FDFBF6", "#F5EFE3", "#EAE0CD"),
        "rim": "#B2A795",
        "tick": "#8F8475",
        "divider": "#C8BEAD",
        "ink": "#161311",
        "soft": "#4A423A",
        "accent": "#9A3115",
        "cool": "#25486B",
        "gold": "#B57828",
        "rail": "#7A6F61",
        "shadow": ("#262018", "0.16"),
        "machine": ("#557696", "#33526F", "#1D3549", "#9DB8D0", "#142230"),
        "stone": ("#F7F0E3", "#DDD0B9", "#C3B397", "#FFFFFF", "#8F8475"),
        "key": ("#DE8258", "#B04326", "#6F200D", "#F9CDB2", "#4A1407"),
        "wall": "#2D4A66",
        "screen": "#142230",
        "seal": "#3A2408",
        "engraved": "#FDFBF6",
        "engraved_soft": "#D9E4EE",
    },
    "dark": {
        "ground": ("#201C18", "#151310", "#0E0C0A"),
        "rim": "#544A40",
        "tick": "#6E6357",
        "divider": "#4A4239",
        "ink": "#FAF5EC",
        "soft": "#BDB3A6",
        "accent": "#E6825C",
        "cool": "#8EC5BC",
        "gold": "#E6BD6A",
        "rail": "#8A7D6F",
        "shadow": ("#040303", "0.55"),
        "machine": ("#6FA8A0", "#355F5A", "#1C3835", "#C4E6E0", "#0A0908"),
        "stone": ("#3A342E", "#28231F", "#181512", "#8C7F70", "#6E6357"),
        "key": ("#F2A67E", "#CF6843", "#82351D", "#FFF1DC", "#4B1A0C"),
        "wall": "#254642",
        "screen": "#0E1A19",
        "seal": "#3A2408",
        "engraved": "#FAF5EC",
        "engraved_soft": "#C9DEDA",
    },
}

COS_A = math.cos(math.radians(28.0))
SIN_A = math.sin(math.radians(28.0)) * 0.86


def num(value: float) -> str:
    return f"{value:.2f}".rstrip("0").rstrip(".")


def points(coords: list[tuple[float, float]]) -> str:
    return " ".join(f"{num(x)},{num(y)}" for x, y in coords)


class Plate:
    """One picture: a plaque, and what is drawn on it."""

    def __init__(self, name: str, theme: str, width: int, height: int, title: str, desc: str):
        self.id = f"{name}-{theme}"
        self.p = THEMES[theme]
        self.width, self.height = width, height
        self.title, self.desc = title, desc
        self.body: list[str] = []
        self.style = ""

    def add(self, markup: str) -> None:
        self.body.append(markup)

    # Text. `room` is the width that a line may take before it meets something else.
    def text(self, x, y, words, size, *, room, face=SANS, fill="ink", weight=400, anchor="start", track=0.0, italic=False, then=None):
        extra = f' letter-spacing="{num(track)}"' if track else ""
        extra += ' font-style="italic"' if italic else ""
        extra += f' text-anchor="{anchor}"' if anchor != "start" else ""
        # `then` is a second sentence on the same line, in another colour.
        tail = f'<tspan dx="{num(size * 0.3)}" fill="{self.p[then[1]]}">{escape(then[0])}</tspan>' if then else ""
        self.add(
            f'<text x="{num(x)}" y="{num(y)}" font-family="{face}" font-size="{num(size)}" '
            f'font-weight="{weight}"{extra} fill="{self.p[fill]}">{escape(words)}{tail}</text>'
        )

    def lines(self, x, y, words, size, *, step, **how):
        for index, line in enumerate(words):
            self.text(x, y + index * step, line, size, **how)

    def line(self, x1, y1, x2, y2, stroke, width=1.0, dash=""):
        extra = f' stroke-dasharray="{dash}"' if dash else ""
        self.add(
            f'<line x1="{num(x1)}" y1="{num(y1)}" x2="{num(x2)}" y2="{num(y2)}" '
            f'stroke="{self.p[stroke]}" stroke-width="{width}"{extra} />'
        )

    def chevron(self, x, y, turn=0):
        self.add(
            f'<path d="M -4 -5 L 2 0 L -4 5" transform="translate({num(x)} {num(y)}) rotate({turn})" fill="none" '
            f'stroke="{self.p["rail"]}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />'
        )

    def shadow(self, x, y, rx, ry):
        self.add(f'<ellipse cx="{num(x)}" cy="{num(y)}" rx="{num(rx)}" ry="{num(ry)}" fill="url(#shadow-{self.id})" />')

    # Solids, in the projection of the banner: +x front right, +y front left, +z up.
    @staticmethod
    def at(ox, oy, x, y, z):
        return (ox + (x - y) * COS_A, oy + (x + y) * SIN_A - z)

    def block(self, ox, oy, hx, hy, z0, z1, material, *, cx=0.0, cy=0.0, bevel=1.6, lit=0.9):
        """A block with a cut upper edge that catches the light."""
        top, left, right, spec, edge = self.p[material]
        b = bevel

        def q(x, y, z):
            return self.at(ox, oy, cx + x, cy + y, z)

        silhouette = [q(-hx, hy, z0), q(hx, hy, z0), q(hx, -hy, z0), q(hx, -hy, z1 - b), q(hx - b, -hy + b, z1),
                      q(-hx + b, -hy + b, z1), q(-hx + b, hy - b, z1), q(-hx, hy, z1 - b)]
        cap = [q(-hx + b, -hy + b, z1), q(hx - b, -hy + b, z1), q(hx - b, hy - b, z1), q(-hx + b, hy - b, z1)]
        self.add(f'<polygon points="{points(silhouette)}" fill="{left}" stroke="{edge}" stroke-width="0.8" stroke-linejoin="round" />')
        self.add(f'<polygon points="{points([q(hx, hy, z0), q(hx, -hy, z0), q(hx, -hy, z1 - b), q(hx, hy, z1 - b)])}" fill="{right}" />')
        self.add(f'<polygon points="{points(cap)}" fill="{top}" />')
        ridge = [q(-hx + b, hy - b, z1), q(hx - b, hy - b, z1), q(hx - b, -hy + b, z1)]
        self.add(f'<polyline points="{points(ridge)}" fill="none" stroke="{spec}" stroke-width="{lit}" stroke-linejoin="round" stroke-linecap="round" />')

    def tile(self, ox, oy, hx, hy, z, fill, *, cx=0.0, cy=0.0, stroke="none", width=0.8, dash=""):
        """A flat shape that lies on the plane z."""
        ring = [self.at(ox, oy, cx + x, cy + y, z) for x, y in ((-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy))]
        extra = f' stroke-dasharray="{dash}"' if dash else ""
        self.add(f'<polygon points="{points(ring)}" fill="{fill}" stroke="{stroke}" stroke-width="{width}"{extra} />')

    def spark(self, way: list[tuple[float, float]]):
        """A change on its way: it runs the path once and goes into the last stone.

        The picture is complete without it, so it shows only while it moves.
        """
        lengths = [0.0]
        for (x1, y1), (x2, y2) in zip(way, way[1:]):
            lengths.append(lengths[-1] + math.hypot(x2 - x1, y2 - y1))
        steps = " ".join(
            f"{num(94 * far / lengths[-1])}% {{ transform: translate({num(x)}px, {num(y)}px); opacity: 1; }}"
            for far, (x, y) in zip(lengths, way)
        )
        x, y = way[-1]
        self.style = f"""
    .spark {{ opacity: 0; animation: way 5s linear 0.4s 1; }}
    @keyframes way {{ {steps} 100% {{ transform: translate({num(x)}px, {num(y)}px); opacity: 0; }} }}
    @media (prefers-reduced-motion: reduce) {{ .spark {{ animation: none; }} }}
  """
        self.add(
            f'<g class="spark" opacity="0"><circle r="9" fill="{self.p["gold"]}" fill-opacity="0.25" />'
            f'<circle r="4" fill="{self.p["gold"]}" /></g>'
        )

    def svg(self) -> str:
        w, h, p, i = self.width, self.height, self.p, self.id
        corners = "".join(
            f'<path d="M {x} {y} h {dx} M {x} {y} v {dy}" />'
            for x, dx in ((26, 12), (w - 26, -12))
            for y, dy in ((26, 12), (h - 26, -12))
        )
        style = f"\n  <style>{self.style}</style>" if self.style else ""
        body = "\n  ".join(self.body)
        return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img" aria-labelledby="{i}-title {i}-desc">
  <title id="{i}-title">{escape(self.title)}</title>
  <desc id="{i}-desc">{escape(self.desc)}</desc>{style}
  <defs>
    <linearGradient id="ground-{i}" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{p['ground'][0]}" />
      <stop offset="52%" stop-color="{p['ground'][1]}" />
      <stop offset="100%" stop-color="{p['ground'][2]}" />
    </linearGradient>
    <radialGradient id="shadow-{i}">
      <stop offset="0%" stop-color="{p['shadow'][0]}" stop-opacity="{p['shadow'][1]}" />
      <stop offset="60%" stop-color="{p['shadow'][0]}" stop-opacity="{num(float(p['shadow'][1]) * 0.45)}" />
      <stop offset="100%" stop-color="{p['shadow'][0]}" stop-opacity="0" />
    </radialGradient>
  </defs>
  <rect x="6.5" y="6.5" width="{w - 13}" height="{h - 13}" rx="19.5" fill="url(#ground-{i})" stroke="{p['rim']}" />
  <g fill="none" stroke="{p['tick']}" stroke-linecap="round" stroke-opacity="0.72">{corners}</g>
  {body}
</svg>
"""


# --- 1. Overview ---------------------------------------------------------------------


def field(d: Plate, ox, oy, scale, merged):
    """The checks of one run: a block each, five by four. After the merge they are one."""
    s = scale
    d.shadow(ox, oy + 8 * s, 92 * s, 40 * s)
    d.block(ox, oy, 52 * s, 43 * s, 0, 9 * s, "stone")
    if merged:
        d.block(ox, oy, 45 * s, 36 * s, 9 * s, 27 * s, "machine")
        edge = d.p["machine"][3]
        for column in range(1, 5):
            x = (column - 2.5) * 18 * s
            a, b = d.at(ox, oy, x, -36 * s, 27 * s), d.at(ox, oy, x, 36 * s, 27 * s)
            d.add(f'<path d="M {num(a[0])} {num(a[1])} L {num(b[0])} {num(b[1])}" stroke="{edge}" stroke-width="0.8" stroke-opacity="0.75" />')
        for row in range(1, 4):
            y = (row - 2) * 18 * s
            a, b = d.at(ox, oy, -45 * s, y, 27 * s), d.at(ox, oy, 45 * s, y, 27 * s)
            d.add(f'<path d="M {num(a[0])} {num(a[1])} L {num(b[0])} {num(b[1])}" stroke="{edge}" stroke-width="0.8" stroke-opacity="0.75" />')
        return
    for row in range(4):
        for column in range(5):
            d.block(ox, oy, 6 * s, 6 * s, 9 * s, 21 * s, "machine",
                    cx=(column - 2) * 19 * s, cy=(row - 1.5) * 19 * s, bevel=1, lit=0.8)


def virtual_machine(d: Plate, ox, oy, scale):
    """The code of main inside a machine that exists for one test: only its edges."""
    s = scale
    d.shadow(ox, oy + 8 * s, 92 * s, 40 * s)
    d.block(ox, oy, 52 * s, 43 * s, 0, 9 * s, "stone")
    hx, hy, z0, z1 = 41 * s, 33 * s, 9 * s, 76 * s
    ink = d.p["cool"]

    def edge(a, b, faint=False):
        p, q = d.at(ox, oy, *a), d.at(ox, oy, *b)
        d.add(f'<path d="M {num(p[0])} {num(p[1])} L {num(q[0])} {num(q[1])}" stroke="{ink}" stroke-width="1.4" '
              f'stroke-dasharray="5 4" stroke-linecap="round"{" stroke-opacity=" + chr(34) + "0.45" + chr(34) if faint else ""} />')

    edge((-hx, -hy, z0), (-hx, -hy, z1), True)
    edge((-hx, -hy, z0), (hx, -hy, z0), True)
    edge((-hx, -hy, z0), (-hx, hy, z0), True)
    d.block(ox, oy, 25 * s, 20 * s, 9 * s, 29 * s, "machine")
    for a, b in (((-hx, hy), (hx, hy)), ((hx, hy), (hx, -hy))):
        edge((*a, z0), (*b, z0))
        edge((*a, z1), (*b, z1))
    edge((-hx, -hy, z1), (hx, -hy, z1))
    edge((-hx, -hy, z1), (-hx, hy, z1))
    for corner in ((-hx, hy), (hx, hy), (hx, -hy)):
        edge((*corner, z0), (*corner, z1))


def tower(d: Plate, ox, oy, scale, step, call_x, room, size):
    """A release: the owner's two decisions, and the machines' work between them."""
    s = scale
    half = 58 * s
    reach = 2 * half * COS_A
    thick = step * 0.62
    d.shadow(ox, oy + 10, reach * 1.12, reach * 0.5)

    def call(z, words, fill, number=""):
        y = oy - z
        d.line(ox + reach + 5, y, call_x - 10, y, fill if fill == "accent" else "tick", 1.1)
        weight = 650 if fill == "accent" else 400
        top = y + size * 0.35 - (len(words) - 1) * size * 0.62
        indent = 0
        if number:
            d.text(call_x, top, number, size, room=14, fill="cool", weight=600)
            indent = size * 1.25
        d.lines(call_x + indent, top, words, size, step=size * 1.24, room=room - indent, fill=fill if fill == "accent" else "ink", weight=weight)

    d.block(ox, oy, half * 1.06, half * 1.06, 0, thick, "key", lit=1.2)
    call(thick * 0.5, PICKS, "accent")
    for index, layer in enumerate(LAYERS):
        z = step * (index + 1) + step * 0.2
        d.block(ox, oy, half, half, z, z + thick, "machine", lit=1.1)
        call(z + thick * 0.5, [layer], "ink", str(index + 1))
    z = step * (len(LAYERS) + 1) + step * 0.2 - (step - thick)
    d.tile(ox, oy, 25 * s, 25 * s, z, d.p["machine"][4])
    d.block(ox, oy, 20 * s, 20 * s, z, z + 44 * s, "key", bevel=3 * s, lit=1.4)
    y = z + 28 * s
    d.line(ox + 40 * s * COS_A + 6, oy - y, call_x - 10, oy - y, "accent", 1.1)
    d.lines(call_x, oy - y + size * 0.35, PUBLISHES, size, step=size * 1.24, room=room, fill="accent", weight=650)


def overview(shape: str, theme: str) -> str:
    title = "From a change to a download"
    desc = (
        f"Four stations. A pull request passes {JOBS} checks on Linux, Windows, macOS and PostgreSQL 14 to 18. "
        f"On main the same {JOBS} checks run on the merged result. The owner's Mac tests the newest merge on "
        "Apple silicon in a new virtual machine. A release begins when the owner picks the version. Then machines "
        "test it once more, build three archives, repeat each build twice, install and run them, sign them in a "
        "separate job and check them again. It ends when the owner publishes."
    )
    if shape == "wide":
        d = Plate("overview-wide", theme, 1200, 610, title, desc)
        rail = 392
        d.lines(62, 112, ["From a change", "to a download"], 54, step=60, room=600, face=SERIF, weight=500, track=-0.9)
        d.text(64, 214, WORK, 22, room=600, face=SERIF, fill="soft", italic=True)
        d.text(64, 243, DECIDE, 22, room=600, face=SERIF, fill="accent", italic=True)
        d.line(64, rail, 760, rail, "rail", 1.6)
        d.add(f'<circle cx="64" cy="{rail}" r="3.5" fill="{d.p["rail"]}" />')
        d.spark([(64, rail), (764, rail)])
        for x in (252, 460, 672):
            d.chevron(x, rail)
        field(d, 150, rail, 1.0, False)
        field(d, 358, rail, 1.0, True)
        virtual_machine(d, 566, rail, 1.0)
        for x, (name, words) in zip((64, 272, 480), STATIONS):
            d.text(x, 490, name, 27, room=190, face=SERIF, weight=500)
            d.lines(x, 518, words, 16, step=22, room=204, fill="soft")
        tower(d, 830, rail, 1.0, 40, 962, 216, 17)
        d.text(728, 490, RELEASE[0], 27, room=200, face=SERIF, weight=500)
        d.lines(728, 518, RELEASE[1], 16, step=22, room=230, fill="soft")
        return d.svg()

    d = Plate("overview-narrow", theme, 390, 1084, title, desc)
    d.lines(30, 72, ["From a change", "to a download"], 38, step=43, room=330, face=SERIF, weight=500, track=-0.6)
    d.text(31, 150, WORK, 18, room=330, face=SERIF, fill="soft", italic=True)
    d.text(31, 174, DECIDE, 18, room=330, face=SERIF, fill="accent", italic=True)
    centre, first, step, ground = 101, 262, 150, 1014
    d.add(f'<path d="M {centre} 214 V 648 Q {centre} 662 {centre - 14} 662 H 38 Q 24 662 24 676 V {ground - 14} Q 24 {ground} 38 {ground} H 60" '
          f'fill="none" stroke="{d.p["rail"]}" stroke-width="1.6" />')
    d.add(f'<circle cx="{centre}" cy="214" r="3.5" fill="{d.p["rail"]}" />')
    d.spark([(centre, 214), (centre, 648), (centre - 14, 662), (38, 662), (24, 676), (24, ground - 14), (38, ground), (64, ground)])
    for y in (first + step * 0.5 + 6, first + step * 1.5 - 18):
        d.chevron(centre, y, 90)
    d.chevron(24, 860, 90)
    field(d, centre, first, 0.8, False)
    field(d, centre, first + step, 0.8, True)
    virtual_machine(d, centre, first + 2 * step, 0.8)
    for index, (name, words) in enumerate([*STATIONS, RELEASE]):
        y = first + index * step - (26 if index < 3 else 48)
        d.text(192, y, name, 25, room=176, face=SERIF, weight=500)
        d.lines(192, y + 25, words, 14.5, step=20, room=186, fill="soft")
    tower(d, centre, ground, 0.66, 36, 192, 186, 14.5)
    return d.svg()


# --- 2. Checks -----------------------------------------------------------------------


def course(d: Plate, x, y, width, height, jobs, *, lip, name, note, numeral):
    """A row of cut stones, one for each job, seen a little from above and from the right."""
    top, left, right, spec, edge = d.p["machine"]
    run = lip * 1.7
    face = d.p["wall"]
    d.add(f'<polygon points="{points([(x, y), (x + run, y - lip), (x + width + run, y - lip), (x + width, y)])}" fill="{top}" />')
    d.add(f'<polygon points="{points([(x + width, y), (x + width + run, y - lip), (x + width + run, y + height - lip), (x + width, y + height)])}" fill="{right}" />')
    d.add(f'<rect x="{num(x)}" y="{num(y)}" width="{num(width)}" height="{num(height)}" fill="{face}" />')
    d.add(f'<path d="M {num(x)} {num(y + 0.5)} H {num(x + width)} L {num(x + width + run)} {num(y - lip + 0.5)}" fill="none" stroke="{spec}" stroke-width="1" />')
    share = width / sum(job[2] for job in jobs)
    left_edge = x
    for index, (words, second, part) in enumerate(jobs):
        size = numeral if words.isdigit() else name
        middle = left_edge + share * part / 2
        if index:
            d.add(f'<path d="M {num(left_edge + run)} {num(y - lip)} L {num(left_edge)} {num(y)} V {num(y + height)}" fill="none" stroke="{edge}" stroke-width="1.4" />')
            d.add(f'<path d="M {num(left_edge + 1.4)} {num(y + 1)} V {num(y + height)}" fill="none" stroke="{spec}" stroke-width="0.7" stroke-opacity="0.5" />')
        room = share * part - 10
        if second:
            d.text(middle, y + height * 0.5 - 1, words, size, room=room, face=SERIF, fill="engraved", weight=500, anchor="middle")
            d.text(middle, y + height * 0.5 + note * 1.35, second, note, room=room, fill="engraved_soft", anchor="middle")
        else:
            d.text(middle, y + height * 0.5 + size * 0.34, words, size, room=room, face=SERIF, fill="engraved", weight=500, anchor="middle")
        left_edge += share * part


def checks(shape: str, theme: str) -> str:
    title = "What a change must pass"
    groups = " ".join(
        f"{question} {', '.join(f'{name} {second}'.strip() for name, second, _ in jobs)}." for question, _, jobs in CHECKS
    )
    desc = f"{JOBS} jobs run on every pull request to main, in four groups. {groups} {HOLDS}"
    if shape == "wide":
        d = Plate("checks-wide", theme, 1200, 690, title, desc)
        d.text(62, 104, title, 50, room=760, face=SERIF, weight=500, track=-0.9)
        d.text(64, 146, HOLDS, 22, room=700, face=SERIF, fill="soft", italic=True)
        d.text(1137, 118, str(JOBS), 76, room=110, face=SERIF, weight=500, anchor="end", fill="cool", track=-2)
        d.text(1137, 146, "jobs on every pull request to main", 16.5, room=420, anchor="end", fill="soft")
        for index, (question, says, jobs) in enumerate(CHECKS):
            y = 206 + index * 112
            d.text(64, y + 32, question, 24, room=237, face=SERIF, weight=500)
            d.lines(64, y + 57, says, 16, step=21, room=212, fill="soft")
            course(d, 306, y, 814, 88, jobs, lip=11, name=22, note=16, numeral=38)
        return d.svg()

    d = Plate("checks-narrow", theme, 390, 1096, title, desc)
    d.lines(30, 72, ["What a change", "must pass"], 37, step=43, room=300, face=SERIF, weight=500, track=-0.6)
    d.text(31, 148, HOLDS, 17, room=286, face=SERIF, fill="soft", italic=True)
    d.text(358, 117, str(JOBS), 46, room=70, face=SERIF, weight=500, anchor="end", fill="cool", track=-1.5)
    d.text(357, 148, "jobs", 15, room=50, anchor="end", fill="soft")
    y = 206
    for question, says, jobs in CHECKS:
        d.text(30, y, question, 23, room=330, face=SERIF, weight=500)
        d.text(30, y + 22, " ".join(says), 14.5, room=330, fill="soft")
        y += 46
        for row in rows_of(jobs):
            course(d, 30, y, 314, 62, [(name, second, 1) for name, second, _ in row], lip=8, name=18.5, note=14, numeral=28)
            y += 72
        y += 32
    return d.svg()


def rows_of(jobs):
    """The stones of one group, as rows that fit a phone: two or three to a row."""
    first = 3 if len(jobs) != 4 else 2
    rest = jobs[first:]
    per = 3 if len(rest) == 3 else 2
    return [jobs[:first], *(rest[i : i + per] for i in range(0, len(rest), per))]


# --- 3. Release ----------------------------------------------------------------------


def archive(d: Plate, x, y, s, sealed=False):
    """One archive: a parcel with a band around it, and a seal when it is signed."""
    hx, hy, tall = 21 * s, 17 * s, 27 * s
    d.shadow(x, y + 3 * s, 42 * s, 18 * s)
    d.block(x, y, hx, hy, 0, tall, "machine", lit=1)
    band = d.p["stone"][0] if d.p is THEMES["light"] else d.p["machine"][3]
    w = 3.2 * s
    d.add(f'<polygon points="{points([d.at(x, y, -w, -hy, tall), d.at(x, y, w, -hy, tall), d.at(x, y, w, hy, tall), d.at(x, y, w, hy, 0), d.at(x, y, -w, hy, 0), d.at(x, y, -w, hy, tall)])}" fill="{band}" fill-opacity="0.85" />')
    if sealed:
        cx, cy = d.at(x, y, 0, hy, tall * 0.52)
        d.add(f'<circle cx="{num(cx)}" cy="{num(cy)}" r="{num(7.5 * s)}" fill="{d.p["gold"]}" stroke="{d.p["machine"][4]}" stroke-width="1" />')
        tick(d, cx, cy, 0.62 * s, d.p["machine"][4])


def tick(d: Plate, x, y, s, stroke, width=2.0):
    d.add(f'<path d="M {num(x - 5 * s)} {num(y)} l {num(3.6 * s)} {num(4 * s)} l {num(6.6 * s)} {num(-8.4 * s)}" fill="none" '
          f'stroke="{stroke}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round" />')


def ghost(d: Plate, x, y, s):
    """A build that is made to be compared and never handed out: only its edges."""
    hx, hy, tall = 15 * s, 12 * s, 20 * s
    ink = d.p["cool"]
    outline = [d.at(x, y, *c) for c in ((-hx, hy, 0), (hx, hy, 0), (hx, -hy, 0), (hx, -hy, tall), (-hx, -hy, tall), (-hx, hy, tall))]
    inner = [d.at(x, y, *c) for c in ((-hx, hy, tall), (hx, hy, tall), (hx, -hy, tall))]
    foot = d.at(x, y, hx, hy, 0)
    d.add(f'<polygon points="{points(outline)}" fill="{d.p["ground"][1]}" stroke="{ink}" stroke-width="1.5" stroke-linejoin="round" />')
    d.add(f'<path d="M {" L ".join(f"{num(a)} {num(b)}" for a, b in inner)} M {num(inner[1][0])} {num(inner[1][1])} L {num(foot[0])} {num(foot[1])}" fill="none" stroke="{ink}" stroke-width="1.2" stroke-linejoin="round" />')


def terminal(d: Plate, x, y, s):
    """A terminal window that stands on the rail, with a prompt in it."""
    hx, hy, tall = 25 * s, 4 * s, 38 * s
    d.shadow(x, y + 3 * s, 40 * s, 16 * s)
    d.block(x, y, hx, hy, 0, tall, "machine", lit=1)

    def q(px, pz):
        return d.at(x, y, px * s, hy, pz * s)

    d.add(f'<polygon points="{points([q(-21, 5), q(21, 5), q(21, 29), q(-21, 29)])}" fill="{d.p["screen"]}" />')
    a, b, c = q(-15, 22), q(-8, 17), q(-15, 12)
    e, f = q(-3, 11.5), q(8, 11.5)
    d.add(f'<path d="M {num(a[0])} {num(a[1])} L {num(b[0])} {num(b[1])} L {num(c[0])} {num(c[1])} M {num(e[0])} {num(e[1])} L {num(f[0])} {num(f[1])}" '
          f'fill="none" stroke="{d.p["gold"]}" stroke-width="{num(2.2 * s)}" stroke-linecap="round" stroke-linejoin="round" />')


def brackets(d: Plate, x, y, w, h):
    """Something is looked at closely."""
    c = 9
    for sx in (-1, 1):
        for sy in (-1, 1):
            px, py = x + sx * w / 2, y + sy * h / 2
            d.add(f'<path d="M {num(px - sx * c)} {num(py)} H {num(px)} V {num(py - sy * c)}" fill="none" stroke="{d.p["cool"]}" '
                  f'stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />')


def draw_step(d: Plate, kind: str, x, y, s, spread):
    """What one step looks like, standing on the rail at y with its left side near x."""
    c = x + 38 * s
    if kind == "keystone":
        d.shadow(c, y + 4, 44 * s, 19 * s)
        d.block(c, y, 19 * s, 19 * s, 0, 36 * s, "key", bevel=3 * s, lit=1.4)
    elif kind == "commit":
        d.shadow(c, y + 4, 44 * s, 19 * s)
        d.block(c, y, 21 * s, 17 * s, 0, 12 * s, "machine", lit=1)
        brackets(d, c, y - 7 * s, 76 * s, 60 * s)
    elif kind == "gate":
        d.shadow(c, y + 4, 50 * s, 21 * s)
        for layer in range(4):
            d.block(c, y, 22 * s, 18 * s, layer * 11.5 * s, (layer * 11.5 + 8.8) * s, "machine", lit=1)
    elif kind in ("inspect", "inspect-sealed"):
        archive(d, c, y, 0.95 * s, sealed=kind == "inspect-sealed")
        brackets(d, c, y - 12 * s, 80 * s, 70 * s)
    elif kind == "locked":
        archive(d, c, y, 0.95 * s, sealed=True)
        lx, ly = c + 34 * s, y - 40 * s
        d.add(f'<path d="M {num(lx - 6 * s)} {num(ly)} v {num(-6 * s)} a {num(6 * s)} {num(6 * s)} 0 0 1 {num(12 * s)} 0 v {num(6 * s)}" fill="none" stroke="{d.p["ink"]}" stroke-width="2.4" />')
        d.add(f'<rect x="{num(lx - 10 * s)}" y="{num(ly)}" width="{num(20 * s)}" height="{num(15 * s)}" rx="2.5" fill="{d.p["ink"]}" />')
    elif kind == "seal":
        r = 29 * s
        cy = y - 14 * s
        ring = " ".join(
            f"{num(c + (r if i % 2 else r * 0.9) * math.cos(math.pi * i / 24))},{num(cy + (r if i % 2 else r * 0.9) * math.sin(math.pi * i / 24))}"
            for i in range(48)
        )
        d.add(f'<polygon points="{ring}" fill="{d.p["gold"]}" stroke="{d.p["seal"]}" stroke-width="1" stroke-linejoin="round" />')
        d.add(f'<circle cx="{num(c)}" cy="{num(cy)}" r="{num(r * 0.7)}" fill="none" stroke="{d.p["seal"]}" stroke-width="1.2" />')
        tick(d, c, cy + 1, 1.55 * s, d.p["seal"], 3.4 * s)
    else:
        for index, system in enumerate(SYSTEMS):
            c = x + (32 if spread else 38) * s + index * spread
            if kind == "archives":
                archive(d, c, y, s)
            elif kind == "terminals":
                terminal(d, c, y, s)
            else:
                ghost(d, c - 15 * s, y - 8 * s, s)
                ghost(d, c + 13 * s, y + 9 * s, s)


def release(shape: str, theme: str) -> str:
    title = "From a tag to a public file"
    acts = " ".join(
        f"{act}: " + " ".join(f"{name}. {' '.join(words)}." for _, name, words in steps) for act, _, steps in ACTS
    )
    desc = f"Four acts with three steps each. {acts} The archives are for {' '.join(TARGETS)}."
    if shape == "wide":
        d = Plate("release-wide", theme, 1200, 912, title, desc)
        d.text(62, 104, title, 50, room=800, face=SERIF, weight=500, track=-0.9)
        d.text(64, 146, WORK, 22, room=700, face=SERIF, fill="soft", italic=True, then=(DECIDE, "accent"))
        y = 178
        for act, workflow, steps in ACTS:
            tall = 210 if act == "Build" else 166
            d.line(64, y, 1137, y, "divider", 1)
            rail = y + 70
            d.text(64, rail + 4, act, 32, room=200, face=SERIF, weight=500)
            d.text(64, rail + 30, workflow, 15, room=210, face=MONO, fill="soft")
            if act == "Build":
                d.lines(64, rail + 68, TARGETS, 15, step=20, room=210, fill="soft")
            d.line(306, rail, 1137, rail, "rail", 1.6)
            d.chevron(1135, rail)
            for x, (kind, name, words) in zip((306, 594, 882), steps):
                draw_step(d, kind, x, rail, 1.0, 84)
                base = rail + 50
                if act == "Build":
                    for index, system in enumerate(SYSTEMS):
                        d.text(x + 32 + index * 84, base, system, 15, room=78, anchor="middle", fill="soft")
                    base += 36
                d.text(x, base, name, 22, room=262, face=SERIF, weight=500, fill="accent" if kind == "keystone" else "ink")
                d.text(x, base + 24, " ".join(words), 16.5, room=278, fill="soft")
            y += tall
        return d.svg()

    d = Plate("release-narrow", theme, 390, 1544, title, desc)
    d.lines(30, 72, ["From a tag", "to a public file"], 38, step=43, room=330, face=SERIF, weight=500, track=-0.6)
    d.text(31, 150, WORK, 18, room=330, face=SERIF, fill="soft", italic=True)
    d.text(31, 174, DECIDE, 18, room=330, face=SERIF, fill="accent", italic=True)
    y = 204
    for act, workflow, steps in ACTS:
        d.line(30, y, 360, y, "divider", 1)
        d.text(30, y + 37, act, 26, room=110, face=SERIF, weight=500)
        d.text(360, y + 35, workflow, 14, room=196, face=MONO, fill="soft", anchor="end")
        if act == "Build":
            d.text(30, y + 59, " ".join(TARGETS), 14.5, room=330, fill="soft")
            y += 16
        y += 64
        d.line(64, y + 40, 64, y + 210, "rail", 1.6)
        for kind, name, words in steps:
            draw_step(d, kind, 30, y + 40, 0.88, 0)
            d.text(140, y + 17, name, 20, room=222, face=SERIF, weight=500, fill="accent" if kind == "keystone" else "ink")
            d.lines(140, y + 38, words, 15, step=19, room=226, fill="soft")
            y += 86
        y += 4
    return d.svg()


PICTURES = {"overview": overview, "checks": checks, "release": release}


def render() -> dict[str, str]:
    return {
        f"{name}-{shape}-{theme}.svg": draw(shape, theme)
        for name, draw in PICTURES.items()
        for shape in ("wide", "narrow")
        for theme in ("light", "dark")
    }


def main() -> int:
    if sys.argv[1:] not in ([], ["--check"]):
        print(__doc__, file=sys.stderr)
        return 2
    stale = 0
    for name, markup in render().items():
        target = OUT_DIR / name
        if sys.argv[1:] == ["--check"]:
            if not target.is_file() or target.read_bytes() != markup.encode("utf-8"):
                print(f"{target.relative_to(REPO_ROOT)} differs. Run scripts/render-pipeline.py", file=sys.stderr)
                stale = 1
            continue
        OUT_DIR.mkdir(parents=True, exist_ok=True)
        target.write_bytes(markup.encode("utf-8"))
        print(f"wrote {target.relative_to(REPO_ROOT)}")
    return stale


if __name__ == "__main__":
    sys.exit(main())
