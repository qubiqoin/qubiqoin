/* Preview only: fills the colour swatches from the live tokens, labels the theme toggle,
   sets the demo loaders and replays the wallet start-up sequence. */
(function () {
  "use strict";
  var root = document.documentElement;
  function each(sel, fn) { Array.prototype.forEach.call(document.querySelectorAll(sel), fn); }
  function theme() { return root.getAttribute("data-theme") === "dark" ? "dark" : "light"; }

  // ---- Swatches: colour from the token, value read back from the computed style ----
  function paintSwatches() {
    each(".pv-swatch", function (sw) {
      var token = sw.getAttribute("data-token");
      var chip = sw.querySelector(".pv-chip");
      var out = sw.querySelector("i");
      if (chip) chip.style.setProperty("--chip", "var(" + token + ")");
      if (out) out.textContent = window.getComputedStyle(sw).getPropertyValue(token).trim();
    });
  }

  function labels() {
    each("[data-theme-label]", function (el) { el.textContent = theme() === "dark" ? "Light theme" : "Dark theme"; });
    each("[data-theme-name]", function (el) { el.textContent = theme(); });
    each("[data-fx-name]", function (el) { el.textContent = root.getAttribute("data-fx") || "high"; });
  }

  function refresh() { paintSwatches(); labels(); }
  window.addEventListener("qbq-theme", refresh);
  refresh();

  // ---- Demo loaders pinned at a state ----
  each("[data-demo-progress]", function (el) {
    var opts = { status: el.getAttribute("data-demo-status") || "", progress: Number(el.getAttribute("data-demo-progress")) };
    window.QbqLoader.set(opts, el);
    if (el.hasAttribute("data-demo-done")) window.QbqLoader.done(opts.status, el);
  });

  // ---- Replay of the wallet start-up ----
  var splash = document.getElementById("demo-splash");
  var run = document.getElementById("demo-splash-run");
  var timers = [];
  function later(ms, fn) { timers.push(window.setTimeout(fn, ms)); }
  function replay() {
    timers.forEach(function (t) { window.clearTimeout(t); });
    timers = [];
    splash.removeAttribute("data-state");
    window.QbqLoader.set({ status: "Checking network", progress: null }, splash);
    later(1400, function () { window.QbqLoader.set({ status: "Verifying headers", progress: 0.08 }, splash); });
    [0.24, 0.41, 0.63, 0.82, 0.96].forEach(function (p, i) {
      later(2000 + i * 520, function () { window.QbqLoader.set({ progress: p }, splash); });
    });
    later(4800, function () { window.QbqLoader.done("Ready", splash); });
  }
  if (splash && run) run.addEventListener("click", replay);

  // ---- Screenshot mode: show a mid-sequence state in the replay box ----
  if (root.hasAttribute("data-capture") && splash) {
    window.QbqLoader.set({ status: "Verifying headers", progress: 0.41 }, splash);
  }
})();
