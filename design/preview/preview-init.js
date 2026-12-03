/* Preview only: lets a screenshot tool pick the theme and freeze motion through the URL.
     index.html?theme=dark        show the dark theme without storing the choice
     index.html?capture=1         freeze animations at a fixed frame and reveal everything
     index.html?fx=low            force the low-effects path
   Runs synchronously in <head>, after theme-init.js. Not part of the shared assets. */
(function () {
  "use strict";
  var root = document.documentElement;
  var query = window.location.search || "";
  function param(name) {
    var m = new RegExp("[?&]" + name + "=([^&]*)").exec(query);
    return m ? decodeURIComponent(m[1]) : null;
  }
  var theme = param("theme");
  if (theme === "dark" || theme === "light") root.setAttribute("data-theme", theme);
  var fx = param("fx");
  if (fx === "low" || fx === "high") root.setAttribute("data-fx", fx);
  if (param("capture")) root.setAttribute("data-capture", "true");
})();
