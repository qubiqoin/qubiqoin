/* A small WebGL layer for the three 3D elements of the sites (the hero coin, the DNA globe and
   the emission bars). Own code, no dependencies.

   Rules every 3D element follows, enforced here:
     * effects off (<html data-fx="low">): no WebGL context is created and nothing animates;
       the static picture already in the page stays;
     * prefers-reduced-motion: nothing moves by itself. A scene may still be drawn once and
       redrawn when the visitor moves it (drag, keys);
     * a loop runs only while its canvas is on screen and the tab is visible;
     * if WebGL is not available, or a shader fails, start() returns null and the caller keeps
       its static fallback. Nothing in the page depends on a canvas.

   window.__qbq3d counts contexts, running loops and frames, so a test can confirm that
   nothing runs when it must not. */

const stats = (window.__qbq3d = window.__qbq3d || { contexts: 0, running: 0, frames: 0 });

export const fx = {
  low: () => document.documentElement.getAttribute("data-fx") === "low",
  reduced: () => !!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches),
  /* May a scene exist at all? */
  allowed: () => !fx.low(),
  /* May it move by itself? */
  animate: () => !fx.low() && !fx.reduced(),
};

export function supported() {
  try {
    const c = document.createElement("canvas");
    return !!(window.WebGLRenderingContext && (c.getContext("webgl") || c.getContext("experimental-webgl")));
  } catch (e) { return false; }
}

/* A context and a compiled program, or null. */
export function start(canvas, vertex, fragment, opts = {}) {
  if (!fx.allowed()) return null;
  let gl = null;
  try {
    gl = canvas.getContext("webgl", { alpha: true, antialias: true, premultipliedAlpha: true, powerPreference: "low-power", ...opts });
  } catch (e) { gl = null; }
  if (!gl) return null;
  const compile = (type, src) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    return gl.getShaderParameter(s, gl.COMPILE_STATUS) ? s : null;
  };
  const vs = compile(gl.VERTEX_SHADER, vertex), fs = compile(gl.FRAGMENT_SHADER, fragment);
  if (!vs || !fs) return null;
  const prog = gl.createProgram();
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return null;
  gl.useProgram(prog);
  stats.contexts += 1;
  const uniforms = {}, attribs = {};
  return {
    gl, prog,
    u(name) { return uniforms[name] || (uniforms[name] = gl.getUniformLocation(prog, name)); },
    a(name) { return name in attribs ? attribs[name] : (attribs[name] = gl.getAttribLocation(prog, name)); },
    /* Interleaved float buffer: layout is [[name, size], ...]. */
    buffer(data, layout, usage) {
      const buf = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, buf);
      gl.bufferData(gl.ARRAY_BUFFER, data, usage || gl.STATIC_DRAW);
      const stride = layout.reduce((n, l) => n + l[1], 0) * 4;
      return { buf, stride, layout, count: data.length / (stride / 4) };
    },
    bind(b) {
      gl.bindBuffer(gl.ARRAY_BUFFER, b.buf);
      let off = 0;
      for (const [name, size] of b.layout) {
        const loc = this.a(name);
        if (loc >= 0) { gl.enableVertexAttribArray(loc); gl.vertexAttribPointer(loc, size, gl.FLOAT, false, b.stride, off); }
        off += size * 4;
      }
    },
  };
}

/* Keeps the drawing buffer at the size the canvas has on the page. Returns true when it changed. */
export function fit(canvas, gl) {
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const w = Math.max(1, Math.round(canvas.clientWidth * dpr)), h = Math.max(1, Math.round(canvas.clientHeight * dpr));
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; gl.viewport(0, 0, w, h); return true; }
  return false;
}

/* Runs draw(timeMs) every frame while the canvas is on screen and the tab is visible, and only
   if scenes may move by themselves. Otherwise draw runs once, and again whenever kick() is called. */
export function loop(canvas, draw) {
  let raf = 0, visible = true, running = false, stopped = false;
  const moving = fx.animate();
  const frame = (now) => {
    raf = 0;
    if (stopped) return;
    stats.frames += 1;
    draw(now);
    if (running) raf = window.requestAnimationFrame(frame);
  };
  const want = () => moving && visible && !document.hidden && !stopped;
  const sync = () => {
    const on = want();
    if (on && !running) { running = true; stats.running += 1; if (!raf) raf = window.requestAnimationFrame(frame); }
    else if (!on && running) { running = false; stats.running -= 1; }
  };
  let io = null;
  if ("IntersectionObserver" in window) {
    io = new IntersectionObserver((entries) => { visible = entries[entries.length - 1].isIntersecting; sync(); });
    io.observe(canvas);
  }
  const onVis = () => sync();
  document.addEventListener("visibilitychange", onVis);
  const kick = () => { if (!stopped && !running && !raf) raf = window.requestAnimationFrame(frame); };
  sync();
  kick();
  return {
    kick,
    moving,
    stop() {
      stopped = true;
      if (running) { running = false; stats.running -= 1; }
      if (raf) window.cancelAnimationFrame(raf);
      if (io) io.disconnect();
      document.removeEventListener("visibilitychange", onVis);
    },
  };
}

/* ---- 4 x 4 matrices, column-major ---- */
export const M = {
  perspective(fov, aspect, near, far) {
    const f = 1 / Math.tan(fov / 2), nf = 1 / (near - far);
    return new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) * nf, -1, 0, 0, 2 * far * near * nf, 0]);
  },
  mul(a, b) {
    const r = new Float32Array(16);
    for (let c = 0; c < 4; c++) for (let row = 0; row < 4; row++) {
      let s = 0;
      for (let k = 0; k < 4; k++) s += a[k * 4 + row] * b[c * 4 + k];
      r[c * 4 + row] = s;
    }
    return r;
  },
  translate(x, y, z) { return new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1]); },
  scale(x, y, z) { return new Float32Array([x, 0, 0, 0, 0, y, 0, 0, 0, 0, z, 0, 0, 0, 0, 1]); },
  rotX(a) { const c = Math.cos(a), s = Math.sin(a); return new Float32Array([1, 0, 0, 0, 0, c, s, 0, 0, -s, c, 0, 0, 0, 0, 1]); },
  rotY(a) { const c = Math.cos(a), s = Math.sin(a); return new Float32Array([c, 0, -s, 0, 0, 1, 0, 0, s, 0, c, 0, 0, 0, 0, 1]); },
  /* The upper-left 3 x 3 of a rotation matrix, for normals. */
  mat3(m) { return new Float32Array([m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]]); },
  /* Clip-space position of a point: [x, y, w]. */
  project(m, x, y, z) {
    const w = m[3] * x + m[7] * y + m[11] * z + m[15];
    return [(m[0] * x + m[4] * y + m[8] * z + m[12]) / w, (m[1] * x + m[5] * y + m[9] * z + m[13]) / w, w];
  },
};

/* A design token as [r, g, b] in 0..1. Accepts #rgb, #rrggbb and rgb()/rgba(); falls back to `fallback`. */
export function token(name, fallback) {
  let v = "";
  try { v = getComputedStyle(document.documentElement).getPropertyValue(name).trim(); } catch (e) { v = ""; }
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(v);
  if (hex) {
    let h = hex[1];
    if (h.length === 3) h = h.split("").map((c) => c + c).join("");
    return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
  }
  const rgb = /^rgba?\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)/i.exec(v);
  if (rgb) return [rgb[1] / 255, rgb[2] / 255, rgb[3] / 255];
  return fallback;
}
