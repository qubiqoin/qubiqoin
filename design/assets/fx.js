/* QUBIQOIN fx: page background, theme toggle buttons, scroll reveal, copy buttons and the
   light that follows the cursor over cards. No dependencies, nothing is fetched by script.
   theme-init.js has already set data-theme and data-fx before first paint; load this file
   with `defer` (or at the end of <body>).

   Markup it understands:
     [data-qbq-theme-toggle]   a button that flips the theme (aria-pressed mirrors "dark")
     .reveal                   fades and rises into place once, when scrolled into view
     .drift                    a slow floating decoration, paused while off-screen
     .glass                    a card; on capable pointer devices a soft light follows the cursor
     [data-copy="#id"]         a button that copies the text of the element it points to

   Works under Content-Security-Policy script-src 'self': no inline handlers, no eval. */
(function () {
  "use strict";
  var root = document.documentElement;
  var reduce = !!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  var low = root.getAttribute("data-fx") === "low";

  function each(list, fn) { Array.prototype.forEach.call(list, fn); }

  // ---- Background layer: the mesh and the grid are CSS, the grain is one small tile ----
  if (document.body && !document.querySelector(".fx-bg")) {
    var layer = document.createElement("div");
    layer.className = "fx-bg";
    layer.setAttribute("aria-hidden", "true");
    var grain = document.createElement("div");
    grain.className = "grain";
    layer.appendChild(grain);
    document.body.insertBefore(layer, document.body.firstChild);
  }

  // ---- Theme toggle ----
  function theme() { return root.getAttribute("data-theme") === "dark" ? "dark" : "light"; }
  function toggleTheme() {
    if (typeof window.qbqToggleTheme === "function") return window.qbqToggleTheme();
    // theme-init.js is missing: still switch, for this page only.
    var next = theme() === "dark" ? "light" : "dark";
    root.setAttribute("data-theme", next);
    return next;
  }
  // The name the upstream components call.
  window.fxToggleTheme = toggleTheme;

  function syncToggles() {
    var dark = theme() === "dark";
    each(document.querySelectorAll("[data-qbq-theme-toggle]"), function (btn) {
      btn.setAttribute("aria-pressed", dark ? "true" : "false");
    });
  }
  document.addEventListener("click", function (event) {
    var t = event.target;
    var btn = t && t.closest ? t.closest("[data-qbq-theme-toggle]") : null;
    if (!btn) return;
    toggleTheme();
    syncToggles();
  });
  window.addEventListener("qbq-theme", syncToggles);
  syncToggles();

  // ---- Copy buttons ----
  function copyText(text) {
    if (navigator.clipboard && navigator.clipboard.writeText) return navigator.clipboard.writeText(text);
    return new Promise(function (resolve, reject) {
      var area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.className = "sr-only";
      document.body.appendChild(area);
      area.select();
      var ok = false;
      try { ok = document.execCommand("copy"); } catch (e) { ok = false; }
      document.body.removeChild(area);
      if (ok) resolve(); else reject(new Error("copy failed"));
    });
  }
  document.addEventListener("click", function (event) {
    var t = event.target;
    var btn = t && t.closest ? t.closest("[data-copy]") : null;
    if (!btn) return;
    var source = document.querySelector(btn.getAttribute("data-copy"));
    if (!source) return;
    var text = source.getAttribute("data-copy-value") || source.textContent || "";
    copyText(text.replace(/\s+/g, "")).then(function () {
      btn.setAttribute("data-copied", "true");
      var live = btn.querySelector("[data-copy-label]");
      var before = live ? live.textContent : null;
      if (live) live.textContent = btn.getAttribute("data-copied-label") || "Copied";
      window.setTimeout(function () {
        btn.removeAttribute("data-copied");
        if (live && before !== null) live.textContent = before;
      }, 1600);
    }, function () { /* clipboard refused: leave the text selectable */ });
  });

  // ---- Scroll reveal (once) ----
  var els = document.querySelectorAll(".reveal");
  if (reduce || low || !("IntersectionObserver" in window)) {
    each(els, function (e) { e.classList.add("in"); });
  } else {
    var io = new IntersectionObserver(function (entries) {
      entries.forEach(function (en, k) {
        if (en.isIntersecting) {
          window.setTimeout(function () { en.target.classList.add("in"); }, Math.min(k, 6) * 60);
          io.unobserve(en.target);
        }
      });
    }, { rootMargin: "0px 0px -6% 0px" });
    each(els, function (e) { io.observe(e); });
  }

  // Pause drifting decorations while they are off-screen.
  var drifters = document.querySelectorAll(".drift");
  if (drifters.length && "IntersectionObserver" in window) {
    var io2 = new IntersectionObserver(function (entries) {
      entries.forEach(function (en) { en.target.classList.toggle("paused", !en.isIntersecting); });
    });
    each(drifters, function (d) { io2.observe(d); });
  }

  // ---- A soft light follows the cursor across a card and along its edge ----
  // Only on devices with a fine, hovering pointer, full effects and no reduced motion.
  // One listener for the whole page; only the card under the pointer is touched, once a frame.
  if (!reduce && !low && window.matchMedia && window.matchMedia("(hover: hover) and (pointer: fine)").matches) {
    var lit = null, pending = null, queued = false;
    var clear = function (card) { card.style.removeProperty("--mx"); card.style.removeProperty("--my"); };
    var paint = function () {
      queued = false;
      var e = pending;
      if (!e) return;
      var t = e.target, card = t && t.closest ? t.closest(".glass") : null;
      if (lit && lit !== card) clear(lit);
      lit = card;
      if (!card) return;
      var r = card.getBoundingClientRect();
      card.style.setProperty("--mx", (e.clientX - r.left).toFixed(0) + "px");
      card.style.setProperty("--my", (e.clientY - r.top).toFixed(0) + "px");
    };
    document.addEventListener("pointermove", function (e) {
      pending = e;
      if (!queued) { queued = true; window.requestAnimationFrame(paint); }
    }, { passive: true });
    document.documentElement.addEventListener("pointerleave", function () {
      if (lit) { clear(lit); lit = null; }
      pending = null;
    });
  }
})();
