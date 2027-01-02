#!/usr/bin/env python3
"""Serve site/ locally and run static, contrast, overflow, and CDP Chrome screenshot QA.

Uses Python 3 stdlib only plus Google Chrome on macOS (zero external packages).
"""

from __future__ import annotations

import argparse
import base64
import functools
import hashlib
import http.server
import json
import os
import re
import socket
import socketserver
import struct
import subprocess
import tempfile
import threading
import time
import urllib.request
from pathlib import Path
from typing import Any

CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
SITE_DIR = Path(__file__).resolve().parent.parent
TEXT_FILES = ["index.html", "styles.css", "app.js", "README.md"]

CAPTURES = [
    ("opening_atelier_1440x900.png", 1440, 900, False, "?theme=atelier&screenshot=1&p=0"),
    ("scrolled_depth_1440x900.png", 1440, 900, False, "?theme=atelier&screenshot=1&p=0.22"),
    ("scrolled_depth_beat2_1440x900.png", 1440, 900, False, "?theme=atelier&screenshot=1&p=0.32"),
    ("scrolled_tour_1440x900.png", 1440, 900, False, "?theme=atelier&screenshot=1&p=0.50"),
    ("scrolled_themes_1440x900.png", 1440, 900, False, "?theme=atelier&screenshot=1&p=0.68"),
    ("scrolled_build_1440x900.png", 1440, 900, False, "?theme=atelier&screenshot=1&p=1"),
    ("opening_paper_1440x900.png", 1440, 900, False, "?theme=paper&screenshot=1&p=0"),
    ("scrolled_depth_paper_1440x900.png", 1440, 900, False, "?theme=paper&screenshot=1&p=0.22"),
    ("opening_atelier_1366x768.png", 1366, 768, False, "?theme=atelier&screenshot=1&p=0"),
    ("opening_atelier_390x844.png", 390, 844, True, "?theme=atelier&screenshot=1&p=0"),
    ("reduced_motion_1440x900.png", 1440, 900, False, "?theme=atelier&screenshot=1&reducedMotion=1&p=0.22"),
]

CONTRAST_PAIRS = [
    ("atelier body/bg", "#F2ECE1", "#141210", 4.5),
    ("atelier muted/bg", "#ADA396", "#141210", 4.5),
    ("atelier muted/surface", "#ADA396", "#1B1917", 4.5),
    ("atelier accent/bg", "#E6825C", "#141210", 4.5),
    ("atelier cta-ink/accent", "#141210", "#E6825C", 4.5),
    ("atelier header/bg", "#FAF5EC", "#141210", 4.5),
    ("paper body/bg", "#1E1B18", "#EAE3D5", 4.5),
    ("paper muted/bg", "#4B443C", "#EAE3D5", 4.5),
    ("paper muted/surface", "#4B443C", "#F6F1E7", 4.5),
    ("paper accent/bg", "#9A3115", "#EAE3D5", 4.5),
    ("paper cta-ink/accent", "#F6F1E7", "#9A3115", 4.5),
    ("paper header/bg", "#14110F", "#EAE3D5", 4.5),
]


def hex_to_rgb(h: str) -> tuple[int, int, int]:
    h = h.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))


def rel_luminance(hex_color: str) -> float:
    def ch(v: int) -> float:
        x = v / 255.0
        return x / 12.92 if x <= 0.03928 else ((x + 0.055) / 1.055) ** 2.4

    r, g, b = hex_to_rgb(hex_color)
    return 0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)


def contrast_ratio(fg: str, bg: str) -> float:
    a, b = rel_luminance(fg), rel_luminance(bg)
    hi, lo = max(a, b), min(a, b)
    return (hi + 0.05) / (lo + 0.05)


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, format: str, *args: object) -> None:
        return


class SimpleCDP:
    """Minimal RFC 6455 WebSocket client for Chrome DevTools Protocol."""

    def __init__(self, ws_url: str) -> None:
        m = re.match(r"ws://([^:/]+):(\d+)(/.*)", ws_url)
        if not m:
            raise ValueError(f"Unsupported WS URL: {ws_url}")
        host, port_s, path = m.groups()
        self.sock = socket.create_connection((host, int(port_s)), timeout=20)
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        req = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: {host}:{port_s}\r\n"
            f"Upgrade: websocket\r\n"
            f"Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            f"Sec-WebSocket-Version: 13\r\n\r\n"
        )
        self.sock.sendall(req.encode("ascii"))
        buf = b""
        while b"\r\n\r\n" not in buf:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise RuntimeError("WebSocket handshake closed")
            buf += chunk
        header_end = buf.index(b"\r\n\r\n") + 4
        headers = buf[:header_end].decode("ascii", errors="ignore")
        expect = base64.b64encode(
            hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")).digest()
        ).decode("ascii")
        if expect not in headers:
            raise RuntimeError(f"Bad WebSocket accept header: {headers[:200]}")
        self.buf = buf[header_end:]
        self.next_id = 1

    def _read_exact(self, n: int) -> bytes:
        while len(self.buf) < n:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise RuntimeError("WebSocket closed")
            self.buf += chunk
        out = self.buf[:n]
        self.buf = self.buf[n:]
        return out

    def _send_frame(self, payload: bytes) -> None:
        mask = os.urandom(4)
        length = len(payload)
        header = bytearray([0x81])
        if length < 126:
            header.append(0x80 | length)
        elif length < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", length))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", length))
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
        self.sock.sendall(bytes(header) + mask + masked)

    def _recv_frame(self) -> str:
        while True:
            b0, b1 = self._read_exact(2)
            opcode = b0 & 0x0F
            length = b1 & 0x7F
            if length == 126:
                length = struct.unpack("!H", self._read_exact(2))[0]
            elif length == 127:
                length = struct.unpack("!Q", self._read_exact(8))[0]
            data = self._read_exact(length)
            if opcode == 0x09:  # ping
                continue
            if opcode == 0x08:  # close
                raise RuntimeError("WebSocket closed by server")
            if opcode == 0x01:
                return data.decode("utf-8")

    def call(self, method: str, params: dict[str, Any] | None = None) -> dict[str, Any]:
        cid = self.next_id
        self.next_id += 1
        msg = json.dumps({"id": cid, "method": method, "params": params or {}})
        self._send_frame(msg.encode("utf-8"))
        while True:
            raw = self._recv_frame()
            obj = json.loads(raw)
            if obj.get("id") == cid:
                if "error" in obj:
                    raise RuntimeError(f"CDP error for {method}: {obj['error']}")
                return obj.get("result", {})

    def close(self) -> None:
        try:
            self.sock.close()
        except OSError:
            pass


def run_static_checks() -> list[str]:
    failures: list[str] = []

    for name in TEXT_FILES:
        path = SITE_DIR / name
        text = path.read_text(encoding="utf-8")
        if "\u2014" in text:
            failures.append(f"{name}: contains Unicode em dash (U+2014)")
        if "\u2013" in text:
            failures.append(f"{name}: contains Unicode en dash (U+2013)")

    css = (SITE_DIR / "styles.css").read_text(encoding="utf-8")
    if re.search(r"transition\s*:\s*all\b", css):
        failures.append("styles.css: contains forbidden 'transition: all'")
    if re.search(r"@import\b|url\(\s*['\"]?https?:", css):
        failures.append("styles.css: contains external URL reference")
    if re.search(r"#(?:000000|000\b|ffffff|fff\b)", css, re.IGNORECASE):
        failures.append("styles.css: contains pure black/white hex token")

    html = (SITE_DIR / "index.html").read_text(encoding="utf-8")
    if re.search(r'<link[^>]+href=["\']https?:', html, re.IGNORECASE):
        failures.append("index.html: contains external stylesheet/font link")
    if re.search(r'<script[^>]+src=["\']https?:', html, re.IGNORECASE):
        failures.append("index.html: contains external script src")
    if re.search(r'<img[^>]+src=["\']https?:', html, re.IGNORECASE):
        failures.append("index.html: contains external img src")

    js = (SITE_DIR / "app.js").read_text(encoding="utf-8")
    for ref in sorted(set(re.findall(r"assets/[a-zA-Z0-9_./-]+", html + "\n" + js))):
        if not (SITE_DIR / ref).is_file():
            failures.append(f"Missing synced asset: {ref}")

    print("Contrast checks:")
    for label, fg, bg, minimum in CONTRAST_PAIRS:
        ratio = contrast_ratio(fg, bg)
        status = "PASS" if ratio >= minimum else "FAIL"
        print(f"  [{status}] {label}: {ratio:.2f}:1 (min {minimum:.1f}:1)")
        if ratio < minimum:
            failures.append(f"Contrast {label}: {ratio:.2f}:1 < {minimum:.1f}:1")

    return failures


def wait_for_debug_url(port_file: Path, timeout: float = 15.0) -> str:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if port_file.is_file():
            lines = port_file.read_text(encoding="utf-8").splitlines()
            if lines:
                port = lines[0].strip()
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=2) as resp:
                        tabs = json.loads(resp.read().decode("utf-8"))
                        for tab in tabs:
                            if tab.get("type") == "page" and "webSocketDebuggerUrl" in tab:
                                return tab["webSocketDebuggerUrl"]
                except Exception:
                    pass
        time.sleep(0.1)
    raise RuntimeError("Timed out waiting for Chrome DevTools endpoint")


def capture_views(out_dir: Path) -> list[str]:
    failures: list[str] = []
    if not Path(CHROME).is_file():
        return [f"Google Chrome not found at {CHROME}"]

    out_dir.mkdir(parents=True, exist_ok=True)
    handler = functools.partial(QuietHandler, directory=str(SITE_DIR))
    with socketserver.TCPServer(("127.0.0.1", 0), handler) as httpd:
        http_port = httpd.server_address[1]
        thread = threading.Thread(target=httpd.serve_forever, daemon=True)
        thread.start()

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            proc = subprocess.Popen(
                [
                    CHROME,
                    "--headless=new",
                    "--disable-gpu",
                    "--hide-scrollbars",
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--remote-debugging-port=0",
                    f"--user-data-dir={tmp_path}",
                    "about:blank",
                ],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            try:
                ws_url = wait_for_debug_url(tmp_path / "DevToolsActivePort")
                cdp = SimpleCDP(ws_url)
                cdp.call("Page.enable")
                cdp.call("Runtime.enable")

                for filename, width, height, mobile, query in CAPTURES:
                    cdp.call(
                        "Emulation.setDeviceMetricsOverride",
                        {
                            "width": width,
                            "height": height,
                            "deviceScaleFactor": 1,
                            "mobile": mobile,
                        },
                    )
                    url = f"http://127.0.0.1:{http_port}/{query}"
                    cdp.call("Page.navigate", {"url": url})

                    # Wait for screenshot-ready marker
                    ready = False
                    for _ in range(80):
                        res = cdp.call(
                            "Runtime.evaluate",
                            {
                                "expression": "document.body && document.body.id === 'screenshot-ready'",
                                "returnByValue": True,
                            },
                        )
                        if res.get("result", {}).get("value") is True:
                            ready = True
                            break
                        time.sleep(0.1)

                    if not ready:
                        failures.append(f"{filename}: screenshot-ready timeout")
                        continue

                    # Force scroll position via CDP eval if ?p= provided
                    m = re.search(r"[?&]p=([0-9.]+)", query)
                    p_val = float(m.group(1)) if m else 0.0
                    cdp.call(
                        "Runtime.evaluate",
                        {
                            "expression": f"""
                              (function() {{
                                var maxY = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
                                window.scrollTo(0, Math.round({p_val} * maxY));
                                window.dispatchEvent(new Event('scroll'));
                                return document.documentElement.scrollWidth - window.innerWidth;
                              }})()
                            """,
                            "returnByValue": True,
                        },
                    )
                    time.sleep(0.25)

                    # Read overflow & metrics
                    metrics = cdp.call(
                        "Runtime.evaluate",
                        {
                            "expression": """
                              (function() {
                                var h1 = document.querySelector('h1');
                                var hdr = document.querySelector('.site-header');
                                return {
                                  innerWidth: window.innerWidth,
                                  overflow: Math.max(0, document.documentElement.scrollWidth - window.innerWidth),
                                  scrollY: Math.round(window.scrollY),
                                  scrollH: document.documentElement.scrollHeight,
                                  h1Size: h1 ? parseFloat(getComputedStyle(h1).fontSize) : 0,
                                  hdrH: hdr ? Math.round(hdr.getBoundingClientRect().height) : 0
                                };
                              })()
                            """,
                            "returnByValue": True,
                        },
                    ).get("result", {}).get("value", {})

                    if metrics.get("innerWidth", width) > width + 1:
                        failures.append(
                            f"{filename}: mobile layout zoomed out (innerWidth={metrics['innerWidth']}px > {width}px)"
                        )
                    if metrics.get("overflow", 0) > 1:
                        failures.append(
                            f"{filename}: horizontal overflow {metrics['overflow']}px at {width}x{height}"
                        )

                    shot = cdp.call("Page.captureScreenshot", {"format": "png", "fromSurface": True})
                    out_path = out_dir / filename
                    out_path.write_bytes(base64.b64decode(shot["data"]))
                    size_kb = out_path.stat().st_size / 1024
                    print(
                        f"  Captured {filename} ({width}x{height}, {size_kb:.1f} KiB, "
                        f"y={metrics.get('scrollY')}, ov={metrics.get('overflow')}px, h1={metrics.get('h1Size')}px)"
                    )

                # Interactive check: switch to high-contrast theme tab and capture
                cdp.call(
                    "Emulation.setDeviceMetricsOverride",
                    {"width": 1440, "height": 900, "deviceScaleFactor": 1, "mobile": False},
                )
                cdp.call("Page.navigate", {"url": f"http://127.0.0.1:{http_port}/?theme=atelier&screenshot=1&p=0"})
                time.sleep(0.5)
                cdp.call(
                    "Runtime.evaluate",
                    {
                        "expression": """
                          (function() {
                            document.getElementById('theme-tab-high-contrast').click();
                            document.getElementById('themes').scrollIntoView({behavior: 'instant'});
                            window.dispatchEvent(new Event('scroll'));
                          })()
                        """,
                        "returnByValue": True,
                    },
                )
                time.sleep(0.35)
                hc_vis = cdp.call(
                    "Runtime.evaluate",
                    {
                        "expression": "({imgHidden: document.getElementById('theme-preview-img').hidden, imgDisplay: getComputedStyle(document.getElementById('theme-preview-img')).display, specDisplay: getComputedStyle(document.getElementById('high-contrast-specimen')).display})",
                        "returnByValue": True,
                    },
                ).get("result", {}).get("value", {})
                if hc_vis.get("imgDisplay") != "none" or hc_vis.get("specDisplay") == "none":
                    failures.append(f"high-contrast tab failed to toggle specimen: {hc_vis}")
                shot = cdp.call("Page.captureScreenshot", {"format": "png", "fromSurface": True})
                out_hc = out_dir / "themes_high_contrast_1440x900.png"
                out_hc.write_bytes(base64.b64decode(shot["data"]))
                print(f"  Captured themes_high_contrast_1440x900.png ({out_hc.stat().st_size / 1024:.1f} KiB, {hc_vis})")

                # Clean section-top capture of Workflow Tour
                cdp.call(
                    "Runtime.evaluate",
                    {
                        "expression": "document.getElementById('tour').scrollIntoView({behavior: 'instant'}); window.dispatchEvent(new Event('scroll'));",
                        "returnByValue": True,
                    },
                )
                time.sleep(0.25)
                shot_tour = cdp.call("Page.captureScreenshot", {"format": "png", "fromSurface": True})
                (out_dir / "tour_section_1440x900.png").write_bytes(base64.b64decode(shot_tour["data"]))
                print("  Captured tour_section_1440x900.png")

                # Verify reduced motion swaps GIF to static PNG
                cdp.call("Page.navigate", {"url": f"http://127.0.0.1:{http_port}/?theme=atelier&screenshot=1&reducedMotion=1&p=0"})
                time.sleep(0.5)
                rm_src = cdp.call(
                    "Runtime.evaluate",
                    {"expression": "document.getElementById('tour-img').getAttribute('src')", "returnByValue": True},
                ).get("result", {}).get("value", "")
                if not rm_src.endswith("-still.png"):
                    failures.append(f"reducedMotion=1 did not swap tour-img to still PNG: {rm_src}")
                else:
                    print(f"  Reduced-motion check PASS: tour-img={rm_src}")

                # Verify zero external requests logged in performance entries
                ext = cdp.call(
                    "Runtime.evaluate",
                    {
                        "expression": """
                          performance.getEntriesByType('resource')
                            .map(function(e){ return e.name; })
                            .filter(function(n){ return !n.startsWith('http://127.0.0.1'); })
                        """,
                        "returnByValue": True,
                    },
                ).get("result", {}).get("value", [])
                if ext:
                    failures.append(f"External network requests detected: {ext}")
                else:
                    print("  Network check PASS: 0 external resource requests.")

                cdp.close()
            finally:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                httpd.shutdown()

    return failures


def main() -> int:
    parser = argparse.ArgumentParser(description="Capture screenshots and verify site/ offline rules.")
    parser.add_argument("--out-dir", type=Path, required=True, help="Output directory for PNG screenshots")
    args = parser.parse_args()

    print("Running static checks...")
    failures = run_static_checks()
    print("Capturing screenshots via headless Chrome CDP...")
    failures.extend(capture_views(args.out_dir))

    if failures:
        print("\nFAILURES:")
        for f in failures:
            print(f"  - {f}")
        return 1

    print("\nAll static, contrast, asset, network, overflow, and screenshot checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
