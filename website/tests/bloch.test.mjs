// The hero object (shared/coin3d.js): its motion, its view, and that the three drawings of it agree.
// Run: node --test "website/tests/*.test.mjs"
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

globalThis.window = globalThis.window || {};          // gl.js keeps its counters on window
const { BLOCH, STRENGTH, tipAt, viewMatrix, apply } = await import("../shared/coin3d.js");
const here = new URL(".", import.meta.url);
const pySource = readFileSync(new URL("../bloch.py", here), "utf8");
const cssSource = readFileSync(new URL("../shared/site.css", here), "utf8");
const walletSource = readFileSync(new URL("../../apps/qubiqoin-wallet/ui/coin.js", here), "utf8");

// layer -> [row, column] in STRENGTH, the custom property in site.css, the key in the wallet's coin.js
const LAYERS = [["body", 0, 0, "body"], ["outline", 0, 1, "outline"], ["grid-near", 0, 2, "gridNear"], ["grid-far", 0, 3, "gridFar"],
  ["eq-near", 1, 0, "eqNear"], ["eq-far", 1, 1, "eqFar"], ["rim", 1, 2, "rim"], ["lattice", 1, 3, "lattice"], ["shadow", 2, 0, null],
  ["spec", 2, 2, "spec"], ["lift", 2, 3, "lift"], ["trail", 3, 0, "trail"], ["plane", 3, 1, "plane"], ["axis", 3, 2, "axis"]];

const py = (name) => {
  const m = new RegExp("^" + name + "(?:, [A-Z_]+)* = ([^\\n#]+)", "m").exec(pySource);
  assert.ok(m, "bloch.py defines " + name);
  return m[1].split(",").map((s) => Number(s.trim()));
};

test("the still picture (bloch.py) is drawn from the same numbers as the 3D scene", () => {
  assert.deepEqual(py("ELEVATION"), [BLOCH.elevation]);
  assert.deepEqual(py("THETA"), [BLOCH.theta, BLOCH.nutation, BLOCH.nutationMs]);
  assert.deepEqual(py("PHI0"), [BLOCH.phi0, BLOCH.precessionMs]);
  assert.deepEqual(py("TRAIL"), [BLOCH.trail, BLOCH.trailStepMs]);
  assert.deepEqual(py("RADIUS"), [BLOCH.radius]);
  assert.deepEqual(py("MARK"), [BLOCH.mark]);
  assert.deepEqual(py("CLEAR_UNITS"), [BLOCH.clearUnits]);
});

test("the wallet's still picture (ui/coin.js) uses the same numbers", () => {
  const m = /const B = \{([^}]+)\}/.exec(walletSource);
  assert.ok(m, "coin.js defines B");
  const b = Object.fromEntries(m[1].split(",").map((kv) => kv.split(":").map((s) => s.trim())).filter((kv) => kv.length === 2).map(([k, v]) => [k, Number(v)]));
  for (const k of ["elevation", "theta", "nutation", "nutationMs", "phi0", "precessionMs", "trail", "trailStepMs", "mark", "markMinPx", "clearUnits", "latticeEdge"]) {
    assert.equal(b[k], BLOCH[k], k);
  }
  assert.equal(b.radius, BLOCH.radiusSmall, "the wallet's emblems use the small layout");
});

test("every layer has the same strength in the shader, in site.css and in the wallet, in both themes", () => {
  const blocks = { light: /\n\.bloch \{([^}]+)\}/.exec(cssSource), dark: /\[data-theme="dark"\] \.bloch \{([^}]+)\}/.exec(cssSource) };
  for (const theme of ["light", "dark"]) {
    assert.ok(blocks[theme], "site.css has the " + theme + " strengths");
    const wallet = new RegExp(theme + ": \\{([^}]+)\\}").exec(walletSource);
    assert.ok(wallet, "coin.js has the " + theme + " strengths");
    for (const [name, row, col, key] of LAYERS) {
      const want = STRENGTH[theme][row][col];
      const css = new RegExp("--bl-" + name + ": ([.\\d]+);").exec(blocks[theme][1]);
      assert.ok(css, `site.css ${theme} --bl-${name}`);
      assert.equal(Number(css[1]), want, `site.css ${theme} --bl-${name}`);
      if (key) {
        const w = new RegExp("\\b" + key + ": ([.\\d]+)").exec(wallet[1]);
        assert.ok(w, `coin.js ${theme} ${key}`);
        assert.equal(Number(w[1]), want, `coin.js ${theme} ${key}`);
      }
    }
  }
});

test("the state vector stays on the sphere, precesses once in precessionMs and nods within its bounds", () => {
  for (let t = 0; t < 120000; t += 250) {
    const [x, y, z] = tipAt(t);
    assert.ok(Math.abs(Math.hypot(x, y, z) - 1) < 1e-12);
    const theta = Math.acos(z);
    assert.ok(theta >= BLOCH.theta - BLOCH.nutation - 1e-9 && theta <= BLOCH.theta + BLOCH.nutation + 1e-9);
  }
  const a = tipAt(0), b = tipAt(BLOCH.precessionMs);
  assert.ok(Math.abs(Math.atan2(a[1], a[0]) - Math.atan2(b[1], b[0])) < 1e-9 || Math.abs(Math.atan2(b[1], b[0]) - Math.atan2(a[1], a[0])) > 2 * Math.PI - 1e-9);
  assert.ok(Math.abs(Math.atan2(a[1], a[0]) - BLOCH.phi0) < 1e-12);
});

test("the motion is gentle: under a third of a degree per frame at 60 frames a second", () => {
  let worst = 0;
  for (let t = 0; t < 82000; t += 16.7) {
    const p = tipAt(t), q = tipAt(t + 1000 / 60);
    worst = Math.max(worst, Math.acos(Math.min(1, p[0] * q[0] + p[1] * q[1] + p[2] * q[2])));
  }
  assert.ok(worst < (Math.PI / 180) / 3, `largest step ${(worst * 180 / Math.PI).toFixed(3)} degrees`);
});

test("the view is a rotation that shows |0> on the near side, also with the pointer's lean", () => {
  for (const [yaw, pitch] of [[0, 0], [0.14, 0.1], [-0.14, -0.1]]) {
    const m = viewMatrix(yaw, pitch);
    for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) {
      const dot = m[i * 3] * m[j * 3] + m[i * 3 + 1] * m[j * 3 + 1] + m[i * 3 + 2] * m[j * 3 + 2];
      assert.ok(Math.abs(dot - (i === j ? 1 : 0)) < 1e-12);
    }
    const north = apply(m, [0, 0, 1]);
    assert.ok(north[1] > 0.85 && north[2] > 0, "the |0> pole is up and towards the reader");
  }
});

test("the tip and its trail never enter the clear space of the mark", () => {
  // the website's slot from its smallest to its largest size, and the wallet's three emblems
  for (const [frac, px] of [[BLOCH.radius, 400], [BLOCH.radius, 220], [BLOCH.radiusSmall, 196], [BLOCH.radiusSmall, 148], [BLOCH.radiusSmall, 104]]) {
    const mark = Math.max(BLOCH.mark, BLOCH.markMinPx / (frac * px));
    const clear = mark / 56 * BLOCH.clearUnits;
    for (const [yaw, pitch] of [[0, 0], [0.14, 0.1], [-0.14, -0.1], [0.14, -0.1], [-0.14, 0.1]]) {
      const m = viewMatrix(yaw, pitch);
      for (let t = 0; t < 13 * 82000; t += 100) {        // the nod and the turn line up again only after a long while
        const v = apply(m, tipAt(t));
        assert.ok(Math.hypot(v[0], v[1]) > clear, `slot ${px} px, t ${t} ms`);
      }
    }
  }
});

test("the clear space is the mark's own: its farthest point plus one ring stroke, on its 64-unit grid", () => {
  const far = Math.hypot(60 - 32, 60 - 32);           // the outer corner of the tail, from the centre of the grid
  assert.ok(Math.abs(BLOCH.clearUnits - (far + 12)) < 0.05);
});
