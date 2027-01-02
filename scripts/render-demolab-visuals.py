#!/usr/bin/env python3
"""Render subtractive, verified architectural visuals for Ignatius.

Zero-dependency Python 3 script. Parses real theme palettes directly from
src/ui/theme.rs, computes exact WCAG 2.1 contrast ratios across all four
surface tiers for all seven built-in themes, writes four standalone HTML+SVG
sources under docs/assets/visuals/, renders 2x Retina PNGs via headless
Google Chrome, and bundles docs/research/visual-architecture.html with
base64-inlined PNGs.
"""

from __future__ import annotations

import base64
import datetime as dt
import html
import pathlib
import re
import struct
import subprocess
import sys

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
THEME_RS = REPO_ROOT / "src" / "ui" / "theme.rs"
VISUALS_DIR = REPO_ROOT / "docs" / "assets" / "visuals"
RESEARCH_DIR = REPO_ROOT / "docs" / "research"
CHROME_BIN = pathlib.Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")

GROUND = "#FFFFFF"
INK = "#111111"
SECONDARY = "#575B5F"
MUTED_LINE = "#E6EAEE"
HAIRLINE = "#D8DCE0"
NEUTRAL_MID = "#7A8189"
ACCENT = "#9A3115"   # Ignatius Paper terracotta (primary focal accent)
ACCENT_2 = "#25486B" # Ignatius Paper Prussian slate blue (secondary series)

FONT_SANS = (
    '-apple-system, BlinkMacSystemFont, "Helvetica Neue", Helvetica, Arial, sans-serif'
)
FONT_MONO = (
    'ui-monospace, "SF Mono", SFMono-Regular, Menlo, Monaco, Consolas, monospace'
)

SURFACE_TOKENS = ("Surface", "SurfacePane", "SurfaceAlt", "SurfaceOverlay")
THEME_SPECS = (
    ("high_contrast", "high-contrast"),
    ("paper", "paper"),
    ("light", "light"),
    ("atelier", "atelier (default)"),
    ("dark", "dark"),
    ("field_industrial", "field-industrial"),
    ("material", "material"),
)

# Verified against https://www.postgresql.org/support/versioning/ and
# docs/support/compatibility.md (checked 2027-01-02).
PG_VERSIONS = [
    ("14", "14.25", "2021-09-30", "2026-11-12", "eol", "v0.1.0 best-effort"),
    ("15", "15.20", "2022-10-13", "2027-11-11", "both", "v0.1.0 and 0.2.0"),
    ("16", "16.16", "2023-09-14", "2028-11-09", "both", "v0.1.0 and 0.2.0"),
    ("17", "17.12", "2024-09-26", "2029-11-08", "both", "v0.1.0 and 0.2.0"),
    ("18", "18.7", "2025-09-25", "2030-11-14", "both", "v0.1.0 and 0.2.0"),
    ("19", "19.0", "2026-11-19", "2031-11-19", "next", "0.2.0 planned"),
]

TODAY = dt.date(2027, 1, 2)

BANNED_WORDS = (
    "seamless",
    "elevate",
    "reimagined",
    "next-gen",
    "unleash",
    "supercharge",
)


def parse_theme_palettes(path: pathlib.Path) -> tuple[list[str], dict[str, dict[str, tuple[int, int, int]]]]:
    text = path.read_text(encoding="utf-8")

    enum_match = re.search(r"pub enum Token\s*\{(.*?)\n\}", text, re.S)
    if not enum_match:
        raise RuntimeError("Could not find pub enum Token in theme.rs")
    all_tokens = [
        line.strip().rstrip(",")
        for line in enum_match.group(1).splitlines()
        if re.fullmatch(r"[A-Za-z][A-Za-z0-9]*,", line.strip())
    ]
    if len(all_tokens) != 24:
        raise RuntimeError(f"Expected 24 Token variants, found {len(all_tokens)}")

    palettes: dict[str, dict[str, tuple[int, int, int]]] = {}
    for fn_name, _label in THEME_SPECS:
        fn_match = re.search(
            rf"const fn {re.escape(fn_name)}\(token: Token\) -> Rgb\s*\{{(.*?)\n\}}",
            text,
            re.S,
        )
        if not fn_match:
            raise RuntimeError(f"Could not find const fn {fn_name} in theme.rs")
        body = fn_match.group(1)
        match_start = body.find("match token {")
        if match_start == -1:
            raise RuntimeError(f"No match token block in {fn_name}")
        match_body = body[match_start:]
        colors: dict[str, tuple[int, int, int]] = {}
        arm_re = re.compile(
            r"((?:Token::[A-Za-z0-9_]+\s*\|\s*)*Token::[A-Za-z0-9_]+)\s*=>\s*\{?\s*"
            r"Rgb\(\s*0x([0-9a-fA-F]{2})\s*,\s*0x([0-9a-fA-F]{2})\s*,\s*0x([0-9a-fA-F]{2})\s*\)",
            re.S,
        )
        for m in arm_re.finditer(match_body):
            tokens = re.findall(r"Token::([A-Za-z0-9_]+)", m.group(1))
            rgb = (int(m.group(2), 16), int(m.group(3), 16), int(m.group(4), 16))
            for tok in tokens:
                colors[tok] = rgb

        missing = [t for t in all_tokens if t not in colors]
        if missing:
            raise RuntimeError(f"Theme {fn_name} missing tokens: {missing}")
        palettes[fn_name] = colors

    return all_tokens, palettes


def rgb_hex(rgb: tuple[int, int, int]) -> str:
    return f"#{rgb[0]:02X}{rgb[1]:02X}{rgb[2]:02X}"


def wcag_luminance(rgb: tuple[int, int, int]) -> float:
    # Matches Rgb::luminance in src/ui/theme.rs exactly.
    def channel(val: int) -> float:
        v = val / 255.0
        if v <= 0.03928:
            return v / 12.92
        return ((v + 0.055) / 1.055) ** 2.4

    return 0.2126 * channel(rgb[0]) + 0.7152 * channel(rgb[1]) + 0.0722 * channel(rgb[2])


def wcag_contrast(a: tuple[int, int, int], b: tuple[int, int, int]) -> float:
    la, lb = wcag_luminance(a), wcag_luminance(b)
    light, dark = (la, lb) if la > lb else (lb, la)
    return (light + 0.05) / (dark + 0.05)


def compute_contrast_stats(
    all_tokens: list[str], palettes: dict[str, dict[str, tuple[int, int, int]]]
) -> dict[str, dict[str, dict[str, object]]]:
    fg_tokens = [t for t in all_tokens if t not in SURFACE_TOKENS and t != "Border"]
    stats: dict[str, dict[str, dict[str, object]]] = {}
    for fn_name, _label in THEME_SPECS:
        pal = palettes[fn_name]
        stats[fn_name] = {}
        for surf in SURFACE_TOKENS:
            s_rgb = pal[surf]
            ratios = [(tok, wcag_contrast(pal[tok], s_rgb)) for tok in fg_tokens]
            min_tok, min_ratio = min(ratios, key=lambda x: x[1])
            max_tok, max_ratio = max(ratios, key=lambda x: x[1])
            text_ratio = wcag_contrast(pal["Text"], s_rgb)
            border_ratio = wcag_contrast(pal["Border"], s_rgb)
            stats[fn_name][surf] = {
                "min_tok": min_tok,
                "min": min_ratio,
                "max_tok": max_tok,
                "max": max_ratio,
                "text": text_ratio,
                "border": border_ratio,
                "surface_hex": rgb_hex(s_rgb),
                "text_hex": rgb_hex(pal["Text"]),
                "focus_hex": rgb_hex(pal["Focus"]),
            }
    return stats


def esc(text: str) -> str:
    return html.escape(text, quote=True)


def check_clean_text(content: str, label: str) -> None:
    if "\u2014" in content or "\u2013" in content:
        raise RuntimeError(f"Unicode em/en dash found in {label}")
    low = content.lower()
    for word in BANNED_WORDS:
        if re.search(rf"\b{re.escape(word)}\b", low):
            raise RuntimeError(f"Banned word '{word}' found in {label}")


def page_shell(title: str, width: int, height: int, svg_inner: str) -> str:
    doc = f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>{esc(title)}</title>
<style>
  html, body {{
    margin: 0;
    padding: 0;
    width: {width}px;
    height: {height}px;
    background: {GROUND};
    color: {INK};
    overflow: hidden;
    font-family: {FONT_SANS};
    font-variant-numeric: tabular-nums;
    -webkit-font-smoothing: antialiased;
  }}
  svg {{
    display: block;
    width: {width}px;
    height: {height}px;
  }}
  .sans {{ font-family: {FONT_SANS}; font-variant-numeric: tabular-nums; }}
  .mono {{ font-family: {FONT_MONO}; font-variant-numeric: tabular-nums; }}
  .halo {{
    paint-order: stroke;
    stroke: {GROUND};
    stroke-width: 7px;
    stroke-linejoin: round;
  }}
</style>
</head>
<body>
<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-label="{esc(title)}">
  <rect x="0" y="0" width="{width}" height="{height}" fill="{GROUND}"/>
  {svg_inner}
</svg>
</body>
</html>
"""
    check_clean_text(doc, title)
    return doc


def defs_arrows() -> str:
    return f"""
  <defs>
    <marker id="arr-ink" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
      <path d="M 1 1.5 L 8.5 5 L 1 8.5" fill="none" stroke="{INK}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </marker>
    <marker id="arr-sec" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
      <path d="M 1 1.5 L 8.5 5 L 1 8.5" fill="none" stroke="{SECONDARY}" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>
    </marker>
    <marker id="arr-acc" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse">
      <path d="M 1 1.5 L 8.5 5 L 1 8.5" fill="none" stroke="{ACCENT}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </marker>
  </defs>"""


def build_01_execution_safety_pipeline() -> tuple[int, int, str]:
    w, h = 1200, 560
    heading = "Execution safety pipeline from key press to server confirmation"

    # Five horizontal pipeline nodes plus focal outcome column on the right.
    # Unboxed layout: open white canvas, quiet hairlines, crisp spine + nodes.
    spine_y = 200
    xs = [102, 268, 434, 600, 766]  # centers of stages 1..5
    bus_x = 842
    out_x = 876  # left edge of outcome column (324px clear width to 1200px)

    stages = [
        (
            xs[0],
            "Input",
            [("Key press, resize,", "sans", INK), ("signal, or async reply", "sans", INK)],
            [("Emits ", "sans", SECONDARY), ("Message", "mono", INK)],
            "No blocking on UI",
        ),
        (
            xs[1],
            "Pure reducer",
            [("update(&mut Model,", "mono", INK), ("  Message)", "mono", INK)],
            [("Returns ", "sans", SECONDARY), ("Vec<Effect>", "mono", INK)],
            "No I/O, no clock, no lock",
        ),
        (
            xs[2],
            "Effect executor",
            [("Async worker off", "sans", INK), ("the render path", "sans", INK)],
            [("Tracks generation", "sans", SECONDARY)],
            "Zero implicit retry or replay",
        ),
        (
            xs[3],
            "Advisory guard",
            [("Lexer + ", "sans", INK), ("classify()", "mono", INK)],
            [("Read, Write, Structural,", "sans", SECONDARY), ("EndsSession, Destructive", "sans", SECONDARY)],
            "Not a security boundary",
        ),
        (
            xs[4],
            "PostgreSQL",
            [("Wire protocol over", "sans", INK), ("tokio-postgres", "mono", INK)],
            [("Dedicated cancel socket", "sans", SECONDARY)],
            "Read-only objects session",
        ),
    ]

    parts: list[str] = [
        defs_arrows(),
        f'<text x="48" y="54" class="sans" font-size="22" font-weight="600" letter-spacing="-0.02em" fill="{INK}">{esc(heading)}</text>',
        f'<line x1="48" y1="74" x2="{w - 48}" y2="74" stroke="{HAIRLINE}" stroke-width="1"/>',
    ]

    # Quiet vertical column dividers between stages (open bottom, no box borders)
    for div_x in (185, 351, 517, 683, 858):
        parts.append(
            f'<line x1="{div_x}" y1="114" x2="{div_x}" y2="394" stroke="{MUTED_LINE}" stroke-width="1"/>'
        )

    # Horizontal spine connecting stages 1..5
    for i in range(4):
        x1 = xs[i] + 10
        x2 = xs[i + 1] - 12
        parts.append(
            f'<line x1="{x1}" y1="{spine_y}" x2="{x2}" y2="{spine_y}" stroke="{INK}" stroke-width="1.5" marker-end="url(#arr-ink)"/>'
        )

    # Draw each stage cleanly around spine_y
    for idx, (cx, title, line1, sub, note) in enumerate(stages):
        dot_fill = ACCENT if idx == 3 else INK
        parts.append(f'<circle cx="{cx}" cy="{spine_y}" r="5.5" fill="{dot_fill}"/>')
        parts.append(
            f'<text x="{cx}" y="{spine_y - 34}" text-anchor="middle" class="sans" font-size="14.5" font-weight="600" fill="{INK}">{esc(title)}</text>'
        )

        # Primary detail below node
        if idx == 1:
            parts.append(
                f'<text x="{cx}" y="{spine_y + 34}" text-anchor="middle" class="mono" font-size="11.5" fill="{INK}">update(&amp;mut Model,</text>'
            )
            parts.append(
                f'<text x="{cx}" y="{spine_y + 50}" text-anchor="middle" class="mono" font-size="11.5" fill="{INK}">Message)</text>'
            )
            parts.append(
                f'<text x="{cx}" y="{spine_y + 78}" text-anchor="middle" class="sans" font-size="12" fill="{SECONDARY}">Returns <tspan class="mono" font-size="11" fill="{INK}">Vec&lt;Effect&gt;</tspan></text>'
            )
        elif idx == 3:
            parts.append(
                f'<text x="{cx}" y="{spine_y + 34}" text-anchor="middle" class="sans" font-size="12.5" fill="{INK}">Lexer + <tspan class="mono" font-size="11.5">classify()</tspan></text>'
            )
            parts.append(
                f'<text x="{cx}" y="{spine_y + 52}" text-anchor="middle" class="mono" font-size="10.8" fill="{ACCENT}">[PROD]</text>'
            )
            parts.append(
                f'<text x="{cx}" y="{spine_y + 78}" text-anchor="middle" class="sans" font-size="11.5" fill="{SECONDARY}">Read, Write, Structural,</text>'
            )
            parts.append(
                f'<text x="{cx}" y="{spine_y + 94}" text-anchor="middle" class="sans" font-size="11.5" fill="{SECONDARY}">EndsSession, Destructive</text>'
            )
        elif idx == 4:
            parts.append(
                f'<text x="{cx}" y="{spine_y + 34}" text-anchor="middle" class="sans" font-size="12.5" fill="{INK}">Wire protocol via</text>'
            )
            parts.append(
                f'<text x="{cx}" y="{spine_y + 51}" text-anchor="middle" class="mono" font-size="11.5" fill="{INK}">tokio-postgres</text>'
            )
            parts.append(
                f'<text x="{cx}" y="{spine_y + 78}" text-anchor="middle" class="sans" font-size="11.5" fill="{SECONDARY}">Dedicated cancel socket</text>'
            )
            parts.append(
                f'<text x="{cx}" y="{spine_y + 94}" text-anchor="middle" class="sans" font-size="11.5" fill="{SECONDARY}">PG enforces permissions</text>'
            )
        else:
            parts.append(
                f'<text x="{cx}" y="{spine_y + 34}" text-anchor="middle" class="{line1[0][1]}" font-size="12.5" fill="{line1[0][2]}">{esc(line1[0][0])}</text>'
            )
            parts.append(
                f'<text x="{cx}" y="{spine_y + 51}" text-anchor="middle" class="{line1[1][1]}" font-size="12.5" fill="{line1[1][2]}">{esc(line1[1][0])}</text>'
            )
            if idx == 0:
                parts.append(
                    f'<text x="{cx}" y="{spine_y + 78}" text-anchor="middle" class="sans" font-size="12" fill="{SECONDARY}">Emits <tspan class="mono" font-size="11" fill="{INK}">Message</tspan></text>'
                )
            else:
                parts.append(
                    f'<text x="{cx}" y="{spine_y + 78}" text-anchor="middle" class="sans" font-size="11.5" fill="{SECONDARY}">Checks connection</text>'
                )
                parts.append(
                    f'<text x="{cx}" y="{spine_y + 94}" text-anchor="middle" class="sans" font-size="11.5" fill="{SECONDARY}">generation and job ID</text>'
                )

        # Quiet invariant note aligned near bottom of column
        parts.append(
            f'<line x1="{cx - 60}" y1="336" x2="{cx + 60}" y2="336" stroke="{HAIRLINE}" stroke-width="1"/>'
        )
        note_color = ACCENT if idx == 3 else SECONDARY
        parts.append(
            f'<text x="{cx}" y="356" text-anchor="middle" class="sans" font-size="11.5" fill="{note_color}">{esc(note)}</text>'
        )

    # Secondary annotation above stage 4 about typed confirmation
    parts.append(
        f'<text x="{xs[3]}" y="128" text-anchor="middle" class="sans" font-size="11.5" fill="{SECONDARY}">Typed confirm for Destructive</text>'
    )
    parts.append(
        f'<line x1="{xs[3]}" y1="136" x2="{xs[3]}" y2="154" stroke="{HAIRLINE}" stroke-width="1"/>'
    )

    # Stage 6: Branching truthful outcomes from PostgreSQL node
    parts.append(
        f'<text x="{out_x}" y="118" class="sans" font-size="14.5" font-weight="600" fill="{ACCENT}">Truthful outcome</text>'
    )

    outcomes = [
        (164, "Cancel pending", "Cancellation requested", "Wait for server reply"),
        (244, "Server confirmed", "Query cancelled by server", "Matching job ID required"),
        (324, "Socket dropped", "Connection lost - query outcome unknown", "No retry; prior result kept"),
    ]
    # Vertical bus from PostgreSQL spine
    parts.append(
        f'<line x1="{xs[4] + 8}" y1="{spine_y}" x2="{bus_x}" y2="{spine_y}" stroke="{INK}" stroke-width="1.5"/>'
    )
    parts.append(
        f'<line x1="{bus_x}" y1="164" x2="{bus_x}" y2="324" stroke="{ACCENT}" stroke-width="1.4"/>'
    )
    for oy, label, status, detail in outcomes:
        parts.append(
            f'<line x1="{bus_x}" y1="{oy}" x2="{out_x - 10}" y2="{oy}" stroke="{ACCENT}" stroke-width="1.4" marker-end="url(#arr-acc)"/>'
        )
        parts.append(
            f'<text x="{out_x}" y="{oy - 10}" class="sans" font-size="11" font-weight="600" fill="{SECONDARY}">{esc(label)}</text>'
        )
        # Keep status line comfortably clear of right edge
        fs = 11.8 if len(status) > 30 else 12.4
        parts.append(
            f'<text x="{out_x}" y="{oy + 7}" class="sans" font-size="{fs}" font-weight="600" fill="{INK}">"{esc(status)}"</text>'
        )
        parts.append(
            f'<text x="{out_x}" y="{oy + 24}" class="sans" font-size="11" fill="{SECONDARY}">{esc(detail)}</text>'
        )
        if oy < 324:
            parts.append(
                f'<line x1="{out_x}" y1="{oy + 40}" x2="{w - 48}" y2="{oy + 40}" stroke="{MUTED_LINE}" stroke-width="1"/>'
            )

    # Bottom return loop: PostgreSQL -> Input -> pure render
    loop_y = 442
    parts.append(
        f'<path d="M {xs[4]} 380 L {xs[4]} {loop_y} L {xs[0]} {loop_y} L {xs[0]} 382" fill="none" stroke="{SECONDARY}" stroke-width="1.3" stroke-dasharray="5 4" marker-end="url(#arr-sec)"/>'
    )
    parts.append(
        f'<text x="{(xs[0] + xs[4]) / 2}" y="{loop_y + 4}" text-anchor="middle" class="sans halo" font-size="12" fill="{SECONDARY}">New <tspan class="mono" font-size="11" fill="{INK}">Message</tspan> returns to reducer; stale job IDs and old connection generations are discarded</text>'
    )

    # Pure render callout hanging cleanly from Pure reducer
    parts.append(
        f'<line x1="{xs[1]}" y1="376" x2="{xs[1]}" y2="494" stroke="{HAIRLINE}" stroke-width="1.2" marker-end="url(#arr-sec)"/>'
    )
    parts.append(
        f'<text x="{xs[1]}" y="514" text-anchor="middle" class="sans" font-size="12" fill="{INK}"><tspan class="mono" font-size="11.5">render(&amp;Model)</tspan> draws frame</text>'
    )
    parts.append(
        f'<text x="{xs[1]}" y="531" text-anchor="middle" class="sans" font-size="11" fill="{SECONDARY}">Pure function of state; colour always supplementary to words</text>'
    )

    # Exit code note on right bottom
    parts.append(
        f'<text x="{w - 48}" y="514" text-anchor="end" class="sans" font-size="11.5" fill="{SECONDARY}">CLI exit code for cancelled statement: <tspan class="mono" fill="{INK}">8</tspan>  |  Query error: <tspan class="mono" fill="{INK}">7</tspan>  |  Connection error: <tspan class="mono" fill="{INK}">4</tspan></text>'
    )

    return w, h, page_shell(heading, w, h, "\n  ".join(parts))


def build_02_tls_and_credential_boundary() -> tuple[int, int, str]:
    w, h = 1200, 600
    heading = "Transport encryption, credential routes, and single redaction boundary"

    # Three open vertical zones separated by thin dashed vertical trust boundaries
    b1 = 368  # Host routes -> Ignatius process
    b2 = 776  # Ignatius process -> Network TLS boundary

    parts: list[str] = [
        defs_arrows(),
        f'<text x="48" y="54" class="sans" font-size="22" font-weight="600" letter-spacing="-0.02em" fill="{INK}">{esc(heading)}</text>',
        f'<line x1="48" y1="74" x2="{w - 48}" y2="74" stroke="{HAIRLINE}" stroke-width="1"/>',
        # Zone headers
        f'<text x="48" y="110" class="sans" font-size="14" font-weight="600" fill="{INK}">User-owned host routes</text>',
        f'<text x="{b1 + 26}" y="110" class="sans" font-size="14" font-weight="600" fill="{INK}">Ignatius process</text>',
        f'<text x="{b1 + 148}" y="110" class="mono" font-size="11" fill="{SECONDARY}">unsafe_code = "deny"</text>',
        f'<text x="{b2 + 26}" y="110" class="sans" font-size="14" font-weight="600" fill="{ACCENT}">TLS boundary and PostgreSQL</text>',
        # Vertical trust boundaries
        f'<line x1="{b1}" y1="96" x2="{b1}" y2="516" stroke="{HAIRLINE}" stroke-width="1.2" stroke-dasharray="4 4"/>',
        f'<line x1="{b2}" y1="96" x2="{b2}" y2="516" stroke="{ACCENT}" stroke-width="1.5" stroke-dasharray="5 4"/>',
    ]

    # Left zone: 5 actual credential routes (NO OS keyring!)
    routes = [
        (164, "Connection URI / keyword", "Explicit password in string"),
        (216, "PGPASSWORD", "Environment variable; warns if set"),
        (268, ".pgpass file", "Refused if readable by others (0600)"),
        (320, "Masked terminal prompt", "TTY-only; dropped after connect"),
        (372, "Cloud CLI token provider", "az, aws, gcloud, or custom; no shell"),
    ]
    funnel_x = b1 + 66
    funnel_y = 268
    for ry, label, note in routes:
        parts.append(
            f'<text x="48" y="{ry - 4}" class="sans" font-size="12.5" font-weight="600" fill="{INK}">{esc(label)}</text>'
        )
        parts.append(
            f'<text x="48" y="{ry + 12}" class="sans" font-size="11" fill="{SECONDARY}">{esc(note)}</text>'
        )
        # Clean converging hairline into SecretString
        parts.append(
            f'<path d="M 304 {ry - 1} L 336 {ry - 1} L 336 {funnel_y} L {funnel_x - 10} {funnel_y}" fill="none" stroke="{SECONDARY}" stroke-width="1.15"/>'
        )
    parts.append(
        f'<line x1="336" y1="{funnel_y}" x2="{funnel_x - 8}" y2="{funnel_y}" stroke="{INK}" stroke-width="1.4" marker-end="url(#arr-ink)"/>'
    )

    # Explicit ADR-0011 note on left
    parts.append(
        f'<line x1="48" y1="422" x2="332" y2="422" stroke="{MUTED_LINE}" stroke-width="1"/>'
    )
    parts.append(
        f'<text x="48" y="446" class="sans" font-size="12" font-weight="600" fill="{INK}">No OS keyring (ADR-0011)</text>'
    )
    parts.append(
        f'<text x="48" y="464" class="sans" font-size="11" fill="{SECONDARY}">OS credential store rejected to avoid</text>'
    )
    parts.append(
        f'<text x="48" y="480" class="sans" font-size="11" fill="{SECONDARY}">a second store alongside .pgpass.</text>'
    )
    parts.append(
        f'<text x="48" y="496" class="sans" font-size="11" fill="{SECONDARY}">Profiles refuse password keys outright.</text>'
    )

    # Center zone: SecretString -> single diagnostics::redaction -> 3 sinks
    # Also cloud CLI TLS-first arrow annotation
    mid_cx = (b1 + b2) // 2
    parts.append(
        f'<circle cx="{funnel_x}" cy="{funnel_y}" r="5.5" fill="{INK}"/>'
    )
    parts.append(
        f'<text x="{funnel_x + 14}" y="{funnel_y - 10}" class="mono" font-size="12" font-weight="600" fill="{INK}">secrecy::SecretString</text>'
    )
    parts.append(
        f'<text x="{funnel_x + 14}" y="{funnel_y + 8}" class="sans" font-size="11.5" fill="{SECONDARY}">Prints &lt;hidden&gt;; best-effort zeroize on drop</text>'
    )
    parts.append(
        f'<text x="{funnel_x + 14}" y="{funnel_y + 24}" class="sans" font-size="11" fill="{SECONDARY}">Never in config, logs, history, or argv</text>'
    )

    # Arrow from SecretString down to single diagnostics::redaction gate
    red_y = 376
    parts.append(
        f'<line x1="{funnel_x}" y1="{funnel_y + 8}" x2="{funnel_x}" y2="{red_y - 10}" stroke="{INK}" stroke-width="1.3" marker-end="url(#arr-ink)"/>'
    )
    parts.append(
        f'<circle cx="{funnel_x}" cy="{red_y}" r="5.5" fill="{ACCENT}"/>'
    )
    parts.append(
        f'<text x="{funnel_x + 14}" y="{red_y - 8}" class="mono" font-size="12" font-weight="600" fill="{ACCENT}">diagnostics::redaction</text>'
    )
    parts.append(
        f'<text x="{funnel_x + 14}" y="{red_y + 9}" class="sans" font-size="11.5" fill="{INK}">Single redaction path -&gt; <tspan class="mono" font-size="11">[redacted]</tspan></text>'
    )
    parts.append(
        f'<text x="{funnel_x + 14}" y="{red_y + 25}" class="sans" font-size="11" fill="{SECONDARY}">URIs, libpq keywords, Auth headers, Bearer tokens</text>'
    )

    # Outbound sinks below redaction
    sinks = [
        (444, "Diagnostics / stderr"),
        (466, "Opt-in log (IGNATIUS_LOG, no SQL/rows)"),
        (488, "History (0600, no rows, secret-filtered)"),
    ]
    for sy, slabel in sinks:
        parts.append(
            f'<path d="M {funnel_x} {red_y + 7} L {funnel_x} {sy - 4} L {funnel_x + 16} {sy - 4}" fill="none" stroke="{SECONDARY}" stroke-width="1.1"/>'
        )
        parts.append(
            f'<circle cx="{funnel_x + 19}" cy="{sy - 4}" r="2.2" fill="{SECONDARY}"/>'
        )
        parts.append(
            f'<text x="{funnel_x + 28}" y="{sy}" class="sans" font-size="11.5" fill="{SECONDARY}">{esc(slabel)}</text>'
        )

    # Note at top of center zone about cloud token rule
    parts.append(
        f'<text x="{b1 + 26}" y="156" class="sans" font-size="11.5" fill="{SECONDARY}">Memory policy</text>'
    )
    parts.append(
        f'<text x="{b1 + 26}" y="176" class="sans" font-size="12" fill="{INK}">Result rows stay in memory only</text>'
    )
    parts.append(
        f'<text x="{b1 + 26}" y="193" class="sans" font-size="11" fill="{SECONDARY}">Persisted only by explicit export (.partial)</text>'
    )
    parts.append(
        f'<text x="{b1 + 26}" y="214" class="sans" font-size="11" fill="{SECONDARY}">Cloud tokens require TLS before CLI launch</text>'
    )
    parts.append(
        f'<line x1="{b1 + 26}" y1="230" x2="{b2 - 26}" y2="230" stroke="{MUTED_LINE}" stroke-width="1"/>'
    )

    # Arrow across TLS boundary from SecretString -> right zone
    parts.append(
        f'<line x1="{mid_cx + 124}" y1="{funnel_y}" x2="{b2 + 18}" y2="{funnel_y}" stroke="{ACCENT}" stroke-width="1.5" marker-end="url(#arr-acc)"/>'
    )
    parts.append(
        f'<text x="{b2}" y="{funnel_y - 16}" text-anchor="middle" class="sans halo" font-size="10.5" font-weight="600" fill="{ACCENT}">TLS 1.3</text>'
    )

    # Right zone: TLS stack & server
    rx = b2 + 26
    tls_items = [
        (164, "Default policy", "Remote hosts: sslmode=verify-full", "Loopback and Unix sockets: prefer"),
        (228, "Crypto and trust stack", "rustls 0.23.49 + aws-lc-rs", "rustls-platform-verifier or sslrootcert"),
        (292, "Post-quantum named group", "X25519MLKEM768 offered first (TLS 1.3)", "Classical fallback; certs stay classical"),
        (356, "Truthful read-back", "KeyExchangeObserver + pg_stat_ssl", "Shown as PQ only when server negotiated it"),
        (420, "No downgrade rule", "TLS failure never retries in cleartext", "Exit code 6 on TLS policy failure"),
        (484, "PostgreSQL server", "All server strings treated as untrusted", "Escaped before display; no silent replay"),
    ]
    for ty, title, line_a, line_b in tls_items:
        is_hard = title == "No downgrade rule"
        t_col = ACCENT if is_hard else INK
        parts.append(
            f'<text x="{rx}" y="{ty - 6}" class="sans" font-size="12.5" font-weight="600" fill="{t_col}">{esc(title)}</text>'
        )
        # Use mono for technical token line on lines 1..3
        is_mono_a = title in ("Default policy", "Crypto and trust stack", "Post-quantum named group", "Truthful read-back")
        parts.append(
            f'<text x="{rx}" y="{ty + 11}" class="{"mono" if is_mono_a else "sans"}" font-size="{"10.8" if is_mono_a else "11.5"}" fill="{INK}">{esc(line_a)}</text>'
        )
        parts.append(
            f'<text x="{rx}" y="{ty + 27}" class="sans" font-size="11" fill="{SECONDARY}">{esc(line_b)}</text>'
        )
        if ty < 484:
            parts.append(
                f'<line x1="{rx}" y1="{ty + 39}" x2="{w - 48}" y2="{ty + 39}" stroke="{MUTED_LINE}" stroke-width="1"/>'
            )

    # Bottom quiet invariant strip (hairline separated, zero pills/boxes)
    parts.append(
        f'<line x1="48" y1="538" x2="{w - 48}" y2="538" stroke="{HAIRLINE}" stroke-width="1"/>'
    )
    parts.append(
        f'<text x="48" y="562" class="sans" font-size="12" fill="{SECONDARY}">Hard invariants:  <tspan fill="{INK}">Zero telemetry</tspan>  |  <tspan fill="{INK}">Zero update checks</tspan>  |  <tspan fill="{INK}">Zero query upload</tspan>  |  <tspan fill="{INK}">Zero background token cache</tspan></text>'
    )
    parts.append(
        f'<text x="{w - 48}" y="562" text-anchor="end" class="sans" font-size="11.5" fill="{SECONDARY}">Supported TLS modes: <tspan class="mono" fill="{INK}">disable, prefer, require, verify-ca, verify-full</tspan></text>'
    )

    return w, h, page_shell(heading, w, h, "\n  ".join(parts))


def build_03_theme_contrast_matrix(
    stats: dict[str, dict[str, dict[str, object]]]
) -> tuple[int, int, str]:
    w, h = 1200, 620
    heading = "WCAG 2.1 contrast span across all seven built-in themes and four surface tiers"

    parts: list[str] = [
        f'<text x="48" y="54" class="sans" font-size="22" font-weight="600" letter-spacing="-0.02em" fill="{INK}">{esc(heading)}</text>',
        f'<line x1="48" y1="74" x2="{w - 48}" y2="74" stroke="{HAIRLINE}" stroke-width="1"/>',
    ]

    # Inline quiet legend right beneath heading (generous spacing, zero overlap)
    ly = 104
    parts.append(f'<circle cx="54" cy="{ly - 4}" r="4.5" fill="{ACCENT}"/>')
    parts.append(
        f'<text x="65" y="{ly}" class="sans" font-size="12" fill="{SECONDARY}">Lowest non-border token (19 checked)</text>'
    )
    parts.append(f'<circle cx="348" cy="{ly - 4}" r="4.5" fill="{INK}"/>')
    parts.append(
        f'<text x="359" y="{ly}" class="sans" font-size="12" fill="{SECONDARY}">Primary <tspan class="mono" font-size="11" fill="{INK}">Text</tspan> token</text>'
    )
    parts.append(
        f'<line x1="510" y1="{ly - 4}" x2="532" y2="{ly - 4}" stroke="{ACCENT}" stroke-width="1.3" stroke-dasharray="3 2"/>'
    )
    parts.append(
        f'<text x="539" y="{ly}" class="sans" font-size="12" fill="{SECONDARY}">4.5:1 built-in floor (AA)</text>'
    )
    parts.append(
        f'<line x1="726" y1="{ly - 4}" x2="748" y2="{ly - 4}" stroke="{ACCENT_2}" stroke-width="1.3" stroke-dasharray="3 2"/>'
    )
    parts.append(
        f'<text x="755" y="{ly}" class="sans" font-size="12" fill="{SECONDARY}">7.0:1 <tspan class="mono" font-size="11" fill="{INK}">high-contrast</tspan> floor (AAA)</text>'
    )

    # 4 aligned small-multiple panels side by side
    label_w = 186
    left_margin = 48
    panel_gap = 26
    panel_w = int((w - 48 - left_margin - label_w - 3 * panel_gap) / 4)  # ~222px each
    top_y = 152
    row_h = 56
    chart_bottom = top_y + row_h * len(THEME_SPECS) - 10
    max_ratio = 22.0

    def x_for(panel_x: float, ratio: float) -> float:
        return panel_x + (ratio / max_ratio) * panel_w

    # Column headings and vertical reference lines
    for p_idx, surf in enumerate(SURFACE_TOKENS):
        px = left_margin + label_w + p_idx * (panel_w + panel_gap)
        parts.append(
            f'<text x="{px}" y="136" class="mono" font-size="12" font-weight="600" fill="{INK}">{esc(surf)}</text>'
        )
        # Subtle axis baseline
        parts.append(
            f'<line x1="{px}" y1="{chart_bottom + 6}" x2="{px + panel_w}" y2="{chart_bottom + 6}" stroke="{HAIRLINE}" stroke-width="1"/>'
        )
        # Ticks: 0, 7, 14, 21
        for tick in (0, 7, 14, 21):
            tx = x_for(px, float(tick))
            if tick in (0, 14, 21):
                parts.append(
                    f'<line x1="{tx:.1f}" y1="146" x2="{tx:.1f}" y2="{chart_bottom + 6}" stroke="{MUTED_LINE}" stroke-width="1"/>'
                )
            parts.append(
                f'<text x="{tx:.1f}" y="{chart_bottom + 22}" text-anchor="middle" class="sans" font-size="10.5" fill="{SECONDARY}">{tick}</text>'
            )

        # Reference threshold lines: 4.5:1 and 7.0:1
        x45 = x_for(px, 4.5)
        x70 = x_for(px, 7.0)
        parts.append(
            f'<line x1="{x45:.1f}" y1="146" x2="{x45:.1f}" y2="{chart_bottom + 6}" stroke="{ACCENT}" stroke-width="1.2" stroke-dasharray="3 3"/>'
        )
        parts.append(
            f'<line x1="{x70:.1f}" y1="146" x2="{x70:.1f}" y2="{chart_bottom + 6}" stroke="{ACCENT_2}" stroke-width="1.2" stroke-dasharray="3 3"/>'
        )
        parts.append(
            f'<text x="{x45:.1f}" y="{chart_bottom + 36}" text-anchor="middle" class="sans" font-size="9.5" fill="{ACCENT}">4.5</text>'
        )
        parts.append(
            f'<text x="{x70:.1f}" y="{chart_bottom + 36}" text-anchor="middle" class="sans" font-size="9.5" fill="{ACCENT_2}">7</text>'
        )

    # Theme rows
    for r_idx, (fn_name, display_name) in enumerate(THEME_SPECS):
        ry = top_y + r_idx * row_h + 24
        base = stats[fn_name]["Surface"]
        s_hex = str(base["surface_hex"])
        t_hex = str(base["text_hex"])
        f_hex = str(base["focus_hex"])

        # Subtle row separator
        if r_idx > 0:
            parts.append(
                f'<line x1="48" y1="{ry - 28}" x2="{w - 48}" y2="{ry - 28}" stroke="{MUTED_LINE}" stroke-width="1"/>'
            )

        # Swatch showing actual theme Surface + Text + Focus bar
        parts.append(
            f'<rect x="48" y="{ry - 10}" width="18" height="18" fill="{s_hex}" stroke="{HAIRLINE}" stroke-width="1"/>'
        )
        parts.append(f'<circle cx="57" cy="{ry - 1}" r="3.2" fill="{t_hex}"/>')
        parts.append(f'<rect x="48" y="{ry + 5}" width="18" height="3" fill="{f_hex}"/>')

        parts.append(
            f'<text x="76" y="{ry - 1}" class="sans" font-size="12.5" font-weight="600" fill="{INK}">{esc(display_name)}</text>'
        )
        parts.append(
            f'<text x="76" y="{ry + 14}" class="mono" font-size="10" fill="{SECONDARY}">{esc(s_hex)} / {esc(t_hex)}</text>'
        )

        # Plot range bar and dots across all 4 surfaces
        for p_idx, surf in enumerate(SURFACE_TOKENS):
            px = left_margin + label_w + p_idx * (panel_w + panel_gap)
            cell = stats[fn_name][surf]
            min_v = float(cell["min"])
            text_v = float(cell["text"])
            x_min = x_for(px, min_v)
            x_txt = x_for(px, text_v)

            # Horizontal span line from min non-border to Text
            parts.append(
                f'<line x1="{x_min:.1f}" y1="{ry}" x2="{x_txt:.1f}" y2="{ry}" stroke="{HAIRLINE}" stroke-width="3.2" stroke-linecap="round"/>'
            )
            # Min dot
            parts.append(
                f'<circle cx="{x_min:.1f}" cy="{ry}" r="4.2" fill="{ACCENT}"/>'
            )
            # Text dot
            parts.append(
                f'<circle cx="{x_txt:.1f}" cy="{ry}" r="4.2" fill="{INK}"/>'
            )

            # Non-overlapping numeric labels placed above the dots, haloed
            min_lbl = f"{min_v:.2f}"
            txt_lbl = f"{text_v:.2f}"
            # Put min label above-left if close to text dot, else centered above dot
            min_anchor = "end" if (x_txt - x_min) < 38 else "middle"
            min_lx = x_min - 4 if min_anchor == "end" else x_min
            txt_anchor = "start" if (x_txt - x_min) < 38 else "middle"
            txt_lx = x_txt + 4 if txt_anchor == "start" else x_txt
            # Prevent right edge clipping near 21:1
            if txt_lx > px + panel_w - 2 and txt_anchor == "start":
                txt_anchor = "end"
                txt_lx = x_txt
                min_lx = x_min - 2

            parts.append(
                f'<text x="{min_lx:.1f}" y="{ry - 10}" text-anchor="{min_anchor}" class="sans halo" font-size="10.5" fill="{ACCENT}">{min_lbl}</text>'
            )
            parts.append(
                f'<text x="{txt_lx:.1f}" y="{ry - 10}" text-anchor="{txt_anchor}" class="sans halo" font-size="10.5" font-weight="600" fill="{INK}">{txt_lbl}</text>'
            )
            # Quiet token name for lowest-contrast token under min dot (haloed over dashed rules)
            parts.append(
                f'<text x="{x_min:.1f}" y="{ry + 17}" text-anchor="middle" class="sans halo" font-size="9" fill="{SECONDARY}">{esc(str(cell["min_tok"]).replace("Syntax", "Syn."))}</text>'
            )

    # Bottom summary statement computed dynamically
    global_min = min(
        float(stats[fn][s]["min"])
        for fn, _ in THEME_SPECS
        for s in SURFACE_TOKENS
    )
    hc_min = min(
        float(stats["high_contrast"][s]["min"])
        for s in SURFACE_TOKENS
    )
    parts.append(
        f'<text x="48" y="{h - 24}" class="sans" font-size="11.5" fill="{SECONDARY}">Computed directly from <tspan class="mono" fill="{INK}">src/ui/theme.rs</tspan> RGB values. Lowest ratio across all 7 themes x 4 surfaces: <tspan font-weight="600" fill="{INK}">{global_min:.2f}:1</tspan> (minimum required: 4.50:1). <tspan class="mono" fill="{INK}">high-contrast</tspan> minimum: <tspan font-weight="600" fill="{INK}">{hc_min:.2f}:1</tspan> (minimum required: 7.00:1).</text>'
    )

    return w, h, page_shell(heading, w, h, "\n  ".join(parts))


def date_to_year_frac(iso: str) -> float:
    d = dt.date.fromisoformat(iso)
    year_start = dt.date(d.year, 1, 1)
    next_year = dt.date(d.year + 1, 1, 1)
    return d.year + (d - year_start).days / (next_year - year_start).days


def short_month_year(iso: str) -> str:
    d = dt.date.fromisoformat(iso)
    return d.strftime("%b %Y")


def build_04_postgresql_support_window() -> tuple[int, int, str]:
    w, h = 1200, 500
    heading = "PostgreSQL 14 through 19 lifecycle mapped to Ignatius release windows"

    x0 = 152
    x1 = 996
    min_year = 2021.5
    max_year = 2032.2

    def x_for(year_frac: float) -> float:
        return x0 + (year_frac - min_year) / (max_year - min_year) * (x1 - x0)

    parts: list[str] = [
        f'<text x="48" y="54" class="sans" font-size="22" font-weight="600" letter-spacing="-0.02em" fill="{INK}">{esc(heading)}</text>',
        f'<line x1="48" y1="74" x2="{w - 48}" y2="74" stroke="{HAIRLINE}" stroke-width="1"/>',
    ]

    # Single-line flat legend (generous horizontal breathing room)
    ly = 104
    parts.append(f'<rect x="48" y="{ly - 8}" width="16" height="8" fill="{ACCENT}"/>')
    parts.append(
        f'<text x="70" y="{ly}" class="sans" font-size="12" fill="{SECONDARY}">Ignatius <tspan class="mono" font-size="11" fill="{INK}">v0.1.0</tspan> declared &amp; CI-tested (PG 14-18)</text>'
    )
    parts.append(f'<rect x="408" y="{ly - 8}" width="16" height="8" fill="{ACCENT_2}"/>')
    parts.append(
        f'<text x="430" y="{ly}" class="sans" font-size="12" fill="{SECONDARY}">Ignatius <tspan class="mono" font-size="11" fill="{INK}">0.2.0</tspan> planned (PG 15-19)</text>'
    )
    parts.append(f'<rect x="688" y="{ly - 8}" width="16" height="8" fill="#BFC6CE"/>')
    parts.append(
        f'<text x="710" y="{ly}" class="sans" font-size="12" fill="{SECONDARY}">Upstream EOL reached (PG 14: 12 Nov 2026)</text>'
    )

    top_y = 152
    row_h = 48
    chart_bottom = top_y + len(PG_VERSIONS) * row_h

    # Yearly vertical hairlines (2022..2032)
    for yr in range(2022, 2033):
        tx = x_for(float(yr))
        parts.append(
            f'<line x1="{tx:.1f}" y1="138" x2="{tx:.1f}" y2="{chart_bottom}" stroke="{MUTED_LINE}" stroke-width="1"/>'
        )
        parts.append(
            f'<text x="{tx:.1f}" y="{chart_bottom + 20}" text-anchor="middle" class="sans" font-size="11.5" fill="{SECONDARY}">{yr}</text>'
        )

    # Bottom axis baseline
    parts.append(
        f'<line x1="{x0}" y1="{chart_bottom}" x2="{x1}" y2="{chart_bottom}" stroke="{HAIRLINE}" stroke-width="1"/>'
    )

    # Today vertical dashed rule drawn BEFORE bar labels so halos always mask it cleanly
    today_x = x_for(date_to_year_frac(TODAY.isoformat()))
    parts.append(
        f'<line x1="{today_x:.1f}" y1="128" x2="{today_x:.1f}" y2="{chart_bottom}" stroke="{INK}" stroke-width="1.4" stroke-dasharray="4 3"/>'
    )
    parts.append(
        f'<circle cx="{today_x:.1f}" cy="128" r="3.2" fill="{INK}"/>'
    )
    parts.append(
        f'<text x="{today_x:.1f}" y="122" text-anchor="middle" class="sans halo" font-size="10.5" font-weight="600" fill="{INK}">Today: 2 Jan 2027</text>'
    )

    # Draw PG bars
    for idx, (major, minor, start_iso, end_iso, bucket, ignatius_label) in enumerate(PG_VERSIONS):
        ry = top_y + idx * row_h + 22
        sx = x_for(date_to_year_frac(start_iso))
        ex = x_for(date_to_year_frac(end_iso))
        bw = max(ex - sx, 4.0)

        # Row divider
        if idx > 0:
            parts.append(
                f'<line x1="48" y1="{ry - 24}" x2="{w - 48}" y2="{ry - 24}" stroke="{MUTED_LINE}" stroke-width="1"/>'
            )

        # Left label
        parts.append(
            f'<text x="48" y="{ry + 1}" class="sans" font-size="13.5" font-weight="600" fill="{INK}">PostgreSQL {major}</text>'
        )
        parts.append(
            f'<text x="48" y="{ry + 16}" class="sans" font-size="10.5" fill="{SECONDARY}">Latest minor {minor}</text>'
        )

        # Main upstream lifecycle bar split into v0.1.0 / 0.2.0 bands cleanly
        if bucket == "eol":
            parts.append(
                f'<rect x="{sx:.1f}" y="{ry - 9}" width="{bw:.1f}" height="18" fill="#BFC6CE"/>'
            )
            # Thin terracotta top stripe showing v0.1.0 best-effort coverage
            parts.append(
                f'<rect x="{sx:.1f}" y="{ry - 9}" width="{bw:.1f}" height="4" fill="{ACCENT}"/>'
            )
        elif bucket == "both":
            # Full bar in slate blue (0.2.0 planned continuation), top half terracotta (v0.1.0 active)
            parts.append(
                f'<rect x="{sx:.1f}" y="{ry - 9}" width="{bw:.1f}" height="9" fill="{ACCENT}"/>'
            )
            parts.append(
                f'<rect x="{sx:.1f}" y="{ry}" width="{bw:.1f}" height="9" fill="{ACCENT_2}"/>'
            )
        else:
            parts.append(
                f'<rect x="{sx:.1f}" y="{ry - 9}" width="{bw:.1f}" height="18" fill="{ACCENT_2}"/>'
            )

        # Re-draw Today hairline segment lightly across each bar body? Only faint dashed tick for visual continuity
        if sx <= today_x <= ex:
            parts.append(
                f'<line x1="{today_x:.1f}" y1="{ry - 9}" x2="{today_x:.1f}" y2="{ry + 9}" stroke="{GROUND}" stroke-width="1.5" stroke-dasharray="2 2"/>'
            )

        # Endpoint date labels directly on bars/margins with clean white halo
        start_lbl = short_month_year(start_iso)
        end_lbl = short_month_year(end_iso)
        # On PG 19, shift Nov 2026 slightly left so it doesn't sit directly on the Today marker
        start_anchor = "end" if major == "19" else "start"
        start_lx = sx - 4 if major == "19" else sx
        parts.append(
            f'<text x="{start_lx:.1f}" y="{ry - 14}" text-anchor="{start_anchor}" class="sans halo" font-size="10" fill="{SECONDARY}">{start_lbl}</text>'
        )
        parts.append(
            f'<text x="{ex:.1f}" y="{ry - 14}" text-anchor="end" class="sans halo" font-size="10" fill="{SECONDARY}">{end_lbl}</text>'
        )

        # Right status column
        status_col = SECONDARY if bucket == "eol" else (ACCENT_2 if bucket == "next" else INK)
        parts.append(
            f'<text x="1020" y="{ry + 4}" class="sans" font-size="12" font-weight="600" fill="{status_col}">{esc(ignatius_label)}</text>'
        )
        if bucket == "eol":
            parts.append(
                f'<text x="1020" y="{ry + 18}" class="sans" font-size="10" fill="{SECONDARY}">Dropped in 0.2.0</text>'
            )
        elif bucket == "next":
            parts.append(
                f'<text x="1020" y="{ry + 18}" class="sans" font-size="10" fill="{SECONDARY}">Pending CI fixtures</text>'
            )

    # Right column heading
    parts.append(
        f'<text x="1020" y="136" class="sans" font-size="11.5" font-weight="600" fill="{SECONDARY}">Ignatius window</text>'
    )

    # Clean bottom note
    parts.append(
        f'<text x="48" y="{h - 18}" class="sans" font-size="11.5" fill="{SECONDARY}">Current repo build: <tspan class="mono" fill="{INK}">0.1.0-rc.5</tspan> (no packaged release yet). All five majors 14-18 are digest-pinned and tested in CI; 0.2.0 shifts the window to 15-19.</text>'
    )

    return w, h, page_shell(heading, w, h, "\n  ".join(parts))


def render_png(html_path: pathlib.Path, png_path: pathlib.Path, width: int, height: int) -> tuple[int, int]:
    if not CHROME_BIN.exists():
        raise RuntimeError(f"Google Chrome not found at {CHROME_BIN}")
    cmd = [
        str(CHROME_BIN),
        "--headless=new",
        "--disable-gpu",
        "--no-sandbox",
        "--force-device-scale-factor=2",
        f"--window-size={width},{height}",
        "--hide-scrollbars",
        f"--screenshot={png_path}",
        html_path.resolve().as_uri(),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if res.returncode != 0 or not png_path.exists():
        raise RuntimeError(
            f"Chrome render failed for {html_path.name}: rc={res.returncode}\n{res.stderr}"
        )
    data = png_path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise RuntimeError(f"{png_path} is not a valid PNG")
    pw, ph = struct.unpack(">II", data[16:24])
    return pw, ph


def build_report_markdown(
    stats: dict[str, dict[str, dict[str, object]]],
    all_tokens: list[str],
) -> str:
    rows: list[str] = []
    for fn_name, label in THEME_SPECS:
        cells = []
        for surf in SURFACE_TOKENS:
            c = stats[fn_name][surf]
            cells.append(f"{c['min']:.2f}:1 ({c['min_tok']}) / {c['text']:.2f}:1")
        rows.append(f"| `{label}` | " + " | ".join(cells) + " |")
    contrast_table = "\n".join(rows)

    pg_rows = "\n".join(
        f"| PostgreSQL {maj} | `{minor}` | {start} | {end} | {lbl} |"
        for maj, minor, start, end, _b, lbl in PG_VERSIONS
    )

    md = f"""# Ignatius visual architecture

Four subtractive engineering diagrams grounded directly in the `ignatius-demolab` source tree (`0.1.0-rc.5` on `origin/main`). Each PNG is rendered at 2x scale from standalone HTML and inline SVG by [`scripts/render-demolab-visuals.py`](../../scripts/render-demolab-visuals.py).

## Execution safety pipeline

![Execution safety pipeline from key press to server confirmation](../assets/visuals/01_execution_safety_pipeline.png)

*Sources: `docs/architecture/runtime-state.md`, `docs/architecture/containers-and-components.md`, `src/query/classify.rs`, `src/exit_code.rs`, `docs/architecture/decisions/0005-statement-boundaries.md`.*

## TLS and credential boundary

![Transport encryption, credential routes, and single redaction boundary](../assets/visuals/02_tls_and_credential_boundary.png)

*Sources: `src/postgres/tls.rs`, `src/diagnostics/redaction.rs`, `Cargo.toml`, `docs/security/data-handling.md`, `docs/support/compatibility.md`, `docs/architecture/decisions/0004-tls-and-trust.md`, `0007-secret-handling.md`, `0011-credential-store.md`, `0012-enterprise-authentication-without-libpq.md`.*

Note on credentials: ADR-0011 explicitly rejects an OS credential store (`keyring`). Ignatius reads credentials from connection URIs or keyword strings, `PGPASSWORD`, permission-checked `.pgpass` files, masked TTY prompts, or cloud CLI token providers (`az`, `aws`, `gcloud`, or custom `[auth.providers]`) over required TLS.

## Built-in theme WCAG 2.1 contrast matrix

![WCAG 2.1 contrast span across all seven built-in themes and four surface tiers](../assets/visuals/03_theme_contrast_matrix.png)

*Sources: `src/ui/theme.rs` (24 semantic tokens parsed programmatically; 19 non-border foreground tokens evaluated across 4 surface tiers), `src/ui/theme/tests.rs`.*

Exact computed `min (token) / Text` contrast ratios across all four surface tiers (all {len(all_tokens)} tokens verified present in every built-in theme):

| Theme | `Surface` | `SurfacePane` | `SurfaceAlt` | `SurfaceOverlay` |
| --- | --- | --- | --- | --- |
{contrast_table}

## PostgreSQL 14 through 19 support window

![PostgreSQL 14 through 19 lifecycle mapped to Ignatius release windows](../assets/visuals/04_postgresql_support_window.png)

*Sources: `docs/support/compatibility.md` and `https://www.postgresql.org/support/versioning/` (verified 2027-01-02).*

| Major | Current minor | First release | Final release (EOL) | Ignatius window |
| --- | --- | --- | --- | --- |
{pg_rows}

## Reproducing these visuals

```bash
python3 scripts/render-demolab-visuals.py
```

The script requires Python 3 stdlib and Google Chrome at `/Applications/Google Chrome.app/Contents/MacOS/Google Chrome`. It regenerates all four HTML sources, renders 2x Retina PNGs into `docs/assets/visuals/`, verifies theme token completeness and plain ASCII hyphen hygiene, and updates `docs/research/visual-architecture.md` and self-contained `docs/research/visual-architecture.html`.
"""
    check_clean_text(md, "visual-architecture.md")
    return md


def build_report_html(
    png_paths: list[tuple[str, str, pathlib.Path, str]],
    stats: dict[str, dict[str, dict[str, object]]],
) -> str:
    sections: list[str] = []
    for title, alt, path, sources in png_paths:
        b64 = base64.b64encode(path.read_bytes()).decode("ascii")
        sections.append(
            f"""  <section class="visual-block">
    <h2>{esc(title)}</h2>
    <img src="data:image/png;base64,{b64}" alt="{esc(alt)}" />
    <p class="sources"><em>Sources: {esc(sources)}</em></p>
  </section>"""
        )

    rows_html: list[str] = []
    for fn_name, label in THEME_SPECS:
        tds = "".join(
            f"<td>{stats[fn_name][surf]['min']:.2f}:1 ({esc(str(stats[fn_name][surf]['min_tok']))}) / {stats[fn_name][surf]['text']:.2f}:1</td>"
            for surf in SURFACE_TOKENS
        )
        rows_html.append(f"<tr><td><code>{esc(label)}</code></td>{tds}</tr>")

    pg_html = "".join(
        f"<tr><td>PostgreSQL {maj}</td><td><code>{minor}</code></td><td>{start}</td><td>{end}</td><td>{esc(lbl)}</td></tr>"
        for maj, minor, start, end, _b, lbl in PG_VERSIONS
    )

    doc = f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Ignatius visual architecture</title>
<style>
  :root {{
    color-scheme: light;
    --bg: {GROUND};
    --ink: {INK};
    --sec: {SECONDARY};
    --line: {HAIRLINE};
    --accent: {ACCENT};
  }}
  * {{ box-sizing: border-box; }}
  body {{
    margin: 0;
    background: var(--bg);
    color: var(--ink);
    font-family: {FONT_SANS};
    font-variant-numeric: tabular-nums;
    line-height: 1.5;
  }}
  main {{
    max-width: 1248px;
    margin: 0 auto;
    padding: 40px 24px 64px;
  }}
  h1 {{
    font-size: 32px;
    font-weight: 600;
    letter-spacing: -0.025em;
    margin: 0 0 12px;
  }}
  .lead {{
    color: var(--sec);
    max-width: 68ch;
    margin: 0 0 36px;
    font-size: 15px;
  }}
  .visual-block {{
    border-top: 1px solid var(--line);
    padding: 28px 0 32px;
  }}
  h2 {{
    font-size: 18px;
    font-weight: 600;
    letter-spacing: -0.015em;
    margin: 0 0 16px;
  }}
  img {{
    display: block;
    width: 100%;
    height: auto;
  }}
  .sources {{
    color: var(--sec);
    font-size: 13px;
    margin: 12px 0 0;
  }}
  table {{
    width: 100%;
    border-collapse: collapse;
    margin-top: 16px;
    font-size: 13px;
  }}
  th, td {{
    text-align: left;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    vertical-align: top;
  }}
  th {{
    font-weight: 600;
    color: var(--ink);
  }}
  code {{
    font-family: {FONT_MONO};
    font-size: 12px;
  }}
  .note {{
    color: var(--sec);
    font-size: 13.5px;
    max-width: 72ch;
    margin: 14px 0 0;
  }}
</style>
</head>
<body>
<main>
  <h1>Ignatius visual architecture</h1>
  <p class="lead">Four subtractive engineering diagrams grounded directly in the <code>ignatius-demolab</code> source tree (<code>0.1.0-rc.5</code> on <code>origin/main</code>). Images are base64-inlined so this report opens cleanly offline with zero external requests.</p>
{chr(10).join(sections)}
  <section class="visual-block">
    <h2>Computed WCAG 2.1 contrast ratios</h2>
    <p class="note">Minimum non-border foreground token / primary <code>Text</code> token across all four surface tiers, parsed directly from <code>src/ui/theme.rs</code>.</p>
    <table>
      <thead>
        <tr><th>Theme</th><th><code>Surface</code></th><th><code>SurfacePane</code></th><th><code>SurfaceAlt</code></th><th><code>SurfaceOverlay</code></th></tr>
      </thead>
      <tbody>
        {"".join(rows_html)}
      </tbody>
    </table>
  </section>
  <section class="visual-block">
    <h2>PostgreSQL lifecycle dates</h2>
    <table>
      <thead>
        <tr><th>Major</th><th>Current minor</th><th>First release</th><th>Final release (EOL)</th><th>Ignatius window</th></tr>
      </thead>
      <tbody>
        {pg_html}
      </tbody>
    </table>
    <p class="note">ADR-0011 rejects an OS credential store (<code>keyring</code>). Credentials come from connection strings, <code>PGPASSWORD</code>, permission-checked <code>.pgpass</code> files, masked prompts, or cloud CLI token providers over required TLS.</p>
  </section>
</main>
</body>
</html>
"""
    check_clean_text(doc, "visual-architecture.html")
    return doc


def main() -> int:
    VISUALS_DIR.mkdir(parents=True, exist_ok=True)
    RESEARCH_DIR.mkdir(parents=True, exist_ok=True)

    all_tokens, palettes = parse_theme_palettes(THEME_RS)
    stats = compute_contrast_stats(all_tokens, palettes)

    print(f"Parsed {len(THEME_SPECS)} themes x {len(all_tokens)} tokens from {THEME_RS.relative_to(REPO_ROOT)}")
    for fn_name, label in THEME_SPECS:
        mins = [stats[fn_name][s]["min"] for s in SURFACE_TOKENS]
        print(f"  {label:18s} min across 4 surfaces: " + "  ".join(f"{m:5.2f}" for m in mins))

    builders = [
        (
            "01_execution_safety_pipeline",
            "Execution safety pipeline",
            "Execution safety pipeline from key press to server confirmation",
            "docs/architecture/runtime-state.md, docs/architecture/containers-and-components.md, src/query/classify.rs, src/exit_code.rs, ADR-0005.",
            build_01_execution_safety_pipeline(),
        ),
        (
            "02_tls_and_credential_boundary",
            "TLS and credential boundary",
            "Transport encryption, credential routes, and single redaction boundary",
            "src/postgres/tls.rs, src/diagnostics/redaction.rs, Cargo.toml, docs/security/data-handling.md, docs/support/compatibility.md, ADR-0004, ADR-0007, ADR-0011, ADR-0012.",
            build_02_tls_and_credential_boundary(),
        ),
        (
            "03_theme_contrast_matrix",
            "Built-in theme WCAG 2.1 contrast matrix",
            "WCAG 2.1 contrast span across all seven built-in themes and four surface tiers",
            "src/ui/theme.rs (24 semantic tokens parsed programmatically), src/ui/theme/tests.rs.",
            build_03_theme_contrast_matrix(stats),
        ),
        (
            "04_postgresql_support_window",
            "PostgreSQL 14 through 19 support window",
            "PostgreSQL 14 through 19 lifecycle mapped to Ignatius release windows",
            "docs/support/compatibility.md and https://www.postgresql.org/support/versioning/ (verified 2027-01-02).",
            build_04_postgresql_support_window(),
        ),
    ]

    png_entries: list[tuple[str, str, pathlib.Path, str]] = []
    for slug, title, alt, sources, (w, h, doc) in builders:
        html_path = VISUALS_DIR / f"{slug}.html"
        png_path = VISUALS_DIR / f"{slug}.png"
        html_path.write_text(doc, encoding="utf-8")
        pw, ph = render_png(html_path, png_path, w, h)
        size_kb = png_path.stat().st_size / 1024.0
        print(f"Rendered {png_path.relative_to(REPO_ROOT)}: {pw}x{ph} px ({size_kb:.1f} KiB)")
        png_entries.append((title, alt, png_path, sources))

    md_path = RESEARCH_DIR / "visual-architecture.md"
    md_path.write_text(build_report_markdown(stats, all_tokens), encoding="utf-8")
    html_report_path = RESEARCH_DIR / "visual-architecture.html"
    html_report_path.write_text(build_report_html(png_entries, stats), encoding="utf-8")
    print(f"Wrote {md_path.relative_to(REPO_ROOT)} and {html_report_path.relative_to(REPO_ROOT)} ({html_report_path.stat().st_size / 1024.0:.1f} KiB)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
