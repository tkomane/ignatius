# Ignatius showcase site

Zero-build, local-first static showcase site for Ignatius (`0.1.0-rc.6`, Apache-2.0). No external fonts, trackers, analytics, CDNs, or runtime network requests.

## Files

- `index.html`: Semantic showcase markup with Atelier dark default and Paper light toggle, layered scroll-depth stage, interactive workflow tour, 7-theme workbench preview, safety notes, reference tables, and source build instructions.
- `styles.css`: Palette tokens derived directly from `src/ui/theme.rs`, 3-size body hierarchy, explicit transition properties, and `prefers-reduced-motion` parity.
- `app.js`: Theme polarity switcher, accessible roving-tabindex tabs, monotonic scroll-depth stage driver, clipboard copy helper, and deterministic QA hooks (`?p=`, `?screenshot=1`, `?reducedMotion=1`, `?theme=`).
- `sync_assets.py`: Copies verified Ignatius banners, screenshots, and motion recordings from `../docs/assets/` into `site/assets/` so `site/` deploys standalone with zero parent paths.
- `qa/capture.py`: Stdlib Python HTTP server + headless Google Chrome screenshot, overflow, and computed-contrast verifier.

## Sync assets and preview locally

```bash
python3 site/sync_assets.py
python3 -m http.server 8124 --directory site
```

Open `http://127.0.0.1:8124/` in a browser.

## Deterministic QA hooks

- `?theme=atelier` or `?theme=paper`: Force initial page polarity.
- `?p=0.0` through `?p=1.0`: Scroll to a fractional document position and update parallax layers immediately.
- `?reducedMotion=1`: Swap animated GIF recordings for static PNG posters and collapse the sticky depth stage into a static flow.
- `?screenshot=1`: Disable scroll smoothing, wait for visible images and fonts, expose `window.__QA_TEXT_BOXES__`, and set `document.body.id = "screenshot-ready"`.

Run the automated screenshot and overflow check:

```bash
python3 site/qa/capture.py --out-dir /path/to/captures
```

## Provenance

- Design system principles and parallax/QA engineering adapted from `google-gemini/demolab` v1.3.0 (Apache-2.0), specifically `gemini-frontend-design` and `nano-banana-parallax`.
- Product palettes, screenshots, and workflow recordings come directly from Ignatius (`src/ui/theme.rs`, `docs/assets/screenshots/`, and `docs/assets/motion/`).
- Editorial backdrops and keystone monolith sculptures under `assets/editorial/` (`hero-atelier.webp`, `hero-paper.webp`, `keystone-atelier.webp`, `keystone-paper.webp`) were generated via Antigravity's built-in `image-generator` subagent (powered by Nano Banana, no `GEMINI_API_KEY` required), then optimized to WebP and edge-keyed to transparent RGBA so they blend without seams. `sync_assets.py` preserves `assets/editorial/`.
- The `high-contrast` theme tab renders an exact SVG token specimen from `src/ui/theme.rs` because no standalone PNG capture is bundled yet.
