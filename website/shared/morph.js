/* Updates a part of the page to new markup in place, and marks what changed.

   A live view is re-rendered as a whole (the same html`` templates as its first paint) and then
   merged into what is on screen: nodes that are the same stay the same objects, so scrolling,
   focus and a text selection survive, and only text and attributes that differ are written.
   Rows of a list or table are matched by key (data-key, or the first link of the row), so a new
   block at the top inserts one row instead of rewriting all of them. Every value that changed
   gets the class "live-flash" for a moment (site.css draws a soft highlight that fades);
   anything inside [data-noflash] (ages such as "2 min ago") changes quietly.

   Markup comes only from the html`` tag of api.js, which has escaped every value from the API. */

const FLASH_MS = 1800;
const VALUE = "td, dd, li, .pill, .ex-stat b, .lt-side b, .lt-main b, .lt-main em";
const KEEP_ATTRS = new Set(["open"]);      // a <details> the visitor opened stays open

function keyOf(node) {
  if (!node || node.nodeType !== 1) return null;
  const k = node.getAttribute("data-key");
  if (k) return k;
  if (node.tagName === "TR" || node.tagName === "LI") {
    const a = node.querySelector("a[href]");
    if (a) return a.getAttribute("href");
  }
  return null;
}

const blank = (n) => n.nodeType === 3 && !/\S/.test(n.nodeValue);

function keyed(list) {
  const seen = new Set();
  for (const n of list) {
    if (blank(n)) continue;
    const k = keyOf(n);
    if (k === null || seen.has(k)) return false;
    seen.add(k);
  }
  return seen.size > 0;
}

function mark(changed, el) {
  if (!el || el.nodeType !== 1) return;
  if (el.closest("[data-noflash]")) return;
  changed.add(el.closest(VALUE) || el);
}

function syncAttrs(o, n, changed) {
  let classChanged = false;
  for (const a of [...o.attributes]) {
    if (!n.hasAttribute(a.name) && !KEEP_ATTRS.has(a.name)) o.removeAttribute(a.name);
  }
  for (const a of [...n.attributes]) {
    if (o.getAttribute(a.name) !== a.value) {
      if (a.name === "class") classChanged = true;
      o.setAttribute(a.name, a.value);
    }
  }
  if (classChanged && o.classList.contains("pill")) mark(changed, o);
}

function patch(o, n, changed) {
  if (o.nodeType !== n.nodeType || o.nodeName !== n.nodeName || (o.nodeType === 1 && keyOf(o) !== keyOf(n))) {
    o.replaceWith(n);
    mark(changed, n.nodeType === 1 ? n : n.parentElement);
    return n;
  }
  if (o.nodeType === 3 || o.nodeType === 8) {
    if (o.nodeValue !== n.nodeValue) { o.nodeValue = n.nodeValue; if (o.nodeType === 3) mark(changed, o.parentElement); }
    return o;
  }
  if (o.nodeType === 1) {
    syncAttrs(o, n, changed);
    children(o, n, changed);
  }
  return o;
}

function children(oldParent, newParent, changed) {
  const olds = [...oldParent.childNodes], news = [...newParent.childNodes];
  if (keyed(news) && keyed(olds)) {
    const byKey = new Map();
    olds.forEach((n) => { if (!blank(n)) byKey.set(keyOf(n), n); });
    const final = [];
    for (const n of news) {
      if (blank(n)) continue;
      const o = byKey.get(keyOf(n));
      if (o) { byKey.delete(keyOf(n)); final.push(patch(o, n, changed)); } else { final.push(n); mark(changed, n); }
    }
    byKey.forEach((o) => o.remove());
    olds.forEach((o) => { if (blank(o) && o.parentNode === oldParent) o.remove(); });
    let cur = oldParent.firstChild;
    for (const n of final) {
      if (n === cur) cur = cur.nextSibling;
      else oldParent.insertBefore(n, cur);
    }
    return;
  }
  const len = Math.max(olds.length, news.length);
  for (let i = 0; i < len; i++) {
    const o = olds[i], n = news[i];
    if (o && n) patch(o, n, changed);
    else if (n) { oldParent.appendChild(n); mark(changed, n.nodeType === 1 ? n : oldParent); }
    else if (o) o.remove();
  }
}

const timers = new WeakMap();
/* Gives each element the highlight once; a value that changes again restarts it. */
export function flash(elements) {
  for (const el of elements) {
    if (!el || !el.classList) continue;
    clearTimeout(timers.get(el));
    el.classList.remove("live-flash");
    void el.offsetWidth;            // restarts the CSS animation
    el.classList.add("live-flash");
    timers.set(el, setTimeout(() => el.classList.remove("live-flash"), FLASH_MS));
  }
}

/* Merges `markup` (an html`` result) into `target`. Returns how many values changed. */
export function morph(target, markup, { highlight = true } = {}) {
  const tpl = document.createElement("template");
  tpl.innerHTML = String(markup);
  const changed = new Set();
  children(target, tpl.content, changed);
  if (highlight) flash([...changed].filter((el) => el.isConnected && el !== target));
  return changed.size;
}
