/* QUBIQOIN loader controller.

   Websites: load this file synchronously in <head> (after theme-init.js) and put the
   overlay markup from loader.html first in <body>. The script marks <html> as loading at
   once, and removes the overlay as soon as the document is interactive (DOMContentLoaded),
   or after HARD_TIMEOUT_MS, whichever comes first. The overlay can never outlive the
   timeout, and without this script it is never shown at all.

   Wallet: use data-qbq-loader="splash" and drive it:
     QbqLoader.set({ status: "Checking network" });
     QbqLoader.set({ status: "Verifying headers", progress: 0.42 });   // 0..1, determinate
     QbqLoader.set({ progress: null });                                // back to indeterminate
     QbqLoader.done("Ready");                                          // tail lands, splash leaves

   No inline code, no eval, no network. Works under script-src 'self'. */
(function () {
  "use strict";
  var HARD_TIMEOUT_MS = 4000;   // websites: the overlay is gone after this, whatever happens
  var LEAVE_MS = 220;           // the fade in qbq-loader.css, plus a frame
  var DONE_HOLD_MS = 450;       // wallet: how long the finished mark stays before the splash leaves

  var root = document.documentElement;
  var finished = false;
  var timer = null;

  function all() { return document.querySelectorAll("[data-qbq-loader]"); }
  function each(fn) { Array.prototype.forEach.call(all(), fn); }
  function part(el, name) { return el.querySelector(".qbq-loader__" + name); }

  function clamp(value) {
    var n = Number(value);
    if (!isFinite(n)) return 0;
    return n < 0 ? 0 : (n > 1 ? 1 : n);
  }

  function setOn(el, opts) {
    if (!opts) return;
    if (typeof opts.status === "string") {
      var status = part(el, "status");
      if (status) status.textContent = opts.status;
    }
    if ("progress" in opts) {
      var bar = part(el, "bar");
      if (opts.progress === null || opts.progress === undefined) {
        el.removeAttribute("data-progress");
        el.style.removeProperty("--qbq-loader-progress");
        if (bar) { bar.hidden = true; bar.removeAttribute("aria-valuenow"); }
      } else {
        var p = clamp(opts.progress);
        el.setAttribute("data-progress", "");
        el.style.setProperty("--qbq-loader-progress", String(p));
        if (bar) {
          bar.hidden = false;
          bar.setAttribute("aria-valuenow", String(Math.round(p * 100)));
        }
      }
    }
  }

  // Websites: take the overlay away.
  function dismissOverlay() {
    if (finished) return;
    finished = true;
    if (timer !== null) { window.clearTimeout(timer); timer = null; }
    root.classList.add("qbq-leaving");
    window.setTimeout(function () {
      root.classList.remove("qbq-loading");
      root.classList.remove("qbq-leaving");
      each(function (el) {
        if (el.getAttribute("data-qbq-loader") === "overlay" && el.parentNode) el.parentNode.removeChild(el);
      });
    }, LEAVE_MS);
  }

  // Wallet: finish a splash (or any loader given as the second argument).
  function done(status, target) {
    var list = target ? [target] : Array.prototype.filter.call(all(), function (el) {
      return el.getAttribute("data-qbq-loader") === "splash";
    });
    list.forEach(function (el) {
      if (el.hasAttribute("data-progress")) setOn(el, { progress: 1 });
      el.setAttribute("data-state", "done");
      if (typeof status === "string") setOn(el, { status: status });
      if (el.getAttribute("data-qbq-loader") !== "splash") return;
      window.setTimeout(function () {
        el.classList.add("is-leaving");
        window.setTimeout(function () { el.hidden = true; el.classList.remove("is-leaving"); }, LEAVE_MS);
      }, DONE_HOLD_MS);
    });
    dismissOverlay();
  }

  window.QbqLoader = {
    /* Update status text and/or progress on every loader, or on one element. */
    set: function (opts, target) { if (target) setOn(target, opts); else each(function (el) { setOn(el, opts); }); },
    done: done,
    /* Remove the website overlay now. */
    hide: dismissOverlay,
    hardTimeoutMs: HARD_TIMEOUT_MS
  };

  // Mark the page as loading only while the document is still being parsed.
  if (document.readyState === "loading") {
    root.classList.add("qbq-loading");
    timer = window.setTimeout(dismissOverlay, HARD_TIMEOUT_MS);
    document.addEventListener("DOMContentLoaded", dismissOverlay, { once: true });
  } else {
    finished = true;
  }
})();
