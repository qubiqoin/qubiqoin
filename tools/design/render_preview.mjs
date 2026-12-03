// Render screenshots of design/preview/index.html with a locally installed Chromium
// browser (Microsoft Edge on Windows by default), in both themes, at desktop and phone
// widths, and report layout problems the page can detect about itself.
//
//   node tools/design/render_preview.mjs            four screenshots into design/preview/screens/
//   node tools/design/render_preview.mjs --json     also print the collected checks as JSON
//
// No npm packages: the script talks to the browser over the DevTools protocol with the
// WebSocket client built into Node 22. Set QBQ_BROWSER to use another Chromium binary.
// The browser runs headless with a throwaway profile and loads only file:// URLs.

import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, "..", "..");
const page = join(repo, "design", "preview", "index.html");
const outDir = join(repo, "design", "preview", "screens");

const SHOTS = [
  { theme: "light", width: 1280, mobile: false },
  { theme: "dark", width: 1280, mobile: false },
  { theme: "light", width: 390, mobile: true },
  { theme: "dark", width: 390, mobile: true },
];

function findBrowser() {
  const env = process.env;
  const candidates = [
    env.QBQ_BROWSER,
    env["ProgramFiles(x86)"] && join(env["ProgramFiles(x86)"], "Microsoft", "Edge", "Application", "msedge.exe"),
    env.ProgramFiles && join(env.ProgramFiles, "Microsoft", "Edge", "Application", "msedge.exe"),
    env.LOCALAPPDATA && join(env.LOCALAPPDATA, "Microsoft", "Edge", "Application", "msedge.exe"),
    env.ProgramFiles && join(env.ProgramFiles, "Google", "Chrome", "Application", "chrome.exe"),
    env["ProgramFiles(x86)"] && join(env["ProgramFiles(x86)"], "Google", "Chrome", "Application", "chrome.exe"),
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/usr/bin/microsoft-edge",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
  ].filter(Boolean);
  const found = candidates.find((p) => existsSync(p));
  if (!found) throw new Error("No Chromium browser found. Set QBQ_BROWSER to msedge.exe or chrome.");
  return found;
}

function launch(binary, profile) {
  const child = spawn(binary, [
    "--headless=new",
    "--remote-debugging-port=0",
    `--user-data-dir=${profile}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--disable-background-networking",
    "--disable-sync",
    "--hide-scrollbars",
    "--force-color-profile=srgb",
    "about:blank",
  ], { stdio: ["ignore", "ignore", "pipe"] });
  const endpoint = new Promise((ok, fail) => {
    let buffer = "";
    const timer = setTimeout(() => fail(new Error("The browser did not report a DevTools endpoint in 20 s.")), 20000);
    child.stderr.on("data", (chunk) => {
      buffer += chunk.toString();
      const m = /DevTools listening on (ws:\/\/\S+)/.exec(buffer);
      if (m) { clearTimeout(timer); ok(m[1]); }
    });
    child.on("exit", (code) => { clearTimeout(timer); fail(new Error(`The browser exited early (code ${code}).`)); });
  });
  return { child, endpoint };
}

class Cdp {
  constructor(socket) {
    this.socket = socket;
    this.next = 1;
    this.waiting = new Map();
    this.listeners = [];
    socket.addEventListener("message", (event) => {
      const msg = JSON.parse(event.data);
      if (msg.id && this.waiting.has(msg.id)) {
        const { ok, fail } = this.waiting.get(msg.id);
        this.waiting.delete(msg.id);
        if (msg.error) fail(new Error(`${msg.error.message} (${msg.error.code})`)); else ok(msg.result);
      } else if (msg.method) {
        for (const fn of this.listeners) fn(msg);
      }
    });
  }
  static connect(url) {
    return new Promise((ok, fail) => {
      const socket = new WebSocket(url);
      socket.addEventListener("open", () => ok(new Cdp(socket)));
      socket.addEventListener("error", () => fail(new Error("Could not connect to the browser.")));
    });
  }
  send(method, params = {}, sessionId) {
    const id = this.next++;
    const payload = { id, method, params };
    if (sessionId) payload.sessionId = sessionId;
    return new Promise((ok, fail) => {
      this.waiting.set(id, { ok, fail });
      this.socket.send(JSON.stringify(payload));
    });
  }
  on(fn) { this.listeners.push(fn); }
  once(method, sessionId, timeoutMs = 20000) {
    return new Promise((ok, fail) => {
      const timer = setTimeout(() => fail(new Error(`Timed out waiting for ${method}.`)), timeoutMs);
      const fn = (msg) => {
        if (msg.method === method && msg.sessionId === sessionId) {
          clearTimeout(timer);
          this.listeners.splice(this.listeners.indexOf(fn), 1);
          ok(msg.params);
        }
      };
      this.listeners.push(fn);
    });
  }
}

// Runs inside the page: facts about layout that a screenshot alone can hide.
const PROBE = `(() => {
  const vw = document.documentElement.clientWidth;
  const scrollers = (el) => {
    for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
      const o = getComputedStyle(p).overflowX;
      if (o === "auto" || o === "scroll" || o === "hidden") return true;
    }
    return false;
  };
  const wide = [];
  const clipped = [];
  for (const el of document.querySelectorAll("body *")) {
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    if ((r.right > vw + 0.5 || r.left < -0.5) && !scrollers(el) && !el.closest(".fx-bg") && !el.closest(".sr-only")) {
      wide.push(el.tagName.toLowerCase() + "." + String(el.className && el.className.baseVal !== undefined ? el.className.baseVal : el.className).split(" ").join("."));
    }
    if (el.matches("button, .btn, .pill, .tag, .kbd") && (el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1)) {
      clipped.push(el.tagName.toLowerCase() + ": " + el.textContent.trim().slice(0, 40));
    }
  }
  const small = [];
  if (matchMedia("(pointer: coarse)").matches) {
    for (const el of document.querySelectorAll("button, a.btn, input:not([type=checkbox]):not([type=radio]), select, textarea")) {
      const r = el.getBoundingClientRect();
      if (r.width && r.height && r.height < 43.5 && !el.closest(".seg") && !el.closest(".cmdk-panel")) small.push(el.tagName.toLowerCase() + ": " + (el.textContent || el.value || "").trim().slice(0, 30) + " " + Math.round(r.height) + "px");
    }
  }
  const fonts = [...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family + " " + f.weight);
  return {
    theme: document.documentElement.getAttribute("data-theme"),
    fx: document.documentElement.getAttribute("data-fx"),
    viewport: vw,
    scrollWidth: document.documentElement.scrollWidth,
    height: Math.ceil(document.documentElement.scrollHeight),
    horizontalOverflow: document.documentElement.scrollWidth > vw,
    elementsOutsideViewport: [...new Set(wide)].slice(0, 12),
    clippedControls: clipped.slice(0, 12),
    smallTouchTargets: small.slice(0, 12),
    loaderOverlayPresent: !!document.querySelector('[data-qbq-loader="overlay"]'),
    loadingClass: document.documentElement.classList.contains("qbq-loading"),
    fontsLoaded: [...new Set(fonts)].sort(),
    brokenImages: [...document.images].filter((i) => !i.complete || i.naturalWidth === 0).map((i) => i.getAttribute("src")),
  };
})()`;

async function capture(cdp, shot) {
  const { targetId } = await cdp.send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await cdp.send("Target.attachToTarget", { targetId, flatten: true });
  const problems = [];
  cdp.on((msg) => {
    if (msg.sessionId !== sessionId) return;
    if (msg.method === "Log.entryAdded" && ["error", "warning"].includes(msg.params.entry.level)) {
      problems.push(`${msg.params.entry.source}: ${msg.params.entry.text}`);
    }
    if (msg.method === "Runtime.exceptionThrown") {
      const d = msg.params.exceptionDetails;
      problems.push(`exception: ${(d.exception && d.exception.description) || d.text}`);
    }
    if (msg.method === "Runtime.consoleAPICalled" && msg.params.type === "error") {
      problems.push("console.error: " + msg.params.args.map((a) => a.value || a.description).join(" "));
    }
  });
  await cdp.send("Page.enable", {}, sessionId);
  await cdp.send("Runtime.enable", {}, sessionId);
  await cdp.send("Log.enable", {}, sessionId);
  const metrics = { width: shot.width, height: 900, deviceScaleFactor: 1, mobile: shot.mobile };
  await cdp.send("Emulation.setDeviceMetricsOverride", metrics, sessionId);
  if (shot.mobile) await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 }, sessionId);

  const url = `${pathToFileURL(page).href}?theme=${shot.theme}&capture=1`;
  const loaded = cdp.once("Page.loadEventFired", sessionId);
  await cdp.send("Page.navigate", { url }, sessionId);
  await loaded;
  await cdp.send("Runtime.evaluate", { expression: "document.fonts.ready.then(() => true)", awaitPromise: true }, sessionId);
  await new Promise((r) => setTimeout(r, 700));  // the overlay's fade and removal

  const probe = await cdp.send("Runtime.evaluate", { expression: PROBE, returnByValue: true }, sessionId);
  const facts = probe.result.value;
  const height = Math.min(facts.height, 16000);
  await cdp.send("Emulation.setDeviceMetricsOverride", { ...metrics, height }, sessionId);
  await new Promise((r) => setTimeout(r, 300));
  const { data } = await cdp.send("Page.captureScreenshot", { format: "png", captureBeyondViewport: false }, sessionId);
  const file = join(outDir, `preview-${shot.theme}-${shot.width}.png`);
  writeFileSync(file, Buffer.from(data, "base64"));
  await cdp.send("Target.closeTarget", { targetId });
  return { file, facts, problems };
}

async function main() {
  mkdirSync(outDir, { recursive: true });
  const binary = findBrowser();
  const profile = mkdtempSync(join(tmpdir(), "qbq-preview-"));
  const { child, endpoint } = launch(binary, profile);
  let failed = false;
  const results = [];
  try {
    const cdp = await Cdp.connect(await endpoint);
    for (const shot of SHOTS) {
      const r = await capture(cdp, shot);
      results.push(r);
      const f = r.facts;
      const issues = [];
      if (f.horizontalOverflow) issues.push(`horizontal overflow (${f.scrollWidth} > ${f.viewport})`);
      if (f.elementsOutsideViewport.length) issues.push(`outside viewport: ${f.elementsOutsideViewport.join(", ")}`);
      if (f.clippedControls.length) issues.push(`clipped controls: ${f.clippedControls.join(" | ")}`);
      if (f.smallTouchTargets.length) issues.push(`touch targets under 44 px: ${f.smallTouchTargets.join(" | ")}`);
      if (f.brokenImages.length) issues.push(`broken images: ${f.brokenImages.join(", ")}`);
      if (f.loaderOverlayPresent || f.loadingClass) issues.push("the loader overlay is still present after load");
      if (f.theme !== shot.theme) issues.push(`theme is ${f.theme}, expected ${shot.theme}`);
      for (const p of r.problems) issues.push(p);
      if (issues.length) failed = true;
      console.log(`${shot.theme.padEnd(5)} ${String(shot.width).padStart(4)} px  ${f.viewport} x ${f.height}  fx=${f.fx}  fonts=${f.fontsLoaded.length}  ${issues.length ? "ISSUES" : "ok"}`);
      for (const i of issues) console.log(`    - ${i}`);
      console.log(`    ${r.file}`);
    }
    await cdp.send("Browser.close").catch(() => {});
  } finally {
    child.kill();
    await new Promise((r) => setTimeout(r, 400));
    try { rmSync(profile, { recursive: true, force: true }); } catch { /* the profile is in the temp folder anyway */ }
  }
  if (process.argv.includes("--json")) console.log(JSON.stringify(results.map((r) => ({ file: r.file, ...r.facts, problems: r.problems })), null, 2));
  process.exit(failed ? 1 : 0);
}

main().catch((err) => { console.error(err.message); process.exit(2); });
