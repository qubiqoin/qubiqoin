// Behaviour tests for design/assets/theme-init.js and design/assets/loader/qbq-loader.js.
// They run each script in a bare sandbox with a small fake DOM and a fake clock, so the
// rules that matter can be checked without a browser:
//
//   theme-init   dark by default; the operating system preference is ignored; a stored
//                choice wins; qbqToggleTheme flips and stores; bad stored values are ignored.
//   qbq-loader   the overlay is removed at DOMContentLoaded; it is removed by the hard
//                timeout when that event never comes; a script loaded late does nothing;
//                progress and status are written without inline styles.
//
//   node tools/design/test_scripts.mjs        exits 1 on the first failed expectation

import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const themeInit = readFileSync(join(repo, "design", "assets", "theme-init.js"), "utf8");
const loader = readFileSync(join(repo, "design", "assets", "loader", "qbq-loader.js"), "utf8");

let passed = 0;
function expect(condition, what) {
  if (!condition) { console.error(`FAIL: ${what}`); process.exit(1); }
  passed += 1;
}

class ClassList {
  constructor() { this.set = new Set(); }
  add(c) { this.set.add(c); }
  remove(c) { this.set.delete(c); }
  contains(c) { return this.set.has(c); }
}

class Element {
  constructor(attrs = {}) {
    this.attrs = { ...attrs };
    this.classList = new ClassList();
    this.children = {};
    this.parentNode = null;
    this.hidden = false;
    this.textContent = "";
    this.props = {};
    this.style = {
      setProperty: (k, v) => { this.props[k] = v; },
      removeProperty: (k) => { delete this.props[k]; },
    };
  }
  getAttribute(k) { return k in this.attrs ? this.attrs[k] : null; }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  removeAttribute(k) { delete this.attrs[k]; }
  hasAttribute(k) { return k in this.attrs; }
  querySelector(sel) { return this.children[sel] || null; }
  removeChild(child) { child.parentNode = null; this.removed = (this.removed || 0) + 1; }
}

function sandbox({ stored = {}, osDark = false, readyState = "loading", storageThrows = false, loaders = [] } = {}) {
  const root = new Element();
  const listeners = { window: {}, document: {} };
  const timers = [];
  let now = 0;
  const storage = {
    getItem: (k) => { if (storageThrows) throw new Error("denied"); return k in stored ? stored[k] : null; },
    setItem: (k, v) => { if (storageThrows) throw new Error("denied"); stored[k] = String(v); },
  };
  const window = {
    localStorage: storage,
    navigator: { hardwareConcurrency: 8, deviceMemory: 8 },
    matchMedia: (q) => ({ matches: q.includes("prefers-color-scheme: dark") ? osDark : false }),
    addEventListener: (name, fn) => { (listeners.window[name] ||= []).push(fn); },
    dispatchEvent: (event) => { (listeners.window[event.type] || []).forEach((fn) => fn(event)); return true; },
    setTimeout: (fn, ms) => { timers.push({ at: now + ms, fn, id: timers.length + 1 }); return timers.length; },
    clearTimeout: (id) => { const t = timers.find((x) => x.id === id); if (t) t.cancelled = true; },
  };
  const document = {
    documentElement: root,
    readyState,
    addEventListener: (name, fn) => { (listeners.document[name] ||= []).push(fn); },
    querySelectorAll: () => loaders,
  };
  class CustomEvent { constructor(type, init) { this.type = type; this.detail = init && init.detail; } }
  const context = vm.createContext({ window, document, navigator: window.navigator, CustomEvent, Number, String, Array, isFinite, Math });
  return {
    root, stored, window, document,
    run: (code) => vm.runInContext(code, context),
    fire: (target, name, event = {}) => (listeners[target][name] || []).forEach((fn) => fn(event)),
    // Move the clock forward, running timers in order at their own time, so that a timer
    // set by another timer is scheduled from the moment its parent ran.
    advance: (ms) => {
      const target = now + ms;
      for (;;) {
        const due = timers.filter((t) => !t.done && !t.cancelled && t.at <= target).sort((a, b) => a.at - b.at)[0];
        if (!due) break;
        now = Math.max(now, due.at);
        due.done = true;
        due.fn();
      }
      now = target;
    },
  };
}

// ---------------------------------------------------------------- theme-init.js
{
  const s = sandbox();
  s.run(themeInit);
  expect(s.root.getAttribute("data-theme") === "dark", "dark is the default theme");
  expect(s.root.getAttribute("data-fx") === "high", "a capable device gets data-fx=high");
  expect(typeof s.window.qbqToggleTheme === "function", "qbqToggleTheme is exposed on window");
}
{
  const s = sandbox({ osDark: true });
  s.run(themeInit);
  expect(s.root.getAttribute("data-theme") === "dark", "an operating system set to dark also gets the dark theme");
}
{
  const s = sandbox({ stored: { "qbq-theme": "dark" } });
  s.run(themeInit);
  expect(s.root.getAttribute("data-theme") === "dark", "a stored choice of dark is used");
}
{
  const s = sandbox({ stored: { "qbq-theme": "light" } });
  s.run(themeInit);
  expect(s.root.getAttribute("data-theme") === "light", "a saved light preference takes priority over default dark");
}
{
  const s = sandbox({ stored: { "qbq-theme": "dark" } });
  s.root.setAttribute("data-wallet-theme", "light");
  s.run(themeInit);
  expect(s.root.getAttribute("data-theme") === "light", "native wallet settings take priority on first paint");
}
{
  const s = sandbox({ stored: { "qbq-theme": "purple" } });
  s.run(themeInit);
  expect(s.root.getAttribute("data-theme") === "dark", "an unknown stored value falls back to dark");
}
{
  const s = sandbox();
  s.run(themeInit);
  let heard = null;
  s.window.addEventListener("qbq-theme", (e) => { heard = e.detail; });
  expect(s.window.qbqToggleTheme() === "light", "the toggle returns the new theme");
  expect(s.root.getAttribute("data-theme") === "light" && s.stored["qbq-theme"] === "light", "the toggle sets and stores light");
  expect(heard === "light", "the toggle announces the change with a qbq-theme event");
  s.window.qbqToggleTheme();
  expect(s.root.getAttribute("data-theme") === "dark" && s.stored["qbq-theme"] === "dark", "a second toggle sets and stores dark");
  s.fire("window", "storage", { key: "qbq-theme", newValue: "light" });
  expect(s.root.getAttribute("data-theme") === "light", "a change made in another tab is followed");
}
{
  const s = sandbox({ storageThrows: true });
  s.run(themeInit);
  expect(s.root.getAttribute("data-theme") === "dark", "blocked storage does not break the page");
  expect(s.window.qbqToggleTheme() === "light" && s.root.getAttribute("data-theme") === "light", "the toggle still works for this page without storage");
}
{
  const s = sandbox({ stored: { "qbq-fx": "low" } });
  s.run(themeInit);
  expect(s.root.getAttribute("data-fx") === "low", "a stored qbq-fx=low is used");
  const weak = sandbox();
  weak.window.navigator.hardwareConcurrency = 2;
  weak.run(themeInit);
  expect(weak.root.getAttribute("data-fx") === "low", "two cores or fewer get data-fx=low");
}

// ---------------------------------------------------------------- qbq-loader.js
function overlay() {
  const el = new Element({ "data-qbq-loader": "overlay" });
  el.children[".qbq-loader__status"] = new Element();
  el.children[".qbq-loader__bar"] = Object.assign(new Element(), { hidden: true });
  el.parentNode = new Element();
  return el;
}
{
  const el = overlay();
  const parent = el.parentNode;
  const s = sandbox({ loaders: [el] });
  s.run(loader);
  expect(s.root.classList.contains("qbq-loading"), "the page is marked as loading while it is being parsed");
  s.advance(1000);
  expect(s.root.classList.contains("qbq-loading"), "the overlay stays while the document is still loading");
  s.fire("document", "DOMContentLoaded");
  expect(s.root.classList.contains("qbq-leaving"), "DOMContentLoaded starts the fade");
  s.advance(300);
  expect(!s.root.classList.contains("qbq-loading") && !s.root.classList.contains("qbq-leaving"), "the loading marks are removed after the fade");
  expect(parent.removed === 1, "the overlay element is removed from the document");
  s.advance(10000);
  expect(parent.removed === 1, "the hard timeout does nothing once the overlay is gone");
}
{
  const el = overlay();
  const parent = el.parentNode;
  const s = sandbox({ loaders: [el] });
  s.run(loader);
  expect(s.window.QbqLoader.hardTimeoutMs === 4000, "the hard timeout is 4 seconds");
  s.advance(3999);
  expect(s.root.classList.contains("qbq-loading") && !s.root.classList.contains("qbq-leaving"), "nothing happens before the hard timeout");
  s.advance(1);
  expect(s.root.classList.contains("qbq-leaving"), "the hard timeout starts the fade without DOMContentLoaded");
  s.advance(300);
  expect(!s.root.classList.contains("qbq-loading") && parent.removed === 1, "the hard timeout removes the overlay");
}
{
  const s = sandbox({ readyState: "interactive" });
  s.run(loader);
  expect(!s.root.classList.contains("qbq-loading"), "a script that loads after parsing never shows the overlay");
}
{
  const el = new Element({ "data-qbq-loader": "splash" });
  const status = (el.children[".qbq-loader__status"] = new Element());
  const bar = (el.children[".qbq-loader__bar"] = Object.assign(new Element(), { hidden: true }));
  const s = sandbox({ loaders: [el] });
  s.run(loader);
  s.window.QbqLoader.set({ status: "Verifying headers", progress: 0.42 });
  expect(status.textContent === "Verifying headers", "the status line is written as text");
  expect(el.props["--qbq-loader-progress"] === "0.42" && el.hasAttribute("data-progress"), "progress is written as a custom property");
  expect(bar.hidden === false && bar.getAttribute("aria-valuenow") === "42", "the progress bar is shown and labelled");
  s.window.QbqLoader.set({ progress: 7 });
  expect(el.props["--qbq-loader-progress"] === "1", "progress is clamped to 1");
  s.window.QbqLoader.set({ progress: null });
  expect(!el.hasAttribute("data-progress") && bar.hidden === true, "progress null returns to the indeterminate state");
  s.window.QbqLoader.set({ progress: 0.9 });
  s.window.QbqLoader.done("Ready");
  expect(el.getAttribute("data-state") === "done" && status.textContent === "Ready", "done marks the loader and sets the last status");
  expect(el.props["--qbq-loader-progress"] === "1", "done completes a determinate ring");
  expect(el.hidden === false, "the splash stays for a moment so the finished mark is seen");
  s.advance(1000);
  expect(el.hidden === true, "the splash is hidden after the finished mark was shown");
}

console.log(`theme-init.js and qbq-loader.js: ${passed} expectations passed`);
