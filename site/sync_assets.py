#!/usr/bin/env python3
"""Copy verified Ignatius showcase assets into site/assets/ for standalone deployment.

Run from the repository root or from site/:
    python3 site/sync_assets.py
"""

from __future__ import annotations

import shutil
from pathlib import Path

SITE_DIR = Path(__file__).resolve().parent
REPO_ROOT = SITE_DIR.parent
SRC_ASSETS = REPO_ROOT / "docs" / "assets"
DST_ASSETS = SITE_DIR / "assets"

FILES = [
    "banner-dark.svg",
    "banner-light.svg",
    "icon/favicon.ico",
    "icon/favicon-32.png",
    "icon/favicon-64.png",
    "icon/apple-touch-icon.png",
    "icon/ignatius-icon-512.png",
    "screenshots/workbench-atelier.png",
    "screenshots/workbench-paper.png",
    "screenshots/workbench-overview.png",
    "screenshots/workbench-light.png",
    "screenshots/workbench-field-industrial.png",
    "screenshots/workbench-material.png",
    "screenshots/plan-explorer.png",
    "screenshots/error-diagnostics.png",
    "motion/workbench-tour.gif",
    "motion/workbench-tour-still.png",
    "motion/query-plan.gif",
    "motion/query-plan-still.png",
    "motion/lock-chains.gif",
    "motion/lock-chains-still.png",
    "motion/reviewed-edit.gif",
    "motion/reviewed-edit-still.png",
    "motion/error-to-fix.gif",
    "motion/error-to-fix-still.png",
    "motion/cancel-query.gif",
    "motion/cancel-query-still.png",
    "motion/schema-drift.gif",
    "motion/schema-drift-still.png",
    "motion/theme-picker.gif",
    "motion/theme-picker-still.png",
]


def main() -> None:
    if not SRC_ASSETS.is_dir():
        raise SystemExit(f"Source assets directory not found: {SRC_ASSETS}")

    DST_ASSETS.mkdir(parents=True, exist_ok=True)
    # Preserve committed Nano Banana editorial assets under site/assets/editorial/.
    for subdir in ("screenshots", "motion", "icon"):
        target_sub = DST_ASSETS / subdir
        if target_sub.exists():
            shutil.rmtree(target_sub)

    total_bytes = 0
    for rel in FILES:
        src = SRC_ASSETS / rel
        if not src.is_file():
            raise SystemExit(f"Missing expected asset: {src}")
        dst = DST_ASSETS / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
        total_bytes += dst.stat().st_size

    editorial_dir = DST_ASSETS / "editorial"
    editorial_count = sum(1 for p in editorial_dir.iterdir() if p.is_file()) if editorial_dir.is_dir() else 0
    mb = total_bytes / (1024 * 1024)
    print(f"Synced {len(FILES)} assets ({mb:.2f} MiB) into {DST_ASSETS} (preserved {editorial_count} editorial assets)")


if __name__ == "__main__":
    main()
