/* The header menu. Without this script every group is a plain link to its first page and its
   panel opens on hover and on keyboard focus (CSS only). With it:

     * the panels open with a short delay on hover, so crossing the header does not flash them;
     * each top item reports its state with aria-expanded;
     * ArrowDown opens a panel and moves into it; ArrowUp and ArrowDown walk its entries;
       Home and End jump to the first and last; ArrowLeft and ArrowRight move between groups;
       Escape closes the panel and returns focus to its top item; Tab works as usual;
     * on a touch screen the first tap opens the panel and the second follows the link.

   The phone menu is a <details> element and needs no script to open. */

const groups = [...document.querySelectorAll("[data-nav-group]")];

if (groups.length) {
  document.documentElement.classList.add("js-nav");
  const top = (g) => g.querySelector("[data-nav-top]");
  const items = (g) => [...g.querySelectorAll("[data-nav-panel] a")];
  let timer = 0, lastPointer = "mouse";

  const setOpen = (g, open) => {
    g.classList.toggle("is-open", open);
    top(g).setAttribute("aria-expanded", open ? "true" : "false");
  };
  const closeAll = (except) => groups.forEach((g) => { if (g !== except) setOpen(g, false); });
  const openOnly = (g) => { closeAll(g); setOpen(g, true); };

  groups.forEach((g, gi) => {
    const t = top(g);
    t.setAttribute("aria-haspopup", "true");
    t.setAttribute("aria-expanded", "false");

    g.addEventListener("pointerenter", (e) => {
      if (e.pointerType !== "mouse") return;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => openOnly(g), 70);
    });
    g.addEventListener("pointerleave", (e) => {
      if (e.pointerType !== "mouse") return;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => { if (!g.contains(document.activeElement)) setOpen(g, false); }, 180);
    });
    g.addEventListener("focusin", () => { window.clearTimeout(timer); openOnly(g); });
    g.addEventListener("focusout", (e) => { if (!g.contains(e.relatedTarget)) setOpen(g, false); });

    t.addEventListener("pointerdown", (e) => { lastPointer = e.pointerType || "mouse"; });
    t.addEventListener("click", (e) => {
      // touch: the first tap only opens the panel
      if (lastPointer !== "mouse" && !g.classList.contains("was-open")) { e.preventDefault(); g.classList.add("was-open"); openOnly(g); }
    });

    g.addEventListener("keydown", (e) => {
      const list = items(g), at = list.indexOf(document.activeElement);
      const go = (el) => { if (el) { e.preventDefault(); el.focus(); } };
      switch (e.key) {
        case "Escape":
          if (g.classList.contains("is-open")) { e.preventDefault(); t.focus(); setOpen(g, false); }
          break;
        case "ArrowDown": openOnly(g); go(at < 0 ? list[0] : list[(at + 1) % list.length]); break;
        case "ArrowUp": openOnly(g); go(at < 0 ? list[list.length - 1] : at === 0 ? t : list[at - 1]); break;
        case "Home": if (at >= 0) go(list[0]); break;
        case "End": if (at >= 0) go(list[list.length - 1]); break;
        case "ArrowRight": go(top(groups[(gi + 1) % groups.length])); break;
        case "ArrowLeft": go(top(groups[(gi + groups.length - 1) % groups.length])); break;
        default:
      }
    });
  });

  document.addEventListener("pointerdown", (e) => {
    if (!e.target.closest || !e.target.closest("[data-nav-group]")) { closeAll(null); groups.forEach((g) => g.classList.remove("was-open")); }
  });
}
