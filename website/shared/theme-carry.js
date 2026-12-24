/* Carries the theme choice between qubiqoin.com and qubiqoin.org.

   Each domain remembers its own choice (design/assets/theme-init.js, localStorage). A link
   from one site to the other adds ?theme=light or ?theme=dark when the visitor has chosen a
   theme (site.js does that on click). This script, loaded right after theme-init.js and
   before first paint, applies that value through the design system's own qbqSetTheme and
   removes the parameter again, so the address bar shows the page's canonical address.

   Only the two literal values are accepted; nothing from the query reaches the page. */
(function () {
  "use strict";
  // Set the website default only. Saved wallet and website choices take priority.
  try {
    var saved = window.localStorage.getItem("qbq-theme");
    if (saved !== "light" && saved !== "dark") {
      document.documentElement.setAttribute("data-theme", "dark");
    }
  } catch (_) { /* Theme controls still work when storage is blocked. */ }
  // Match mobile browser chrome on first paint, toggles and cross-tab changes.
  var toolbar = document.querySelector('meta[name="theme-color"]');
  if (toolbar) {
    var lightColor = toolbar.content;
    function syncToolbar() {
      toolbar.content = document.documentElement.getAttribute("data-theme") === "dark" ? "#0b0b0d" : lightColor;
    }
    syncToolbar();
    window.addEventListener("qbq-theme", syncToolbar);
  }
  try {
    var m = /[?&]theme=(light|dark)(?:&|$)/.exec(window.location.search);
    if (!m) return;
    if (typeof window.qbqSetTheme === "function") window.qbqSetTheme(m[1]);
    else document.documentElement.setAttribute("data-theme", m[1]);
    var url = new URL(window.location.href);
    url.searchParams.delete("theme");
    window.history.replaceState(null, "", url.pathname + url.search + url.hash);
  } catch (e) { /* an unusual environment: the stored or default theme stays */ }
})();
