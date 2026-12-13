/* The documentation portal: search, and the marker in the "On this page" list.

   Search runs entirely in the browser. The index is a static file, /docs/search-index.json,
   written when the site is built; it is fetched once, on first use. What a visitor types is
   never sent anywhere: there is no search server and no analytics.

   Open with the search button, Ctrl+K or Cmd+K. ArrowUp and ArrowDown move through the
   results, Enter opens one, Escape closes the panel. */
import { config, html, raw, setHTML } from "./api.js";

const INDEX_URL = "/docs/search-index.json";
const ICON = (name) => `<svg class="ic" aria-hidden="true" focusable="false"><use href="/s/icons.svg${config.version ? "?v=" + encodeURIComponent(config.version) : ""}#i-${name}"/></svg>`;

let panel = null, input = null, list = null, index = null, loading = null, opener = null, results = [], selected = 0;

function build() {
  panel = document.createElement("div");
  panel.className = "cmdk";
  panel.hidden = true;
  setHTML(panel, html`<div class="cmdk-veil" data-close></div>
    <div class="cmdk-panel" role="dialog" aria-modal="true" aria-label="Search the documentation">
      <div class="cmdk-in">${raw(ICON("search"))}
        <input type="search" id="docsSearchInput" autocomplete="off" spellcheck="false" placeholder="Search the documentation" aria-label="Search the documentation"
          role="combobox" aria-expanded="true" aria-controls="docsSearchList" aria-autocomplete="list"></div>
      <div class="cmdk-list" id="docsSearchList" role="listbox" aria-label="Results"></div>
      <div class="cmdk-foot"><span><kbd class="kbd">\u2191</kbd><kbd class="kbd">\u2193</kbd> move</span><span><kbd class="kbd">Enter</kbd> open</span><span><kbd class="kbd">Esc</kbd> close</span>
        <span>Searches in your browser. Nothing you type is sent.</span></div>
    </div>`);
  document.body.appendChild(panel);
  input = panel.querySelector("input");
  list = panel.querySelector(".cmdk-list");
  panel.addEventListener("click", (e) => { if (e.target.closest("[data-close]")) close(); });
  input.addEventListener("input", () => search(input.value));
  panel.addEventListener("keydown", (e) => {
    if (e.key === "Escape") { e.preventDefault(); close(); }
    else if (e.key === "ArrowDown") { e.preventDefault(); select(selected + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); select(selected - 1); }
    else if (e.key === "Enter") { const a = list.querySelector('[aria-selected="true"]'); if (a) { e.preventDefault(); window.location.href = a.href; } }
    else if (e.key === "Tab") { e.preventDefault(); input.focus(); }       // the panel is modal: focus stays in the field
  });
}

function load() {
  if (index) return Promise.resolve(index);
  if (!loading) {
    loading = fetch(INDEX_URL + (config.version ? "?v=" + encodeURIComponent(config.version) : ""), { credentials: "omit" })
      .then((r) => { if (!r.ok) throw new Error("index"); return r.json(); })
      .then((d) => {
        if (!d || !Array.isArray(d.pages)) throw new Error("index");
        index = d.pages.filter((p) => p && typeof p.u === "string" && p.u.startsWith("/docs/") && typeof p.t === "string")
          .map((p) => ({ ...p, _t: p.t.toLowerCase(), _n: String(p.n || "").toLowerCase(), _d: String(p.d || "").toLowerCase(),
            _h: (Array.isArray(p.h) ? p.h : []).map((h) => [String(h[0]), String(h[1]), String(h[1]).toLowerCase()]), _w: " " + String(p.w || "") + " " }));
        return index;
      })
      .catch(() => { loading = null; return null; });
  }
  return loading;
}

function open() {
  if (!panel) build();
  opener = document.activeElement;
  panel.hidden = false;
  document.documentElement.classList.add("is-searching");
  input.value = "";
  input.focus();
  setHTML(list, html`<p class="cmdk-none" role="status">Loading the index\u2026</p>`);
  load().then((ix) => {
    if (panel.hidden) return;
    if (!ix) { setHTML(list, html`<p class="cmdk-none" role="status">The search index could not be loaded. The <a href="/docs/">documentation index</a> lists every page.</p>`); return; }
    search(input.value);
  });
}

function close() {
  if (!panel || panel.hidden) return;
  panel.hidden = true;
  document.documentElement.classList.remove("is-searching");
  if (opener && opener.focus) opener.focus();
}

function select(i) {
  const rows = [...list.querySelectorAll(".cmdk-it")];
  if (!rows.length) return;
  selected = (i + rows.length) % rows.length;
  rows.forEach((r, k) => r.setAttribute("aria-selected", k === selected ? "true" : "false"));
  rows[selected].scrollIntoView({ block: "nearest" });
  input.setAttribute("aria-activedescendant", rows[selected].id);
}

/* Every term must match somewhere in the page; where it matches decides the order. */
function score(p, terms) {
  let total = 0, anchor = null;
  for (const t of terms) {
    let s = 0;
    if (p._t === t || p._n === t) s = 120;
    else if (p._t.startsWith(t) || p._n.startsWith(t)) s = 80;
    else if (p._t.includes(t) || p._n.includes(t)) s = 60;
    const h = p._h.find((x) => x[2].includes(t));
    if (h) { if (s < 40) s = 40; if (!anchor) anchor = h; }
    if (!s && p._d.includes(t)) s = 22;
    if (!s && p._w.includes(" " + t + " ")) s = 12;
    if (!s && p._w.includes(" " + t)) s = 6;
    if (!s) return null;
    total += s;
  }
  return { total, anchor };
}

function search(q) {
  if (!index) return;
  const terms = q.toLowerCase().split(/[^a-z0-9.\-_]+/).filter((t) => t.length > 1 || /\d/.test(t)).slice(0, 8);
  if (!terms.length) {
    results = index.filter((p) => ["/docs/start-here/", "/docs/post-quantum-security/", "/docs/monetary-policy/", "/docs/mining/reward-economics/", "/docs/protocol/", "/docs/api/"].includes(p.u))
      .map((p) => ({ p, anchor: null }));
    paint("Start with", q);
    return;
  }
  results = index.map((p) => { const s = score(p, terms); return s ? { p, anchor: s.anchor, total: s.total } : null; })
    .filter(Boolean).sort((a, b) => b.total - a.total).slice(0, 24);
  paint(results.length + (results.length === 1 ? " page" : " pages"), q);
}

function paint(heading, q) {
  if (!results.length) {
    setHTML(list, html`<p class="cmdk-none" role="status">No page matches \u201c${q.slice(0, 80)}\u201d. Try a shorter word, or open the <a href="/docs/">documentation index</a>.</p>`);
    input.removeAttribute("aria-activedescendant");
    return;
  }
  setHTML(list, html`<p class="cmdk-h" role="presentation">${heading}</p>${results.map((r, i) => html`<a class="cmdk-it" role="option" id="docsHit${i}" aria-selected="false"
    href="${r.p.u + (r.anchor ? "#" + r.anchor[0] : "")}"><span class="cmdk-ic">${raw(ICON("doc"))}</span>
    <span class="cmdk-t"><b>${r.p.t}</b><small>${r.anchor ? "Section: " + r.anchor[1] : r.p.d}</small></span><em>${r.p.c}</em></a>`)}`);
  select(0);
}

document.addEventListener("click", (e) => {
  const b = e.target.closest ? e.target.closest("[data-docs-search]") : null;
  if (b) { e.preventDefault(); open(); }
});
document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k") { e.preventDefault(); if (panel && !panel.hidden) close(); else open(); }
});
document.querySelectorAll("[data-docs-key]").forEach((el) => { el.textContent = /Mac|iPhone|iPad/.test(navigator.platform || "") ? "\u2318K" : "Ctrl K"; });

document.querySelectorAll("[data-viz-steps]").forEach((panel) => {
  const steps = JSON.parse(panel.dataset.vizSteps);
  const input = panel.querySelector("input");
  const result = panel.querySelector("output");
  const update = () => {
    const value = steps[Number(input.value) - 1];
    result.textContent = value;
    input.setAttribute("aria-valuetext", value);
  };
  input.addEventListener("input", update);
  update();
  panel.hidden = false;
});

/* ---- "On this page": mark the section being read ---- */
const toc = document.querySelector(".docs-toc");
if (toc && "IntersectionObserver" in window) {
  const links = new Map();
  toc.querySelectorAll('a[href^="#"]').forEach((a) => {
    const el = document.getElementById(decodeURIComponent(a.getAttribute("href").slice(1)));
    if (el) links.set(el, a);
  });
  const visible = new Set();
  const io = new IntersectionObserver((entries) => {
    entries.forEach((e) => { if (e.isIntersecting) visible.add(e.target); else visible.delete(e.target); });
    let first = null;
    links.forEach((a, el) => { if (!first && visible.has(el)) first = a; });
    if (first) links.forEach((a) => { if (a === first) a.setAttribute("aria-current", "location"); else a.removeAttribute("aria-current"); });
  }, { rootMargin: "-84px 0px -60% 0px" });
  links.forEach((a, el) => io.observe(el));
}
