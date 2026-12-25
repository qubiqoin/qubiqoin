/* QUBIQOIN theme-init: load it synchronously in <head>, before any stylesheet paints.
   It sets data-theme and data-fx on <html> and nothing else.

   Theme: DARK is the default for everyone. The operating system preference is NOT
   followed. The native wallet can supply its saved preference on the root element.
   Other pages read localStorage "qbq-theme" ("light" or "dark"). window.qbqToggleTheme() flips and stores the choice.

   Effects: data-fx is "low" on weak devices (2 cores or fewer, 2 GB or less, Save-Data,
   reduced transparency) and "high" otherwise; localStorage "qbq-fx" overrides it.

   No inline code, no eval, no network: works under Content-Security-Policy script-src 'self'. */
(function () {
  "use strict";
  var root = document.documentElement;
  var THEME_KEY = "qbq-theme";
  var FX_KEY = "qbq-fx";

  function read(key) {
    try { return window.localStorage.getItem(key); } catch (e) { return null; }
  }
  function write(key, value) {
    try { window.localStorage.setItem(key, value); } catch (e) { /* private mode: keep it for this page only */ }
  }
  function media(query) {
    try { return !!(window.matchMedia && window.matchMedia(query).matches); } catch (e) { return false; }
  }
  function valid(theme) { return theme === "dark" || theme === "light"; }

  var nativeChoice = root.getAttribute("data-wallet-theme");
  var stored = valid(nativeChoice) ? nativeChoice : read(THEME_KEY);
  root.setAttribute("data-theme", valid(stored) ? stored : "dark");

  var fx = read(FX_KEY);
  if (fx !== "low" && fx !== "high") {
    var nav = window.navigator || {};
    var conn = nav.connection || {};
    var weak = (nav.hardwareConcurrency && nav.hardwareConcurrency <= 2) ||
      (nav.deviceMemory && nav.deviceMemory <= 2) ||
      conn.saveData === true ||
      media("(prefers-reduced-transparency: reduce)");
    fx = weak ? "low" : "high";
  }
  root.setAttribute("data-fx", fx);

  function current() { return root.getAttribute("data-theme") === "dark" ? "dark" : "light"; }

  function apply(theme, persist) {
    if (!valid(theme)) return current();
    root.setAttribute("data-theme", theme);
    if (persist) write(THEME_KEY, theme);
    try { window.dispatchEvent(new CustomEvent("qbq-theme", { detail: theme })); } catch (e) { /* very old engines */ }
    return theme;
  }

  window.qbqGetTheme = current;
  window.qbqSetTheme = function (theme) { return apply(theme, true); };
  window.qbqToggleTheme = function () { return apply(current() === "dark" ? "light" : "dark", true); };

  // Another tab changed the choice: follow it, without writing it again.
  window.addEventListener("storage", function (event) {
    if (event.key === THEME_KEY && valid(event.newValue)) apply(event.newValue, false);
  });
})();
