// The logo rests on a fixed stage. Only the viewing angle, reflection and
// light guide change. Preserve the full static vector without JavaScript.
const root = document.querySelector(".qcoin-art");
if (root) {
  const get = s => root.querySelector(s);
  const mark = get(".qb-mark"), trace = get(".qb-trace"), glint = get(".qb-glint");
  const button = get(".qc-motion"), foot = get(".qb-foot"), bloom = get(".qb-bloom");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  let frame = 0, anchor = 0, elapsed = 0, visible = true, paused = false;
  let x = 0, y = 0, goalX = 0, goalY = 0;
  function tick(ms) {
    frame = requestAnimationFrame(tick);
    if (anchor && ms - anchor < 32) return;
    if (anchor) elapsed += Math.min(ms - anchor, 64) / 1000;
    anchor = ms;
    x += .09 * (goalX - x);
    y += .09 * (goalY - y);
    const wave = Math.sin(elapsed * .96);
    const yaw = .34 + Math.sin(elapsed * .54) * .125 + x * .16;
    const scale = 4.78 * Math.cos(yaw), tilt = 1.4 * Math.sin(yaw);
    const lean = -.24 * y;
    mark.setAttribute("transform",
      `matrix(${scale} ${tilt} ${lean} 4.59 ${344-32*(scale+lean)} ${184-32*(4.59+tilt)+wave*8+y*5})`);
    foot.setAttribute("rx", 124 + wave * 8);
    bloom.setAttribute("opacity", .51 + wave * .1);
    trace.setAttribute("stroke-dashoffset", -elapsed * 32);
    glint.setAttribute("transform", `translate(${-28 + Math.min(elapsed % 7, 3.5) * 42} 0) skewX(-23)`);
  }
  function sync() {
    cancelAnimationFrame(frame);
    anchor = 0;
    button.hidden = still.matches || document.documentElement.dataset.fx === "low";
    button.title = (paused ? "Play" : "Pause") + " logo animation";
    button.setAttribute("aria-label", button.title);
    root.classList.toggle("qc-paused", paused);
    if (!button.hidden && !paused && visible && !document.hidden) frame = requestAnimationFrame(tick);
  }
  const area = root.closest(".hero-top") || root.parentElement;
  area.addEventListener("pointermove", e => {
    if (e.pointerType !== "mouse" || paused || button.hidden) return;
    const r = root.getBoundingClientRect();
    goalX = Math.max(-1, Math.min(1, 2 * (e.clientX - r.left) / r.width - 1));
    goalY = Math.max(-1, Math.min(1, 2 * (e.clientY - r.top) / r.height - 1));
  }, {passive:true});
  area.addEventListener("pointerleave", () => { goalX = goalY = 0; });
  button.addEventListener("click", () => { paused = !paused; sync(); });
  still.addEventListener("change", sync);
  document.addEventListener("visibilitychange", sync);
  if ("IntersectionObserver" in window) {
    new IntersectionObserver(([entry]) => { visible = entry.isIntersecting; sync(); }).observe(root);
  }
  new MutationObserver(sync).observe(document.documentElement, {attributes:true,attributeFilter:["data-fx"]});
  sync();
}
