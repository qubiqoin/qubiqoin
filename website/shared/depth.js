/* Depth on surfaces: a restrained tilt of feature cards under the pointer, and a slight
   parallax of the backgrounds of marked sections while the page scrolls.

   Both change only `transform` (through two custom properties), so nothing is laid out again
   and nothing shifts. Both are off on touch screens, under prefers-reduced-motion and with
   effects off (data-fx="low"): then this module adds no listener at all. */

const root = document.documentElement;
const quiet = root.getAttribute("data-fx") === "low" ||
  (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
const finePointer = window.matchMedia && window.matchMedia("(hover: hover) and (pointer: fine)").matches;

/* ---- tilt: at most 3 degrees, towards the pointer ---- */
if (!quiet && finePointer) {
  const MAX = 3;
  document.querySelectorAll(".feature, [data-tilt]").forEach((card) => {
    let raf = 0, rx = 0, ry = 0;
    const paint = () => {
      raf = 0;
      card.style.setProperty("--tilt-x", rx.toFixed(2) + "deg");
      card.style.setProperty("--tilt-y", ry.toFixed(2) + "deg");
    };
    card.addEventListener("pointermove", (e) => {
      if (e.pointerType !== "mouse") return;
      const r = card.getBoundingClientRect();
      ry = ((e.clientX - r.left) / r.width - 0.5) * 2 * MAX;
      rx = -((e.clientY - r.top) / r.height - 0.5) * 2 * MAX;
      card.classList.add("is-tilting");
      if (!raf) raf = window.requestAnimationFrame(paint);
    });
    card.addEventListener("pointerleave", () => {
      rx = 0; ry = 0;
      card.classList.remove("is-tilting");
      if (!raf) raf = window.requestAnimationFrame(paint);
    });
  });
}

/* ---- parallax: the background layer of a section drifts by a few pixels ---- */
if (!quiet && "IntersectionObserver" in window) {
  const layers = [...document.querySelectorAll("[data-parallax]")];
  if (layers.length) {
    const seen = new Set();
    let raf = 0;
    const paint = () => {
      raf = 0;
      const vh = window.innerHeight || 1;
      seen.forEach((el) => {
        const r = el.getBoundingClientRect();
        const t = ((r.top + r.height / 2) - vh / 2) / vh;          // -1 .. 1 around the middle of the screen
        el.style.setProperty("--shift", (Math.max(-1, Math.min(1, t)) * -18).toFixed(1) + "px");
      });
    };
    const io = new IntersectionObserver((entries) => {
      entries.forEach((e) => { if (e.isIntersecting) seen.add(e.target); else seen.delete(e.target); });
      if (!raf) raf = window.requestAnimationFrame(paint);
    });
    layers.forEach((el) => io.observe(el));
    window.addEventListener("scroll", () => { if (seen.size && !raf) raf = window.requestAnimationFrame(paint); }, { passive: true });
  }
}
