#!/usr/bin/env python3
"""Deterministically render the Ignatius README hero banners (dark and light).

Outputs:
  - docs/assets/banner-dark.svg   (Atelier obsidian-espresso palette)
  - docs/assets/banner-light.svg  (Archival cotton rag paper palette)

The centerpiece emblem ("The Forged Keystone") is mathematically projected from
3D coordinates with directional facet shading: three chamfered stratigraphic
plinths (PostgreSQL layers) pierced by a beveled vertical keystone prism.

Re-running this script always produces byte-identical SVGs with zero network
calls or third-party Python dependencies.
"""

from __future__ import annotations

import math
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = REPO_ROOT / "docs" / "assets"

WIDTH = 1200
HEIGHT = 296

# Isometric projection constants (30-degree elevation feel, slightly steeper
# vertical compression for a composed architectural stance).
COS_A = math.cos(math.radians(28.0))
SIN_A = math.sin(math.radians(28.0)) * 0.86


def project(x: float, y: float, z: float, ox: float, oy: float) -> tuple[float, float]:
    """Project 3D point (x, y, z) to 2D SVG coordinates.

    +x runs front-right, +y runs front-left, +z runs straight up.
    """
    sx = ox + (x - y) * COS_A
    sy = oy + (x + y) * SIN_A - z
    return (sx, sy)


def pts(coords: list[tuple[float, float]]) -> str:
    return " ".join(f"{x:.2f},{y:.2f}" for x, y in coords)


def bevel_top_poly(
    hx: float, hy: float, z_top: float, bevel: float, ox: float, oy: float
) -> list[tuple[float, float]]:
    """Octagonal chamfered top cap for a centered rectangular prism."""
    c = bevel
    ring = [
        (hx - c, -hy),
        (hx, -hy + c),
        (hx, hy - c),
        (hx - c, hy),
        (-hx + c, hy),
        (-hx, hy - c),
        (-hx, -hy + c),
        (-hx + c, -hy),
    ]
    return [project(x, y, z_top, ox, oy) for x, y in ring]


def draw_slab_with_hole(
    *,
    hx: float,
    hy: float,
    hole_hx: float,
    hole_hy: float,
    z0: float,
    z1: float,
    chamfer: float,
    ox: float,
    oy: float,
    top_fill: str,
    left_fill: str,
    right_fill: str,
    chamfer_left_fill: str,
    chamfer_right_fill: str,
    edge_stroke: str,
    top_spec: str,
    hole_fill: str,
    hole_rim: str,
    draft_stroke: str | None = None,
    shadow_alpha: float = 0.0,
) -> list[str]:
    """Render one chamfered isometric stratigraphic plinth with a central socket."""
    out: list[str] = []
    c = chamfer

    # Optional subtle blueprint drafting extensions on the light printmaking variant
    if draft_stroke:
        ext = 15.0
        for p0, p1 in [
            ((hx, hy, z1), (hx + ext, hy, z1)),
            ((hx, hy, z1), (hx, hy + ext, z1)),
            ((-hx, hy, z1), (-hx, hy + ext, z1)),
            ((hx, -hy, z1), (hx + ext, -hy, z1)),
        ]:
            a = project(*p0, ox, oy)
            b = project(*p1, ox, oy)
            out.append(
                f'      <line x1="{a[0]:.2f}" y1="{a[1]:.2f}" x2="{b[0]:.2f}" y2="{b[1]:.2f}" '
                f'stroke="{draft_stroke}" stroke-width="0.65" />'
            )

    # Outer front-left face (y = +hy, normal pointing front-left)
    left_face = [
        project(-hx + c, hy, z1 - c, ox, oy),
        project(hx - c, hy, z1 - c, ox, oy),
        project(hx - c, hy, z0 + c * 0.5, ox, oy),
        project(-hx + c, hy, z0 + c * 0.5, ox, oy),
    ]
    out.append(f'      <polygon points="{pts(left_face)}" fill="{left_fill}" />')

    # Outer front-right face (x = +hx, normal pointing front-right)
    right_face = [
        project(hx, hy - c, z1 - c, ox, oy),
        project(hx, -hy + c, z1 - c, ox, oy),
        project(hx, -hy + c, z0 + c * 0.5, ox, oy),
        project(hx, hy - c, z0 + c * 0.5, ox, oy),
    ]
    out.append(f'      <polygon points="{pts(right_face)}" fill="{right_fill}" />')

    # Front vertical corner bevel connecting left and right faces
    corner_bevel = [
        project(hx - c, hy, z1 - c, ox, oy),
        project(hx, hy - c, z1 - c, ox, oy),
        project(hx, hy - c, z0 + c * 0.5, ox, oy),
        project(hx - c, hy, z0 + c * 0.5, ox, oy),
    ]
    out.append(f'      <polygon points="{pts(corner_bevel)}" fill="{chamfer_left_fill}" />')

    # Lower front-left & front-right bottom chamfers (gives crisp stone weight)
    bot_left = [
        project(-hx + c, hy, z0 + c * 0.5, ox, oy),
        project(hx - c, hy, z0 + c * 0.5, ox, oy),
        project(hx - c * 1.15, hy - c * 0.5, z0, ox, oy),
        project(-hx + c * 1.15, hy - c * 0.5, z0, ox, oy),
    ]
    bot_right = [
        project(hx, hy - c, z0 + c * 0.5, ox, oy),
        project(hx, -hy + c, z0 + c * 0.5, ox, oy),
        project(hx - c * 0.5, -hy + c * 1.15, z0, ox, oy),
        project(hx - c * 0.5, hy - c * 1.15, z0, ox, oy),
    ]
    out.append(f'      <polygon points="{pts(bot_left)}" fill="{right_fill}" opacity="0.88" />')
    out.append(f'      <polygon points="{pts(bot_right)}" fill="{right_fill}" />')

    # Left vertical outer chamfer
    left_edge = [
        project(-hx, hy - c, z1 - c, ox, oy),
        project(-hx + c, hy, z1 - c, ox, oy),
        project(-hx + c, hy, z0 + c * 0.5, ox, oy),
        project(-hx, hy - c, z0 + c * 0.5, ox, oy),
    ]
    out.append(f'      <polygon points="{pts(left_edge)}" fill="{chamfer_left_fill}" />')

    # Right vertical outer chamfer
    right_edge = [
        project(hx, -hy + c, z1 - c, ox, oy),
        project(hx - c, -hy, z1 - c, ox, oy),
        project(hx - c, -hy, z0 + c * 0.5, ox, oy),
        project(hx, -hy + c, z0 + c * 0.5, ox, oy),
    ]
    out.append(f'      <polygon points="{pts(right_edge)}" fill="{chamfer_right_fill}" />')

    # Upper top chamfers (catch directional light!)
    top_chamfer_left = [
        project(-hx + c, hy - c, z1, ox, oy),
        project(hx - c, hy - c, z1, ox, oy),
        project(hx - c, hy, z1 - c, ox, oy),
        project(-hx + c, hy, z1 - c, ox, oy),
    ]
    top_chamfer_right = [
        project(hx - c, hy - c, z1, ox, oy),
        project(hx - c, -hy + c, z1, ox, oy),
        project(hx, -hy + c, z1 - c, ox, oy),
        project(hx, hy - c, z1 - c, ox, oy),
    ]
    top_chamfer_front = [
        project(hx - c, hy - c, z1, ox, oy),
        project(hx, hy - c, z1 - c, ox, oy),
        project(hx - c, hy, z1 - c, ox, oy),
    ]
    out.append(f'      <polygon points="{pts(top_chamfer_left)}" fill="{chamfer_left_fill}" />')
    out.append(f'      <polygon points="{pts(top_chamfer_right)}" fill="{chamfer_right_fill}" />')
    out.append(f'      <polygon points="{pts(top_chamfer_front)}" fill="{top_spec}" opacity="0.28" />')

    # Flat top face of plinth (inset by chamfer)
    ihx = hx - c
    ihy = hy - c
    top_face = [
        project(-ihx, -ihy, z1, ox, oy),
        project(ihx, -ihy, z1, ox, oy),
        project(ihx, ihy, z1, ox, oy),
        project(-ihx, ihy, z1, ox, oy),
    ]
    out.append(
        f'      <polygon points="{pts(top_face)}" fill="{top_fill}" '
        f'stroke="{edge_stroke}" stroke-width="0.7" />'
    )

    # Crisp specular ridge lines along top front edges
    p_l = project(-ihx, ihy, z1, ox, oy)
    p_c = project(ihx, ihy, z1, ox, oy)
    p_r = project(ihx, -ihy, z1, ox, oy)
    p_bl = project(-ihx, -ihy, z1, ox, oy)
    out.append(
        f'      <polyline points="{p_bl[0]:.2f},{p_bl[1]:.2f} {p_r[0]:.2f},{p_r[1]:.2f}" '
        f'fill="none" stroke="{top_spec}" stroke-width="0.85" stroke-opacity="0.35" stroke-linecap="round" />'
    )
    out.append(
        f'      <polyline points="{p_l[0]:.2f},{p_l[1]:.2f} {p_c[0]:.2f},{p_c[1]:.2f} {p_r[0]:.2f},{p_r[1]:.2f}" '
        f'fill="none" stroke="{top_spec}" stroke-width="1.05" stroke-opacity="0.72" stroke-linejoin="round" stroke-linecap="round" />'
    )
    # Slight vertical ridge gleam at front edge
    p_c_lo = project(hx - c, hy, z0 + c * 0.5, ox, oy)
    p_c_hi = project(hx - c, hy, z1 - c, ox, oy)
    out.append(
        f'      <line x1="{p_c_hi[0]:.2f}" y1="{p_c_hi[1]:.2f}" x2="{p_c_lo[0]:.2f}" y2="{p_c_lo[1]:.2f}" '
        f'stroke="{top_spec}" stroke-width="0.6" stroke-opacity="0.24" />'
    )

    # Optional subtle cast shadow under plinth onto top of shaft / below
    if shadow_alpha > 0:
        sh = [
            project(-hole_hx - 5, -hole_hy - 5, z1, ox, oy),
            project(hole_hx + 7, -hole_hy - 5, z1, ox, oy),
            project(hole_hx + 7, hole_hy + 7, z1, ox, oy),
            project(-hole_hx - 5, hole_hy + 7, z1, ox, oy),
        ]
        out.append(
            f'      <polygon points="{pts(sh)}" fill="#000000" fill-opacity="{shadow_alpha:.2f}" />'
        )

    # Recessed central socket collar (where the keystone pierces the plinth)
    socket = [
        project(-hole_hx, -hole_hy, z1, ox, oy),
        project(hole_hx, -hole_hy, z1, ox, oy),
        project(hole_hx, hole_hy, z1, ox, oy),
        project(-hole_hx, hole_hy, z1, ox, oy),
    ]
    out.append(
        f'      <polygon points="{pts(socket)}" fill="{hole_fill}" '
        f'stroke="{hole_rim}" stroke-width="0.75" />'
    )

    # Crisp outer silhouette hairline for printmaking / editorial sharpness
    outline = [
        project(-hx, -hy + c, z1 - c, ox, oy),
        project(-hx + c, -hy, z1 - c, ox, oy),
        project(hx - c, -hy, z1 - c, ox, oy),
        project(hx, -hy + c, z1 - c, ox, oy),
        project(hx, -hy + c, z0 + c * 0.5, ox, oy),
        project(hx - c * 0.5, -hy + c * 1.15, z0, ox, oy),
        project(hx - c * 0.5, hy - c * 1.15, z0, ox, oy),
        project(hx - c * 1.15, hy - c * 0.5, z0, ox, oy),
        project(-hx + c * 1.15, hy - c * 0.5, z0, ox, oy),
        project(-hx + c, hy, z0 + c * 0.5, ox, oy),
        project(-hx, hy - c, z0 + c * 0.5, ox, oy),
    ]
    out.append(
        f'      <polygon points="{pts(outline)}" fill="none" '
        f'stroke="{edge_stroke}" stroke-width="0.85" stroke-linejoin="round" stroke-opacity="0.78" />'
    )

    return out


def draw_keystone_segment(
    *,
    hx: float,
    hy: float,
    z0: float,
    z1: float,
    chamfer: float,
    ox: float,
    oy: float,
    left_fill: str,
    right_fill: str,
    top_fill: str | None,
    corner_fill: str,
    spec_stroke: str,
    edge_stroke: str,
    shadow_band_z1: float | None = None,
    core_class: str = "",
) -> list[str]:
    """Render one vertical segment of the forged beveled keystone prism."""
    out: list[str] = []
    c = chamfer

    # Front-left illuminated face
    lf = [
        project(-hx + c, hy, z1, ox, oy),
        project(hx - c, hy, z1, ox, oy),
        project(hx - c, hy, z0, ox, oy),
        project(-hx + c, hy, z0, ox, oy),
    ]
    # Front-right shaded face
    rf = [
        project(hx, hy - c, z1, ox, oy),
        project(hx, -hy + c, z1, ox, oy),
        project(hx, -hy + c, z0, ox, oy),
        project(hx, hy - c, z0, ox, oy),
    ]
    # Front central vertical bevel (catches warm ember highlight!)
    cf = [
        project(hx - c, hy, z1, ox, oy),
        project(hx, hy - c, z1, ox, oy),
        project(hx, hy - c, z0, ox, oy),
        project(hx - c, hy, z0, ox, oy),
    ]
    # Left outer edge bevel
    lb = [
        project(-hx, hy - c, z1, ox, oy),
        project(-hx + c, hy, z1, ox, oy),
        project(-hx + c, hy, z0, ox, oy),
        project(-hx, hy - c, z0, ox, oy),
    ]
    # Right outer edge bevel
    rb = [
        project(hx, -hy + c, z1, ox, oy),
        project(hx - c, -hy, z1, ox, oy),
        project(hx - c, -hy, z0, ox, oy),
        project(hx, -hy + c, z0, ox, oy),
    ]

    out.append(f'      <polygon points="{pts(lb)}" fill="{top_fill or corner_fill}" opacity="0.86" />')
    out.append(f'      <polygon points="{pts(lf)}" fill="{left_fill}" />')
    out.append(f'      <polygon points="{pts(cf)}" fill="{corner_fill}" />')
    out.append(f'      <polygon points="{pts(rf)}" fill="{right_fill}" />')
    out.append(f'      <polygon points="{pts(rb)}" fill="{right_fill}" opacity="0.92" />')

    # Ambient occlusion shadow cast onto the top of this shaft segment by the slab above
    if shadow_band_z1 is not None:
        sz0 = max(z0, z1 - shadow_band_z1)
        sh_l = [
            project(-hx, hy - c, z1, ox, oy),
            project(hx - c, hy, z1, ox, oy),
            project(hx - c, hy, sz0, ox, oy),
            project(-hx, hy - c, sz0, ox, oy),
        ]
        sh_r = [
            project(hx - c, hy, z1, ox, oy),
            project(hx, -hy + c, z1, ox, oy),
            project(hx, -hy + c, sz0, ox, oy),
            project(hx - c, hy, sz0, ox, oy),
        ]
        out.append(f'      <polygon points="{pts(sh_l)}" fill="#000000" fill-opacity="0.28" />')
        out.append(f'      <polygon points="{pts(sh_r)}" fill="#000000" fill-opacity="0.34" />')

    # Vertical specular highlight along the front chamfer
    h0 = project(hx - c, hy, z0, ox, oy)
    h1 = project(hx - c, hy, z1, ox, oy)
    out.append(
        f'      <line x1="{h0[0]:.2f}" y1="{h0[1]:.2f}" x2="{h1[0]:.2f}" y2="{h1[1]:.2f}" '
        f'stroke="{spec_stroke}" stroke-width="0.95" stroke-opacity="0.65" />'
    )

    if top_fill is not None:
        # Chamfered crown cap
        ct = c * 1.15
        ihx = hx - ct
        ihy = hy - ct
        top_cap = [
            project(-ihx, -ihy, z1 + c * 0.9, ox, oy),
            project(ihx, -ihy, z1 + c * 0.9, ox, oy),
            project(ihx, ihy, z1 + c * 0.9, ox, oy),
            project(-ihx, ihy, z1 + c * 0.9, ox, oy),
        ]
        slope_fl = [
            project(-ihx, ihy, z1 + c * 0.9, ox, oy),
            project(ihx, ihy, z1 + c * 0.9, ox, oy),
            project(hx - c, hy, z1, ox, oy),
            project(-hx + c, hy, z1, ox, oy),
        ]
        slope_fr = [
            project(ihx, ihy, z1 + c * 0.9, ox, oy),
            project(ihx, -ihy, z1 + c * 0.9, ox, oy),
            project(hx, -hy + c, z1, ox, oy),
            project(hx, hy - c, z1, ox, oy),
        ]
        slope_fc = [
            project(ihx, ihy, z1 + c * 0.9, ox, oy),
            project(hx, hy - c, z1, ox, oy),
            project(hx - c, hy, z1, ox, oy),
        ]
        slope_bl = [
            project(-ihx, -ihy, z1 + c * 0.9, ox, oy),
            project(-ihx, ihy, z1 + c * 0.9, ox, oy),
            project(-hx, hy - c, z1, ox, oy),
            project(-hx, -hy + c, z1, ox, oy),
        ]
        slope_br = [
            project(-ihx, -ihy, z1 + c * 0.9, ox, oy),
            project(ihx, -ihy, z1 + c * 0.9, ox, oy),
            project(hx - c, -hy, z1, ox, oy),
            project(-hx + c, -hy, z1, ox, oy),
        ]

        out.append(f'      <polygon points="{pts(slope_bl)}" fill="{top_fill}" opacity="0.92" />')
        out.append(f'      <polygon points="{pts(slope_br)}" fill="{left_fill}" opacity="0.95" />')
        out.append(f'      <polygon points="{pts(slope_fl)}" fill="{corner_fill}" />')
        out.append(f'      <polygon points="{pts(slope_fr)}" fill="{right_fill}" opacity="0.96" />')
        out.append(f'      <polygon points="{pts(slope_fc)}" fill="{spec_stroke}" opacity="0.55" />')
        cls_attr = f' class="{core_class}"' if core_class else ""
        out.append(
            f'      <polygon{cls_attr} points="{pts(top_cap)}" fill="{top_fill}" '
            f'stroke="{spec_stroke}" stroke-width="0.9" stroke-opacity="0.82" stroke-linejoin="round" />'
        )
        # Crown inner light-catching hairline
        tl_p = project(-ihx, ihy, z1 + c * 0.9, ox, oy)
        tc_p = project(ihx, ihy, z1 + c * 0.9, ox, oy)
        tr_p = project(ihx, -ihy, z1 + c * 0.9, ox, oy)
        out.append(
            f'      <polyline points="{tl_p[0]:.2f},{tl_p[1]:.2f} {tc_p[0]:.2f},{tc_p[1]:.2f} {tr_p[0]:.2f},{tr_p[1]:.2f}" '
            f'fill="none" stroke="{spec_stroke}" stroke-width="1.2" stroke-opacity="0.9" stroke-linecap="round" stroke-linejoin="round" />'
        )
        # Top crisp edge contour
        crown_outline = [
            project(-hx, -hy + c, z1, ox, oy),
            project(-hx + c, -hy, z1, ox, oy),
            project(hx - c, -hy, z1, ox, oy),
            project(hx, -hy + c, z1, ox, oy),
            project(hx, hy - c, z1, ox, oy),
            project(hx - c, hy, z1, ox, oy),
            project(-hx + c, hy, z1, ox, oy),
            project(-hx, hy - c, z1, ox, oy),
        ]
        out.append(
            f'      <polygon points="{pts(crown_outline)}" fill="none" '
            f'stroke="{edge_stroke}" stroke-width="0.5" stroke-opacity="0.4" />'
        )
    else:
        # Subtle side outlines for lower shaft segments
        p_l0, p_l1 = project(-hx + c, hy, z0, ox, oy), project(-hx + c, hy, z1, ox, oy)
        p_r0, p_r1 = project(hx, -hy + c, z0, ox, oy), project(hx, -hy + c, z1, ox, oy)
        out.append(
            f'      <line x1="{p_l0[0]:.2f}" y1="{p_l0[1]:.2f}" x2="{p_l1[0]:.2f}" y2="{p_l1[1]:.2f}" '
            f'stroke="{edge_stroke}" stroke-width="0.7" stroke-opacity="0.55" />'
        )
        out.append(
            f'      <line x1="{p_r0[0]:.2f}" y1="{p_r0[1]:.2f}" x2="{p_r1[0]:.2f}" y2="{p_r1[1]:.2f}" '
            f'stroke="{edge_stroke}" stroke-width="0.7" stroke-opacity="0.55" />'
        )

    return out


def stratigraphic_contours(color: str, opacity_base: float, is_dark: bool) -> list[str]:
    """Generate delicate sweeping topographic/stratigraphic Bézier contours."""
    lines: list[str] = []
    count = 9
    for i in range(count):
        t = i / (count - 1)
        y_left = 208 + i * 16.0 - 40.0
        c1x = 460 + i * 26.0
        c1y = 148 + math.sin(i * 0.65) * 32.0 + i * 10.0
        c2x = 810 - i * 18.0
        c2y = 268 - math.cos(i * 0.55) * 28.0 - i * 9.0
        y_right = 72 + i * 24.0
        alpha = opacity_base * (0.42 + 0.58 * math.sin(t * math.pi))
        if is_dark:
            stroke_w = 1.0 if i in (2, 5) else 0.7
        else:
            stroke_w = 0.85 if i in (2, 5) else 0.6
        lines.append(
            f'    <path d="M 285 {y_left:.1f} C {c1x:.1f} {c1y:.1f}, {c2x:.1f} {c2y:.1f}, 1210 {y_right:.1f}" '
            f'fill="none" stroke="{color}" stroke-width="{stroke_w}" stroke-opacity="{alpha:.3f}" />'
        )
    return lines


def dot_matrix(cx: float, cy: float, color: str, max_alpha: float) -> list[str]:
    """Subtle radially faded Swiss drafting dot grid."""
    dots: list[str] = []
    step = 26
    for gx in range(44, WIDTH - 28, step):
        for gy in range(30, HEIGHT - 22, step):
            # Focus dots softly around the left emblem and far-right horizon
            d_emblem = math.hypot((gx - cx) / 210.0, (gy - cy) / 145.0)
            d_right = math.hypot((gx - 1030) / 210.0, (gy - 140) / 145.0)
            w = max(max(0.0, 1.0 - d_emblem), max(0.0, 0.72 - d_right))
            if w <= 0.14:
                continue
            alpha = max_alpha * (w**1.4)
            dots.append(
                f'    <circle cx="{gx}" cy="{gy}" r="0.95" fill="{color}" fill-opacity="{alpha:.3f}" />'
            )
    return dots


def render_banner(theme: str) -> str:
    is_dark = theme == "dark"

    if is_dark:
        p = {
            "id": "dark",
            "title": "Ignatius, the PostgreSQL workbench for your terminal (dark)",
            "desc": (
                "Sculptural isometric emblem of a forged terracotta-ember keystone piercing "
                "three matte obsidian stratigraphic plinths, beside the Ignatius serif wordmark "
                "on warm obsidian-espresso. PostgreSQL 14-18, local-first, zero telemetry."
            ),
            "bg0": "#201C18",
            "bg1": "#151310",
            "bg2": "#0E0C0A",
            "glow_warm": "#E6825C",
            "glow_warm_op": "0.22",
            "glow_gold": "#E6BD6A",
            "glow_gold_op": "0.08",
            "glow_cool": "#8EC5BC",
            "glow_cool_op": "0.10",
            "rim0": "#6B5E52",
            "rim1": "#36302A",
            "rim2": "#544A40",
            "spec_line": "#FAF5EC",
            "spec_op": "0.14",
            "contour": "#C8A88A",
            "contour_op": "0.11",
            "dot": "#E8DCC8",
            "dot_op": "0.26",
            "tick": "#6E6357",
            "divider": "#4A4239",
            "eyebrow": "#E6825C",
            "wordmark": "#FAF5EC",
            "spark": "#E6825C",
            "spark_hi": "#F4BC86",
            "rule0": "#E6825C",
            "rule1": "#E6BD6A",
            "rule2": "#8EC5BC",
            "subtitle": "#BDB3A6",
            "colophon": "#9E9487",
            "colophon_dot": "#E6825C",
            # Sculpture materials (obsidian plinths + forged terracotta keystone)
            "slab_top_0": "#322D28",
            "slab_top_1": "#231F1B",
            "slab_left_0": "#26221E",
            "slab_left_1": "#171411",
            "slab_right_0": "#171411",
            "slab_right_1": "#0D0B09",
            "slab_ch_l": "#3D362F",
            "slab_ch_r": "#201C18",
            "slab_edge": "#0A0908",
            "slab_spec": "#F2E6D6",
            "hole_fill": "#090807",
            "hole_rim": "#51473E",
            "key_left_0": "#EE956D",
            "key_left_1": "#C45D3A",
            "key_right_0": "#B24F30",
            "key_right_1": "#7C3019",
            "key_corner": "#F4AE82",
            "key_top_0": "#F9CFA3",
            "key_top_1": "#E6825C",
            "key_spec": "#FFF1DC",
            "key_edge": "#6A2613",
            "draft_stroke": None,
            "shadow_color": "#040303",
            "shadow_op": "0.62",
            "slab_shadow_alpha": 0.34,
        }
    else:
        p = {
            "id": "light",
            "title": "Ignatius, the PostgreSQL workbench for your terminal (light)",
            "desc": (
                "Architectural printmaking emblem of a burnt sienna keystone piercing three "
                "Prussian slate stratigraphic plinths with delicate drafting hairlines, beside "
                "the Ignatius serif wordmark on warm archival cotton rag paper. PostgreSQL 14-18, "
                "local-first, zero telemetry."
            ),
            "bg0": "#FDFBF6",
            "bg1": "#F5EFE3",
            "bg2": "#EAE0CD",
            "glow_warm": "#9A3115",
            "glow_warm_op": "0.10",
            "glow_gold": "#B57828",
            "glow_gold_op": "0.05",
            "glow_cool": "#25486B",
            "glow_cool_op": "0.08",
            "rim0": "#C9BFAE",
            "rim1": "#B2A795",
            "rim2": "#C4B9A6",
            "spec_line": "#FFFFFF",
            "spec_op": "0.85",
            "contour": "#25486B",
            "contour_op": "0.095",
            "dot": "#6E655A",
            "dot_op": "0.24",
            "tick": "#8F8475",
            "divider": "#C8BEAD",
            "eyebrow": "#9A3115",
            "wordmark": "#161311",
            "spark": "#9A3115",
            "spark_hi": "#C85A32",
            "rule0": "#9A3115",
            "rule1": "#25486B",
            "rule2": "#8C8274",
            "subtitle": "#4A423A",
            "colophon": "#5E554B",
            "colophon_dot": "#9A3115",
            # Sculpture materials (Prussian slate plinths + burnt sienna keystone)
            "slab_top_0": "#557696",
            "slab_top_1": "#365675",
            "slab_left_0": "#3D5D7C",
            "slab_left_1": "#28435E",
            "slab_right_0": "#264059",
            "slab_right_1": "#182C3F",
            "slab_ch_l": "#6A8CAE",
            "slab_ch_r": "#314F6C",
            "slab_edge": "#142230",
            "slab_spec": "#E6EFF7",
            "hole_fill": "#12202E",
            "hole_rim": "#7695B3",
            "key_left_0": "#C95A36",
            "key_left_1": "#9A3115",
            "key_right_0": "#8A2B12",
            "key_right_1": "#5B1A09",
            "key_corner": "#D8734B",
            "key_top_0": "#E6956E",
            "key_top_1": "#B94927",
            "key_spec": "#FCE6D7",
            "key_edge": "#4A1407",
            "draft_stroke": "#7A7064",
            "shadow_color": "#262018",
            "shadow_op": "0.20",
            "slab_shadow_alpha": 0.24,
        }

    tid = p["id"]
    ox, oy = 278.0, 224.0

    # Build true 3D isometric sculpture in painter's order (bottom -> top)
    sculpture: list[str] = []

    # Subtle architectural vertical centerline drafting axis on light variant
    if p["draft_stroke"]:
        top_ax = project(0, 0, 186, ox, oy)
        bot_ax = project(0, 0, -24, ox, oy)
        sculpture.append(
            f'      <line x1="{top_ax[0]:.2f}" y1="{top_ax[1]:.2f}" x2="{bot_ax[0]:.2f}" y2="{bot_ax[1]:.2f}" '
            f'stroke="{p["draft_stroke"]}" stroke-width="0.65" stroke-dasharray="3 3" stroke-opacity="0.55" />'
        )
        # Subtle isometric ground construction ticks
        for angle_deg, r_in, r_out in [(0, 66, 114), (180, 66, 114), (90, 58, 102), (270, 58, 102)]:
            rad = math.radians(angle_deg)
            p0 = project(math.cos(rad) * r_in, math.sin(rad) * r_in, 0, ox, oy)
            p1 = project(math.cos(rad) * r_out, math.sin(rad) * r_out, 0, ox, oy)
            sculpture.append(
                f'      <line x1="{p0[0]:.2f}" y1="{p0[1]:.2f}" x2="{p1[0]:.2f}" y2="{p1[1]:.2f}" '
                f'stroke="{p["draft_stroke"]}" stroke-width="0.6" stroke-opacity="0.44" />'
            )

    # Ambient ground shadow ellipse under the sculpture
    sculpture.append(
        f'      <ellipse cx="{ox + 4:.1f}" cy="{oy + 12:.1f}" rx="92" ry="26" '
        f'fill="url(#shadow-{tid})" />'
    )

    # Tall open spacing reveals the forged terracotta/sienna keystone spine
    # piercing cleanly between all three floating stratigraphic plinths.
    slab_hx, slab_hy = 58.0, 48.0
    hole_hx, hole_hy = 23.0, 23.0
    key_hx, key_hy = 18.0, 18.0
    slab_h = 13.5
    gap = 34.0
    z_base = 22.0

    # Bottom keystone foot protruding underneath lowest plinth
    sculpture.extend(
        draw_keystone_segment(
            hx=key_hx,
            hy=key_hy,
            z0=0.0,
            z1=z_base + 5.0,
            chamfer=3.4,
            ox=ox,
            oy=oy,
            left_fill=f"url(#key-l-{tid})",
            right_fill=f"url(#key-r-{tid})",
            top_fill=None,
            corner_fill=p["key_corner"],
            spec_stroke=p["key_spec"],
            edge_stroke=p["key_edge"],
            shadow_band_z1=9.0,
        )
    )

    # Three stacked stratigraphic plinths interleaved with the piercing keystone shaft
    for idx in range(3):
        z0 = z_base + idx * (slab_h + gap)
        z1 = z0 + slab_h
        sculpture.extend(
            draw_slab_with_hole(
                hx=slab_hx,
                hy=slab_hy,
                hole_hx=hole_hx,
                hole_hy=hole_hy,
                z0=z0,
                z1=z1,
                chamfer=2.8,
                ox=ox,
                oy=oy,
                top_fill=f"url(#slab-t-{tid})",
                left_fill=f"url(#slab-l-{tid})",
                right_fill=f"url(#slab-r-{tid})",
                chamfer_left_fill=p["slab_ch_l"],
                chamfer_right_fill=p["slab_ch_r"],
                edge_stroke=p["slab_edge"],
                top_spec=p["slab_spec"],
                hole_fill=p["hole_fill"],
                hole_rim=p["hole_rim"],
                draft_stroke=p["draft_stroke"] if idx in (0, 2) else None,
                shadow_alpha=0.0,
            )
        )

        if idx < 2:
            # Shaft segment rising from inside this plinth socket up beneath the next slab
            sculpture.extend(
                draw_keystone_segment(
                    hx=key_hx,
                    hy=key_hy,
                    z0=z1 - 1.2,
                    z1=z1 + gap + 6.0,
                    chamfer=3.4,
                    ox=ox,
                    oy=oy,
                    left_fill=f"url(#key-l-{tid})",
                    right_fill=f"url(#key-r-{tid})",
                    top_fill=None,
                    corner_fill=p["key_corner"],
                    spec_stroke=p["key_spec"],
                    edge_stroke=p["key_edge"],
                    shadow_band_z1=12.0,
                )
            )
        else:
            # Forged keystone crown rising cleanly above the top stratigraphic plinth
            sculpture.extend(
                draw_keystone_segment(
                    hx=key_hx,
                    hy=key_hy,
                    z0=z1 - 1.2,
                    z1=z1 + 34.0,
                    chamfer=3.4,
                    ox=ox,
                    oy=oy,
                    left_fill=f"url(#key-l-{tid})",
                    right_fill=f"url(#key-r-{tid})",
                    top_fill=f"url(#key-t-{tid})",
                    corner_fill=p["key_corner"],
                    spec_stroke=p["key_spec"],
                    edge_stroke=p["key_edge"],
                    core_class="ember-core",
                )
            )

    contours_xml = "\n".join(stratigraphic_contours(p["contour"], float(p["contour_op"]), is_dark))
    dots_xml = "\n".join(dot_matrix(278.0, 148.0, p["dot"], float(p["dot_op"])))
    sculpture_xml = "\n".join(sculpture)

    # Extra crisp warm rim halo behind the emblem on dark theme
    halo_xml = ""
    crown_glow_def = ""
    if is_dark:
        halo_xml = (
            '    <ellipse cx="278" cy="148" rx="165" ry="126" fill="url(#emblem-aura-dark)" />\n'
            '    <circle cx="278" cy="106" r="82" fill="url(#crown-glow-dark)" class="ember-glow" />'
        )
        crown_glow_def = (
            '\n    <radialGradient id="crown-glow-dark" cx="50%" cy="50%" r="50%">\n'
            '      <stop offset="0%" stop-color="#F6BA84" stop-opacity="0.22" />\n'
            '      <stop offset="55%" stop-color="#E6825C" stop-opacity="0.06" />\n'
            '      <stop offset="100%" stop-color="#151310" stop-opacity="0" />\n'
            '    </radialGradient>\n'
        )
    else:
        halo_xml = (
            '    <ellipse cx="278" cy="148" rx="165" ry="120" fill="url(#emblem-aura-light)" />'
        )

    svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {HEIGHT}" width="{WIDTH}" height="{HEIGHT}" role="img" aria-labelledby="ignatius-{tid}-title ignatius-{tid}-desc">
  <title id="ignatius-{tid}-title">{p['title']}</title>
  <desc id="ignatius-{tid}-desc">{p['desc']}</desc>
  <style>
    .horizon-rule {{ transform-origin: 454px 186px; animation: rule-in 1.0s cubic-bezier(0.22, 1, 0.36, 1) 0.15s both; }}
    .ember-glow {{ animation: ember-breathe 4.6s ease-in-out infinite; }}
    .ember-core {{ animation: core-sheen 4.6s ease-in-out infinite; }}
    @keyframes rule-in {{ from {{ transform: scaleX(0); opacity: 0.25; }} to {{ transform: scaleX(1); opacity: 1; }} }}
    @keyframes ember-breathe {{ 0%, 100% {{ opacity: 0.72; }} 50% {{ opacity: 1; }} }}
    @keyframes core-sheen {{ 0%, 100% {{ filter: brightness(1); }} 50% {{ filter: brightness(1.08); }} }}
    @media (prefers-reduced-motion: reduce) {{
      .horizon-rule, .ember-glow, .ember-core {{ animation: none; }}
    }}
  </style>
  <defs>
    <clipPath id="plaque-clip-{tid}">
      <rect x="6" y="6" width="{WIDTH - 12}" height="{HEIGHT - 12}" rx="20" />
    </clipPath>

    <linearGradient id="bg-{tid}" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{p['bg0']}" />
      <stop offset="52%" stop-color="{p['bg1']}" />
      <stop offset="100%" stop-color="{p['bg2']}" />
    </linearGradient>

    <radialGradient id="emblem-aura-{tid}" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{p['glow_warm']}" stop-opacity="{p['glow_warm_op']}" />
      <stop offset="58%" stop-color="{p['glow_gold']}" stop-opacity="{p['glow_gold_op']}" />
      <stop offset="100%" stop-color="{p['bg1']}" stop-opacity="0" />
    </radialGradient>
{crown_glow_def}
    <radialGradient id="cool-mist-{tid}" cx="86%" cy="20%" r="46%">
      <stop offset="0%" stop-color="{p['glow_cool']}" stop-opacity="{p['glow_cool_op']}" />
      <stop offset="100%" stop-color="{p['bg1']}" stop-opacity="0" />
    </radialGradient>

    <linearGradient id="rim-{tid}" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{p['rim0']}" stop-opacity="0.92" />
      <stop offset="48%" stop-color="{p['rim1']}" stop-opacity="0.72" />
      <stop offset="100%" stop-color="{p['rim2']}" stop-opacity="0.90" />
    </linearGradient>

    <linearGradient id="rule-grad-{tid}" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="{p['rule0']}" />
      <stop offset="42%" stop-color="{p['rule1']}" />
      <stop offset="78%" stop-color="{p['rule2']}" stop-opacity="0.55" />
      <stop offset="100%" stop-color="{p['rule2']}" stop-opacity="0" />
    </linearGradient>

    <radialGradient id="shadow-{tid}" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{p['shadow_color']}" stop-opacity="{p['shadow_op']}" />
      <stop offset="68%" stop-color="{p['shadow_color']}" stop-opacity="0.16" />
      <stop offset="100%" stop-color="{p['shadow_color']}" stop-opacity="0" />
    </radialGradient>

    <linearGradient id="slab-t-{tid}" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{p['slab_top_0']}" />
      <stop offset="100%" stop-color="{p['slab_top_1']}" />
    </linearGradient>

    <linearGradient id="slab-l-{tid}" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{p['slab_left_0']}" />
      <stop offset="100%" stop-color="{p['slab_left_1']}" />
    </linearGradient>

    <linearGradient id="slab-r-{tid}" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="{p['slab_right_0']}" />
      <stop offset="100%" stop-color="{p['slab_right_1']}" />
    </linearGradient>

    <linearGradient id="key-l-{tid}" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="{p['key_left_0']}" />
      <stop offset="100%" stop-color="{p['key_left_1']}" />
    </linearGradient>

    <linearGradient id="key-r-{tid}" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="{p['key_right_0']}" />
      <stop offset="100%" stop-color="{p['key_right_1']}" />
    </linearGradient>

    <linearGradient id="key-t-{tid}" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{p['key_top_0']}" />
      <stop offset="100%" stop-color="{p['key_top_1']}" />
    </linearGradient>

    <linearGradient id="spark-grad-{tid}" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{p['spark_hi']}" />
      <stop offset="100%" stop-color="{p['spark']}" />
    </linearGradient>
  </defs>

  <!-- Gallery plaque shell -->
  <rect x="6" y="6" width="{WIDTH - 12}" height="{HEIGHT - 12}" rx="20" fill="url(#bg-{tid})" />
  <g clip-path="url(#plaque-clip-{tid})">
    <rect x="6" y="6" width="{WIDTH - 12}" height="{HEIGHT - 12}" fill="url(#cool-mist-{tid})" />
{halo_xml}

    <!-- Generative stratigraphic contours -->
{contours_xml}

    <!-- Radially faded precision drafting dot matrix -->
{dots_xml}

    <!-- Fine outer architectural inner frame (Swiss gallery print rule) -->
    <rect x="19" y="19" width="{WIDTH - 38}" height="{HEIGHT - 38}" rx="12" fill="none" stroke="{p['tick']}" stroke-width="0.6" stroke-opacity="0.24" />

    <!-- Top specular catch-light -->
    <line x1="36" y1="7" x2="{WIDTH - 36}" y2="7" stroke="{p['spec_line']}" stroke-opacity="{p['spec_op']}" stroke-width="1" />

    <!-- Corner registration marks -->
    <path d="M 32 24 H 46 M 32 24 V 38" fill="none" stroke="{p['tick']}" stroke-width="1" stroke-linecap="round" stroke-opacity="0.72" />
    <path d="M {WIDTH - 32} 24 H {WIDTH - 46} M {WIDTH - 32} 24 V 38" fill="none" stroke="{p['tick']}" stroke-width="1" stroke-linecap="round" stroke-opacity="0.72" />
    <path d="M 32 {HEIGHT - 24} H 46 M 32 {HEIGHT - 24} V {HEIGHT - 38}" fill="none" stroke="{p['tick']}" stroke-width="1" stroke-linecap="round" stroke-opacity="0.72" />
    <path d="M {WIDTH - 32} {HEIGHT - 24} H {WIDTH - 46} M {WIDTH - 32} {HEIGHT - 24} V {HEIGHT - 38}" fill="none" stroke="{p['tick']}" stroke-width="1" stroke-linecap="round" stroke-opacity="0.72" />

    <!-- Right-edge precision calibration ticks -->
    <g stroke="{p['tick']}" stroke-opacity="0.34" stroke-width="0.85">
      <line x1="{WIDTH - 34}" y1="108" x2="{WIDTH - 24}" y2="108" />
      <line x1="{WIDTH - 30}" y1="128" x2="{WIDTH - 24}" y2="128" />
      <line x1="{WIDTH - 34}" y1="148" x2="{WIDTH - 24}" y2="148" />
      <line x1="{WIDTH - 30}" y1="168" x2="{WIDTH - 24}" y2="168" />
      <line x1="{WIDTH - 34}" y1="188" x2="{WIDTH - 24}" y2="188" />
    </g>

    <!-- Quiet vertical separation rule -->
    <line x1="406" y1="60" x2="406" y2="236" stroke="{p['divider']}" stroke-width="0.85" stroke-opacity="0.52" />

    <!-- The Forged Keystone: isometric PostgreSQL stratigraphic monolith -->
    <g>
{sculpture_xml}
    </g>

    <!-- Editorial Wordmark & Colophon -->
    <g>
      <text x="456" y="76"
            font-family="ui-sans-serif, -apple-system, BlinkMacSystemFont, 'SF Pro Text', 'Inter', 'Helvetica Neue', system-ui, sans-serif"
            font-size="11.5" font-weight="600" letter-spacing="3.6" fill="{p['eyebrow']}">POSTGRESQL</text>
      <circle cx="595" cy="72" r="1.8" fill="{p['eyebrow']}" fill-opacity="0.78" />
      <text x="610" y="76"
            font-family="ui-sans-serif, -apple-system, BlinkMacSystemFont, 'SF Pro Text', 'Inter', 'Helvetica Neue', system-ui, sans-serif"
            font-size="11.5" font-weight="600" letter-spacing="3.6" fill="{p['eyebrow']}">TERMINAL WORKBENCH</text>

      <text x="452" y="152"
            font-family="'New York', 'Iowan Old Style', 'Apple Garamond', Baskerville, Georgia, 'Times New Roman', serif"
            font-size="84" font-weight="500" letter-spacing="-1.6" fill="{p['wordmark']}">Ignatius<tspan fill="{p['spark']}">.</tspan></text>

      <!-- Sculpted ember diamond anchor + tapered luminous horizon rule -->
      <polygon points="456,182 461,187 456,192 451,187" fill="url(#spark-grad-{tid})" />
      <rect class="horizon-rule" x="469" y="186.2" width="560" height="1.5" rx="0.75" fill="url(#rule-grad-{tid})" />

      <!-- Serene editorial subtitle -->
      <text x="456" y="218"
            font-family="'New York', 'Iowan Old Style', Baskerville, Georgia, 'Times New Roman', serif"
            font-style="italic" font-size="22.5" letter-spacing="0.2" fill="{p['subtitle']}">The PostgreSQL workbench for your terminal.</text>

      <!-- Minimal Swiss colophon line with explicit optical coordinates -->
      <g font-family="ui-monospace, 'SF Mono', Menlo, Consolas, monospace" font-size="10.5" font-weight="500" letter-spacing="1.8" fill="{p['colophon']}">
        <text x="456" y="248">PG 14-18</text>
        <circle cx="543" cy="244.5" r="1.6" fill="{p['colophon_dot']}" fill-opacity="0.88" />
        <text x="560" y="248">LOCAL-FIRST</text>
        <circle cx="677" cy="244.5" r="1.6" fill="{p['colophon_dot']}" fill-opacity="0.88" />
        <text x="694" y="248">ZERO TELEMETRY</text>
        <circle cx="841" cy="244.5" r="1.6" fill="{p['colophon_dot']}" fill-opacity="0.88" />
        <text x="858" y="248">APACHE-2.0</text>
      </g>
    </g>
  </g>

  <!-- Crisp outer architectural bevel border -->
  <rect x="6.5" y="6.5" width="{WIDTH - 13}" height="{HEIGHT - 13}" rx="19.5" fill="none" stroke="url(#rim-{tid})" stroke-width="1" />
</svg>
"""
    return svg


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    for theme in ("dark", "light"):
        target = OUT_DIR / f"banner-{theme}.svg"
        target.write_text(render_banner(theme), encoding="utf-8")
        print(f"wrote {target.relative_to(REPO_ROOT)} ({target.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
