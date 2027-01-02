/* Ignatius showcase site interactions.
 * 100% local, zero network requests, deterministic QA URL hooks:
 *   ?p=<0..1>           Scroll progress along document
 *   ?screenshot=1       Disable smoothing, populate window.__QA_TEXT_BOXES__, mark body#screenshot-ready
 *   ?reducedMotion=1    Force static frames and disable parallax transforms
 *   ?theme=atelier|paper Force site polarity
 */

(function () {
  "use strict";

  var params = new URLSearchParams(window.location.search);
  var screenshotMode = params.get("screenshot") === "1";
  var forcedReduced = params.get("reducedMotion") === "1";
  var mqReduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)");

  function isReducedMotion() {
    return forcedReduced || Boolean(mqReduced && mqReduced.matches);
  }

  // Exact palettes sourced directly from src/ui/theme.rs
  var THEMES = {
    atelier: {
      name: "atelier",
      desc: "Warm obsidian-espresso dark surfaces with terracotta focus and eucalyptus accents. Built-in default.",
      img: "assets/screenshots/workbench-atelier.png",
      alt: "The Ignatius workbench rendered in the atelier theme: warm espresso dark surfaces with terracotta focus accent and 14-row sorted result grid.",
      tokens: [
        ["Surface", "#141210"],
        ["SurfacePane", "#1B1917"],
        ["Text", "#F2ECE1"],
        ["Muted", "#ADA396"],
        ["Focus", "#E6825C"],
        ["Success", "#84C59F"],
        ["Warning", "#E6BD6A"],
        ["Danger", "#EB847D"]
      ]
    },
    paper: {
      name: "paper",
      desc: "Warm archival rag-paper light surfaces with burnt sienna, Prussian slate and forest ink.",
      img: "assets/screenshots/workbench-paper.png",
      alt: "The Ignatius workbench rendered in the paper theme: warm light archival paper surfaces with sienna focus accent and multi-tab SQL editor.",
      tokens: [
        ["Surface", "#EAE3D5"],
        ["SurfacePane", "#F6F1E7"],
        ["Text", "#1E1B18"],
        ["Muted", "#4B443C"],
        ["Focus", "#9A3115"],
        ["Success", "#18593B"],
        ["Warning", "#714304"],
        ["Danger", "#961B21"]
      ]
    },
    dark: {
      name: "dark",
      desc: "Deep midnight slate surfaces with crisp ice-blue focus and balanced syntax accents.",
      img: "assets/screenshots/workbench-overview.png",
      alt: "The Ignatius workbench rendered in the dark theme: deep midnight slate surfaces with blue focus border and [PROD] marker.",
      tokens: [
        ["Surface", "#11131D"],
        ["SurfacePane", "#1B1E2E"],
        ["Text", "#E6E9EF"],
        ["Muted", "#9AA4B2"],
        ["Focus", "#82AAFF"],
        ["Success", "#77D4A3"],
        ["Warning", "#E6B450"],
        ["Danger", "#FF8F8F"]
      ]
    },
    light: {
      name: "light",
      desc: "Crisp cool daylight surfaces designed for bright rooms rather than inverted from dark.",
      img: "assets/screenshots/workbench-light.png",
      alt: "The Ignatius workbench rendered in the light theme: cool daylight surfaces with royal blue focus accent and crisp dark ink.",
      tokens: [
        ["Surface", "#E6E9EF"],
        ["SurfacePane", "#F4F6F9"],
        ["Text", "#1A1E26"],
        ["Muted", "#555E6B"],
        ["Focus", "#1E4FBD"],
        ["Success", "#0E633E"],
        ["Warning", "#7A4D00"],
        ["Danger", "#A81812"]
      ]
    },
    "field-industrial": {
      name: "field-industrial",
      desc: "Matte anodized charcoal surfaces paired with signal orange, phosphor amber and alpine sage.",
      img: "assets/screenshots/workbench-field-industrial.png",
      alt: "The Ignatius workbench rendered in the field-industrial theme: matte charcoal slate surfaces with signal orange focus and warm bone text.",
      tokens: [
        ["Surface", "#16181E"],
        ["SurfacePane", "#1C1F27"],
        ["Text", "#F4F3EF"],
        ["Muted", "#9BA3B4"],
        ["Focus", "#FF6A00"],
        ["Success", "#24C992"],
        ["Warning", "#FBBF24"],
        ["Danger", "#FF7575"]
      ]
    },
    material: {
      name: "material",
      desc: "Tonal cool dark surfaces with slate typography and soft blue, sage, amber and coral accents.",
      img: "assets/screenshots/workbench-material.png",
      alt: "The Ignatius workbench rendered in the material theme: tonal cool dark surfaces showing the empty result pane with starter keycaps.",
      tokens: [
        ["Surface", "#111318"],
        ["SurfacePane", "#191C22"],
        ["Text", "#E3E8F0"],
        ["Muted", "#9AA3B2"],
        ["Focus", "#8AB4F8"],
        ["Success", "#81C995"],
        ["Warning", "#FDD663"],
        ["Danger", "#F28B82"]
      ]
    },
    "high-contrast": {
      name: "high-contrast",
      desc: "High-contrast accessibility palette meeting 7:1+ contrast on every surface tier. Rendered as a live token specimen until a standalone PNG capture is added.",
      img: null,
      alt: "Exact high-contrast palette token specimen generated from src/ui/theme.rs.",
      tokens: [
        ["Surface", "#000000"],
        ["SurfaceOverlay", "#101010"],
        ["Text", "#FFFFFF"],
        ["Muted", "#D0D0D0"],
        ["Focus", "#FFFF00"],
        ["Success", "#5CFFA8"],
        ["Warning", "#FFFF00"],
        ["Danger", "#FF8C8C"]
      ]
    }
  };

  var TOUR_ITEMS = {
    query: {
      gif: "assets/motion/workbench-tour.gif",
      still: "assets/motion/workbench-tour-still.png",
      alt: "The workbench opens with an object tree, an empty editor and an empty result pane. The user types a query, completes the table name from a list of objects in the schema, and runs it. Nine rows land in the grid, sorted by amount_cents without running the query again.",
      summary: "Complete table names from your schema catalogue, run the query once, then sort, filter or inspect JSONB locally without hitting the server again.",
      keys: "<code>Ctrl+K Space</code> complete, <code>Ctrl+R</code> run, <code>Ctrl+K g</code> grid controls"
    },
    plan: {
      gif: "assets/motion/query-plan.gif",
      still: "assets/motion/query-plan-still.png",
      alt: "A slow join between invoices and payments is in the editor. Ctrl+K a asks for confirmation, because EXPLAIN ANALYZE runs the statement. The plan opens as a tree with a time bar on each node and names Nested Loop as the hotspot, marking invoices as estimate mismatch: 5 rows estimated, 4000 actual.",
      summary: "Request an estimated plan safely, or confirm before running EXPLAIN ANALYZE. Self-time bars name the real bottleneck instead of blaming the root node.",
      keys: "<code>Ctrl+K l</code> estimated plan, <code>Ctrl+K a</code> measured plan"
    },
    locks: {
      gif: "assets/motion/lock-chains.gif",
      still: "assets/motion/lock-chains-still.png",
      alt: "Ctrl+K j opens server activity on a production connection with six backends and two blocked. Pressing l draws the lock tree with PID 71 idle in transaction blocking PID 88 and PID 95. Pressing x drafts pg_terminate_backend in the editor without running it.",
      summary: "Draw blocked sessions as a tree rooted at the holding process. Drafting a cancel or terminate statement puts commented context in your editor without running it.",
      keys: "<code>Ctrl+K j</code> activity, <code>l</code> lock tree, <code>x</code> draft terminate SQL"
    },
    edit: {
      gif: "assets/motion/reviewed-edit.gif",
      still: "assets/motion/reviewed-edit-still.png",
      alt: "A result of 14 orders is on screen. Editing status from pending to paid opens a review displaying the primary key, old-value check and exact UPDATE statement before anything is sent. Enter runs it once and F6 refreshes the grid.",
      summary: "Inline cell edits generate a primary-key UPDATE that checks the observed old value. You review the exact statement before anything leaves your terminal.",
      keys: "<code>Ctrl+K u</code> reviewed cell update, <code>F6</code> refresh grid"
    },
    error: {
      gif: "assets/motion/error-to-fix.gif",
      still: "assets/motion/error-to-fix-still.png",
      alt: "A query with a misspelled column custmer fails. The error pane underlines the token with a caret beneath it and places the editor cursor on the word. Ctrl+D shows SQLSTATE 42703 and the server hint. After fixing the typo, five rows arrive.",
      summary: "PostgreSQL errors keep whitespace intact so carets align beneath the exact failing token. Expand server fields whenever you need the SQLSTATE or hint.",
      keys: "<code>Ctrl+D</code> toggle SQLSTATE and server details"
    },
    cancel: {
      gif: "assets/motion/cancel-query.gif",
      still: "assets/motion/cancel-query-still.png",
      alt: "A slow count runs on a production connection with a live clock. Pressing Ctrl+C changes status to Cancellation requested with the note that the server may still be running. The clock continues until PostgreSQL confirms cancellation.",
      summary: "Cancellation requested stays on screen with the timer moving until PostgreSQL answers. If the connection drops first, the outcome is reported as unknown.",
      keys: "<code>Ctrl+C</code> request server cancellation"
    },
    drift: {
      gif: "assets/motion/schema-drift.gif",
      still: "assets/motion/schema-drift-still.png",
      alt: "Ctrl+K then double quote captures a snapshot of a five-table schema and pins it as baseline. Capturing again after changes reports breaking drift for a dropped column, disabled RLS on payments and a changed type, plus a warning and an info finding.",
      summary: "Capture a SHA-256 schema snapshot, pin it as your session baseline, and grade subsequent changes as breaking, warning or information.",
      keys: "<code>Ctrl+K \"</code> capture snapshot, <code>b</code> pin baseline, <code>r</code> refresh"
    }
  };

  var html = document.documentElement;
  var header = document.getElementById("site-header");
  var heroEditorialImg = document.getElementById("hero-editorial-img");
  var heroWorkbenchImg = document.getElementById("hero-workbench-img");
  var depthKeystoneImg = document.getElementById("depth-keystone-img");
  var depthWorkbenchImg = document.getElementById("depth-workbench-img");
  var polarityBtns = document.querySelectorAll(".polarity-btn");

  function setPolarity(themeName, persist) {
    var safe = themeName === "paper" ? "paper" : "atelier";
    html.setAttribute("data-theme", safe);
    var heroBgSrc = safe === "paper"
      ? "assets/editorial/hero-paper.webp"
      : "assets/editorial/hero-atelier.webp";
    var keystoneSrc = safe === "paper"
      ? "assets/editorial/keystone-paper.webp"
      : "assets/editorial/keystone-atelier.webp";
    var heroSrc = safe === "paper"
      ? "assets/screenshots/workbench-paper.png"
      : "assets/screenshots/workbench-atelier.png";
    var heroAlt = safe === "paper"
      ? "The Ignatius workbench in the paper theme: warm light archival paper surfaces, object tree, multi-tab SQL editor, and 14-row sorted result grid."
      : "The Ignatius workbench in the atelier theme: top rail with role, host, database, and [PROD] marker, scrollable object tree, multi-tab SQL editor, and 14-row result grid sorted by amount_cents with column statistics underneath.";

    if (heroEditorialImg) {
      heroEditorialImg.src = heroBgSrc;
    }
    if (depthKeystoneImg) {
      depthKeystoneImg.src = keystoneSrc;
    }
    if (heroWorkbenchImg) {
      heroWorkbenchImg.src = heroSrc;
      heroWorkbenchImg.alt = heroAlt;
    }
    if (depthWorkbenchImg) {
      depthWorkbenchImg.src = heroSrc;
      depthWorkbenchImg.alt = heroAlt;
    }
    polarityBtns.forEach(function (btn) {
      btn.setAttribute("aria-pressed", btn.getAttribute("data-set-theme") === safe ? "true" : "false");
    });
    if (persist) {
      try {
        window.localStorage.setItem("ignatius-site-theme", safe);
      } catch (e) {
        // Ignore storage errors in restricted contexts.
      }
    }
  }

  polarityBtns.forEach(function (btn) {
    btn.addEventListener("click", function () {
      setPolarity(btn.getAttribute("data-set-theme"), true);
    });
  });

  // Sync initial images & button states with <head> script choice
  setPolarity(html.getAttribute("data-theme") || "atelier", false);

  // Accessible tablist wiring (roving tabindex + arrow keys)
  function wireTablist(containerId, onSelect) {
    var list = document.getElementById(containerId);
    if (!list) return;
    var tabs = Array.prototype.slice.call(list.querySelectorAll('[role="tab"]'));

    function activate(tab) {
      tabs.forEach(function (t) {
        var active = t === tab;
        t.setAttribute("aria-selected", active ? "true" : "false");
        t.setAttribute("tabindex", active ? "0" : "-1");
      });
      onSelect(tab);
    }

    tabs.forEach(function (tab, idx) {
      tab.addEventListener("click", function () {
        activate(tab);
      });
      tab.addEventListener("keydown", function (e) {
        var nextIdx = idx;
        if (e.key === "ArrowRight") nextIdx = (idx + 1) % tabs.length;
        else if (e.key === "ArrowLeft") nextIdx = (idx - 1 + tabs.length) % tabs.length;
        else if (e.key === "Home") nextIdx = 0;
        else if (e.key === "End") nextIdx = tabs.length - 1;
        else return;
        e.preventDefault();
        tabs[nextIdx].focus();
        activate(tabs[nextIdx]);
      });
    });
  }

  // Workflow tour tabs
  var tourPanel = document.getElementById("tour-panel");
  var tourSource = document.getElementById("tour-source");
  var tourImg = document.getElementById("tour-img");
  var tourSummary = document.getElementById("tour-summary");
  var tourKeys = document.getElementById("tour-keys");

  function selectTour(key, tabId) {
    var item = TOUR_ITEMS[key];
    if (!item) return;
    if (tourSource) tourSource.srcset = item.still;
    if (tourImg) {
      tourImg.src = isReducedMotion() ? item.still : item.gif;
      tourImg.alt = item.alt;
    }
    if (tourSummary) tourSummary.textContent = item.summary;
    if (tourKeys) tourKeys.innerHTML = item.keys;
    if (tourPanel && tabId) tourPanel.setAttribute("aria-labelledby", tabId);
  }

  wireTablist("tour-tabs", function (tab) {
    selectTour(tab.getAttribute("data-tour"), tab.id);
  });

  // Ensure ?reducedMotion=1 swaps all motion GIFs to static PNG posters immediately
  function applyStaticPostersIfReduced() {
    if (!isReducedMotion()) return;
    if (tourImg) {
      var activeTab = document.querySelector('#tour-tabs [aria-selected="true"]');
      var key = activeTab ? activeTab.getAttribute("data-tour") : "query";
      if (TOUR_ITEMS[key]) tourImg.src = TOUR_ITEMS[key].still;
    }
    var pickerImg = document.getElementById("picker-img");
    if (pickerImg) pickerImg.src = "assets/motion/theme-picker-still.png";
  }

  // 7-theme workbench preview tabs
  var themePanel = document.getElementById("theme-panel");
  var themePreviewImg = document.getElementById("theme-preview-img");
  var hcSpecimen = document.getElementById("high-contrast-specimen");
  var themeDesc = document.getElementById("theme-desc");
  var themeToml = document.getElementById("theme-toml");
  var themeSwatches = document.getElementById("theme-swatches");

  function renderThemePreview(key, tabId) {
    var data = THEMES[key];
    if (!data) return;
    if (themePanel && tabId) themePanel.setAttribute("aria-labelledby", tabId);
    if (data.img) {
      themePreviewImg.src = data.img;
      themePreviewImg.alt = data.alt;
      themePreviewImg.hidden = false;
      hcSpecimen.hidden = true;
    } else {
      themePreviewImg.hidden = true;
      hcSpecimen.hidden = false;
    }
    if (themeDesc) themeDesc.textContent = data.desc;
    if (themeToml) themeToml.textContent = '[ui]\ntheme = "' + data.name + '"';
    if (themeSwatches) {
      themeSwatches.innerHTML = "";
      data.tokens.forEach(function (pair) {
        var wrap = document.createElement("div");
        wrap.className = "swatch-item";
        var bar = document.createElement("div");
        bar.className = "swatch-bar";
        bar.style.backgroundColor = pair[1];
        bar.setAttribute("aria-hidden", "true");
        var dt = document.createElement("dt");
        dt.textContent = pair[0];
        var dd = document.createElement("dd");
        dd.textContent = pair[1];
        wrap.appendChild(bar);
        wrap.appendChild(dt);
        wrap.appendChild(dd);
        themeSwatches.appendChild(wrap);
      });
    }
  }

  wireTablist("theme-tabs", function (tab) {
    renderThemePreview(tab.getAttribute("data-preview-theme"), tab.id);
  });
  renderThemePreview("atelier", "theme-tab-atelier");

  // Copy buttons for build commands
  document.querySelectorAll(".copy-btn").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var target = document.getElementById(btn.getAttribute("data-copy-target"));
      if (!target) return;
      var text = target.textContent.trim();
      var original = btn.textContent;
      function done() {
        btn.textContent = "Copied";
        window.setTimeout(function () { btn.textContent = original; }, 1600);
      }
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).then(done).catch(function () {
          btn.textContent = "Select text";
          window.setTimeout(function () { btn.textContent = original; }, 1600);
        });
      } else {
        btn.textContent = "Select text";
        window.setTimeout(function () { btn.textContent = original; }, 1600);
      }
    });
  });

  // Scroll-linked header state & layered 2.5D depth stage (monotonic, zero yo-yo)
  var depthTrack = document.getElementById("depth-stage");
  var heroStage = document.querySelector('[data-parallax="hero-stage"]');
  var planeFar = document.querySelector('[data-depth="far"]');
  var keystoneSculpture = document.querySelector(".keystone-sculpture");
  var beats = Array.prototype.slice.call(document.querySelectorAll(".depth-beat"));
  var shots = Array.prototype.slice.call(document.querySelectorAll(".depth-shot"));

  function clamp(v, min, max) {
    return v < min ? min : (v > max ? max : v);
  }

  function updateHeader() {
    if (!header) return;
    header.classList.toggle("is-scrolled", window.scrollY > 24);
  }

  function updateDepthStage() {
    updateHeader();
    if (isReducedMotion() || window.innerWidth <= 960) {
      return;
    }

    var sy = window.scrollY;
    if (heroStage) {
      var heroShift = clamp(sy * 0.08, 0, 56);
      heroStage.style.transform = "translate3d(0," + heroShift.toFixed(2) + "px,0)";
    }

    if (!depthTrack) return;
    var rect = depthTrack.getBoundingClientRect();
    var scrollable = rect.height - window.innerHeight;
    var p = scrollable > 0 ? clamp(-rect.top / scrollable, 0, 1) : 0;

    if (planeFar) {
      planeFar.style.transform = "translate3d(0," + ((p - 0.5) * -46).toFixed(2) + "px,0)";
    }
    if (keystoneSculpture) {
      var scale = 1 + p * 0.05;
      keystoneSculpture.style.transform = "translate3d(0," + (p * -32).toFixed(2) + "px,0) scale(" + scale.toFixed(4) + ")";
    }

    var activeIdx = p < 0.34 ? 0 : (p < 0.68 ? 1 : 2);
    beats.forEach(function (el, idx) {
      el.classList.toggle("is-active", idx === activeIdx);
    });
    shots.forEach(function (el, idx) {
      el.classList.toggle("is-active", idx === activeIdx);
    });
  }

  var ticking = false;
  function onScroll() {
    if (ticking) return;
    ticking = true;
    window.requestAnimationFrame(function () {
      updateDepthStage();
      ticking = false;
    });
  }

  window.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("resize", updateDepthStage, { passive: true });

  // Deterministic ?p=<0..1> scroll hook and ?screenshot=1 QA readiness
  function collectTextBoxes() {
    var boxes = [];
    var selectors = "h1, h2, .hero-lead, .site-nav a, .brand-wordmark, .cta-primary, .tab[aria-selected='true'], .safety-item dt";
    document.querySelectorAll(selectors).forEach(function (el) {
      var r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) return;
      if (r.bottom < 0 || r.top > window.innerHeight) return;
      var cs = window.getComputedStyle(el);
      if (cs.visibility === "hidden" || parseFloat(cs.opacity) < 0.2) return;
      boxes.push({
        label: (el.textContent || "").trim().slice(0, 40),
        color: cs.color,
        fontSize: parseFloat(cs.fontSize),
        fontWeight: cs.fontWeight,
        x0: Math.round(r.left),
        y0: Math.round(r.top),
        x1: Math.round(r.right),
        y1: Math.round(r.bottom)
      });
    });
    return boxes;
  }

  function applyInitialHooks() {
    applyStaticPostersIfReduced();

    var pParam = params.get("p");
    if (pParam !== null && !Number.isNaN(Number(pParam))) {
      var p = clamp(parseFloat(pParam), 0, 1);
      var maxScroll = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
      window.scrollTo(0, Math.round(p * maxScroll));
    }

    updateDepthStage();

    if (screenshotMode) {
      var imgs = Array.prototype.slice.call(document.querySelectorAll("img:not([hidden])"));
      var waits = imgs.map(function (img) {
        if (img.loading === "lazy") return Promise.resolve();
        if (img.complete && img.naturalWidth > 0) return Promise.resolve();
        return new Promise(function (resolve) {
          img.addEventListener("load", resolve, { once: true });
          img.addEventListener("error", resolve, { once: true });
          window.setTimeout(resolve, 2500);
        });
      });
      var fontsReady = (document.fonts && document.fonts.ready) ? document.fonts.ready : Promise.resolve();
      Promise.all([fontsReady].concat(waits)).then(function () {
        window.requestAnimationFrame(function () {
          window.requestAnimationFrame(function () {
            window.__QA_TEXT_BOXES__ = collectTextBoxes();
            var overflow = Math.max(0, document.documentElement.scrollWidth - window.innerWidth);
            document.body.setAttribute("data-qa-overflow", String(overflow));
            document.body.id = "screenshot-ready";
          });
        });
      });
    }
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", applyInitialHooks);
  } else {
    applyInitialHooks();
  }
})();
