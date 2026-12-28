/* The DNA Map as a globe: land drawn as dots on a sphere, a graticule, and one mark for each
   rounded position where the observer has seen DNA. DNA whose location is not known are
   not placed on a guessed spot: they sit on a ring around the globe.

   The data is exactly what /v1/netmap sends (kind, state, rounded latitude and longitude or
   none). No IP address exists anywhere in it. The 2D map and the table show the same data;
   this view is an alternative, never the only way to read it.

   Motion: the globe turns slowly by itself only when effects are on and the visitor has not
   asked for reduced motion. It can always be turned by dragging or with the arrow keys.
   With effects off (data-fx="low") or without WebGL, create() returns null and the page
   keeps the 2D map. */
import { start, fit, loop, M, token, fx } from "./gl.js";
import { isLand } from "./worldmap.js";

const VERT = `
attribute vec3 aPos; attribute vec3 aCol; attribute float aSize;
uniform mat4 uRot; uniform vec2 uScale; uniform float uPx;
varying vec3 vC; varying float vZ;
void main() {
  vec4 p = uRot * vec4(aPos, 1.0);
  vC = aCol; vZ = p.z;
  gl_Position = vec4(p.x * uScale.x, p.y * uScale.y, -p.z * 0.4, 1.0);
  gl_PointSize = aSize * uPx * (0.8 + 0.2 * p.z);
}`;

const FRAG = `
precision mediump float;
uniform float uPoint;
varying vec3 vC; varying float vZ;
void main() {
  float a = 1.0;
  if (uPoint > 0.5) {
    float d = length(gl_PointCoord - vec2(0.5));
    if (d > 0.5) discard;
    a = 1.0 - smoothstep(0.34, 0.5, d);
    if (uPoint > 1.5) {
      float core = 1.0 - smoothstep(0.15, 0.22, d);
      a *= 0.20 + 0.80 * (1.0 - smoothstep(0.29, 0.33, d));
      a *= smoothstep(-0.07, 0.06, vZ);
      gl_FragColor = vec4(mix(vC, vec3(1.), core) * a, a);
      return;
    }
  }
  a *= mix(0.05, 0.88, smoothstep(-0.12, 0.16, vZ));
  gl_FragColor = vec4(vC * a, a);
}`;

const rad = (d) => d * Math.PI / 180;
/* Latitude and longitude to a point on a sphere of radius r: north is +y, longitude 0 faces +z. */
function onSphere(lat, lon, r) {
  const cl = Math.cos(rad(lat));
  return [r * cl * Math.sin(rad(lon)), r * Math.sin(rad(lat)), r * cl * Math.cos(rad(lon))];
}

const RADIUS = 0.74;      // of half the canvas height
const RING = 1.3;         // radius of the ring for DNA without a known location

export function create(canvas) {
  if (!fx.allowed()) return null;
  const ctx = start(canvas, VERT, FRAG);
  if (!ctx) return null;
  const { gl } = ctx;
  const layout = [["aPos", 3], ["aCol", 3], ["aSize", 1]];
  let land, lines, nodes = null, colors = null;

  function palette() {
    colors = {
      land: token("--text-tertiary", [0.36, 0.41, 0.49]),
      grid: token("--line-disabled", [0.84, 0.86, 0.9]),
      on: token("--accent", [0.94, 0.16, 0.27]),
      stale: token("--chart-5", [0.7, 0.33, 0.04]),
      off: token("--text-disabled", [0.46, 0.51, 0.6]),
    };
  }

  function scenery() {
    if (land) gl.deleteBuffer(land.buf);
    if (lines) gl.deleteBuffer(lines.buf);
    const pts = [];
    for (let lat = -57; lat <= 84; lat += 1.75) {
      const n = Math.max(1, Math.round(206 * Math.cos(rad(lat))));
      for (let i = 0; i < n; i++) {
        const lon = -180 + (i + 0.5) * 360 / n;
        if (isLand(lon, lat)) pts.push(...onSphere(lat, lon, 1), ...colors.land, 2.25);
      }
    }
    land = ctx.buffer(new Float32Array(pts), layout);
    const ln = [];
    const seg = (a, b) => ln.push(...a, ...colors.grid, 1, ...b, ...colors.grid, 1);
    for (let lat = -60; lat <= 60; lat += 30) for (let lon = -180; lon < 180; lon += 6) seg(onSphere(lat, lon, 1), onSphere(lat, lon + 6, 1));
    for (let lon = -180; lon < 180; lon += 30) for (let lat = -84; lat < 84; lat += 6) seg(onSphere(lat, lon, 1), onSphere(lat + 6, lon, 1));
    for (let i = 0; i < 96; i++) {        // the ring for DNA without a known location
      const a = i / 96 * Math.PI * 2, b = (i + 1) / 96 * Math.PI * 2;
      seg([RING * Math.sin(a), 0, RING * Math.cos(a)], [RING * Math.sin(b), 0, RING * Math.cos(b)]);
    }
    lines = ctx.buffer(new Float32Array(ln), layout);
  }

  let last = [], turning = fx.animate(), dirty = true;
  const toolbar = document.createElement("div");
  toolbar.className = "globe-controls";
  const menu = document.createElement("select");
  menu.setAttribute("aria-label", "Centre the globe on a country");
  const spin = document.createElement("button");
  spin.type = "button";
  spin.hidden = !turning;
  spin.textContent = "Pause rotation";
  const reset = document.createElement("button");
  reset.type = "button"; reset.textContent = "Reset";
  toolbar.append(menu, spin, reset);
  canvas.parentElement.before(toolbar);
  let names;
  try { names = new Intl.DisplayNames(["en"], { type: "region" }); } catch { /* use ISO codes */ }
  function setTurning(value) {
    turning = value && fx.animate();
    spin.textContent = turning ? "Pause rotation" : "Resume rotation";
    canvas.parentElement.classList.toggle("has-focus", !!menu.value);
    dirty = true;
    run.kick();
  }
  spin.addEventListener("click", () => { menu.value = ""; setTurning(!turning); });
  reset.addEventListener("click", () => {
    rotX = .38; rotY = -.35; menu.value = "";
    setTurning(false);
  });
  menu.addEventListener("change", () => {
    const selected = last.find(p => p.country === menu.value);
    if (!selected) { setTurning(false); return; }
    rotY = -rad(selected.lon); rotX = rad(selected.lat);
    setTurning(false);
  });
  /* marks: [{lat, lon, n, state}] with lat/lon null when the location is not known. */
  function setNodes(marks) {
    last = marks;
    dirty = true;
    const previous = menu.value;
    const countries = marks.filter(p => /^[A-Z]{2}$/.test(p.country));
    menu.hidden = !countries.length;
    menu.replaceChildren(new Option("Focus on a country", ""));
    for (const p of countries) {
      const name = names?.of(p.country) || p.country;
      menu.add(new Option(name + " · " + p.n + (p.n === 1 ? " node" : " nodes"), p.country));
    }
    if (previous && countries.some(p => p.country === previous)) menu.value = previous;
    canvas.parentElement.classList.toggle("has-focus", !!menu.value);
    const pts = [];
    const unknown = marks.filter((m) => m.lat === null);
    marks.filter((m) => m.lat !== null).forEach((m) => {
      pts.push(...onSphere(m.lat, m.lon, 1.02), ...(colors[m.state] || colors.off), Math.min(30, 15 + Math.sqrt(m.n) * 2.5));
    });
    unknown.forEach((m, i) => {
      const a = (i + 0.5) / unknown.length * Math.PI * 2;
      pts.push(RING * Math.sin(a), 0, RING * Math.cos(a), ...(colors[m.state] || colors.off), Math.min(16, 7 + Math.sqrt(m.n) * 2));
    });
    if (nodes) gl.deleteBuffer(nodes.buf);
    nodes = pts.length ? ctx.buffer(new Float32Array(pts), layout) : null;
    run.kick();
  }

  let rotY = -0.35, rotX = 0.38, held = false, lastX = 0, lastY = 0, idleAt = 0;
  const turnBy = (dx, dy) => {
    menu.value = "";
    canvas.parentElement.classList.remove("has-focus");
    dirty = true;
    rotY += dx; rotX = Math.max(-1.5, Math.min(1.5, rotX + dy));
    idleAt = performance.now() + 4000;
    run.kick();
  };
  canvas.addEventListener("pointerdown", (e) => { held = true; lastX = e.clientX; lastY = e.clientY; canvas.setPointerCapture(e.pointerId); canvas.classList.add("is-held"); });
  canvas.addEventListener("pointermove", (e) => {
    if (!held) return;
    turnBy((e.clientX - lastX) * 0.008, (e.clientY - lastY) * 0.008);
    lastX = e.clientX; lastY = e.clientY;
  });
  const release = () => { held = false; canvas.classList.remove("is-held"); };
  canvas.addEventListener("pointerup", release);
  canvas.addEventListener("pointercancel", release);
  canvas.addEventListener("keydown", (e) => {
    const step = { ArrowLeft: [-0.15, 0], ArrowRight: [0.15, 0], ArrowUp: [0, -0.1], ArrowDown: [0, 0.1] }[e.key];
    if (step) { e.preventDefault(); turnBy(step[0], step[1]); }
  });

  palette();
  gl.clearColor(0, 0, 0, 0);
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  let prev = 0;
  const run = loop(canvas, (now) => {
    const resized = fit(canvas, gl);
    if (!turning && !dirty && !resized) return;
    dirty = false;
    if (turning && run.moving && !held && now > idleAt) rotY += Math.min(50, now - (prev || now)) * 0.00012;
    prev = now;
    const aspect = canvas.width / canvas.height;
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.uniformMatrix4fv(ctx.u("uRot"), false, M.mul(M.rotX(rotX), M.rotY(rotY)));
    const r = Math.min(aspect, 1) * RADIUS;
    const dpr = canvas.height / Math.max(1, canvas.clientHeight);
    gl.uniform2f(ctx.u("uScale"), r / aspect, r);
    gl.uniform1f(ctx.u("uPx"), dpr * Math.min(1.3, Math.min(canvas.clientWidth, canvas.clientHeight) / 430));
    gl.uniform1f(ctx.u("uPoint"), 0);
    ctx.bind(lines);
    gl.drawArrays(gl.LINES, 0, lines.count);
    gl.uniform1f(ctx.u("uPoint"), 1);
    ctx.bind(land);
    gl.drawArrays(gl.POINTS, 0, land.count);
    if (nodes) {
      gl.uniform1f(ctx.u("uPoint"), 2);
      gl.uniform1f(ctx.u("uPx"), dpr);
      ctx.bind(nodes); gl.drawArrays(gl.POINTS, 0, nodes.count);
    }
  });
  scenery();
  if (typeof ResizeObserver !== "undefined") new ResizeObserver(() => { dirty = true; run.kick(); }).observe(canvas);

  // the colours follow the theme
  new MutationObserver(() => { palette(); scenery(); setNodes(last); }).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

  return { setNodes, kick: run.kick };
}
