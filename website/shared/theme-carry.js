/* Carries the theme choice between qubiqoin.com and qubiqoin.org.

   Each domain remembers its own choice (design/assets/theme-init.js, localStorage). A link
   from one site to the other adds ?theme=light or ?theme=dark when the visitor has chosen a
   theme (site.js does that on click). This script, loaded right after theme-init.js and
   before first paint, applies that value through the design system's own qbqSetTheme and
   removes the parameter again, so the address bar shows the page's canonical address.

   Only the two literal values are accepted; nothing from the query reaches the page. */
(function () {
  "use strict";
  // Match mobile browser chrome on first paint, toggles and cross-tab changes.
  var toolbar = document.querySelector('meta[name="theme-color"]');
  if (toolbar) {
    var scheme = document.querySelector('meta[name="color-scheme"]');
    function syncToolbar() {
      var light = document.documentElement.getAttribute("data-theme") === "light";
      toolbar.content = light ? "#f8f8fa" : "#0b0b0d";
      if (scheme) scheme.content = light ? "light" : "dark";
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
