/* QUBIQOIN Wallet: the wallets of this computer.

   Several wallets can be unlocked at the same time. One of them is active: the page shows it,
   sends from it and receives to it, and every wallet view names it. This module draws what is
   about all of them: the list behind the wallet chip of the top bar (with the total of the
   unlocked wallets), the lock screen, the list in Settings and the dialog that deletes a wallet.

   A locked wallet shows no amount, not even a remembered one. Its file is encrypted, the wallet
   keeps no copy of its balance anywhere, and a figure from earlier could be wrong by now, so
   there is nothing honest to show. The total adds the unlocked wallets only and says how many
   it leaves out.

   Like app.js, this module only ever writes text nodes. */

const WALLET_TABS = ["overview", "send", "receive", "history", "qid", "security"];

export function walletsUi(c, hooks) {
  const { h, icon, svgEl, put, setText, api, toast, fail, openModal, closeModal, confirmModal, button, field, notice, qbq, refreshNow } = c;

  // ---------------------------------------------------------------- words

  const amount = (q) => [qbq(q), h("small", { text: " QBQ" })];
  const netWords = (S) => (S.app.devnet ? "Devnet \u00b7 test coins, no value" : S.app.network_name);
  function untilWords(secs) {
    const s = Math.max(0, Number(secs) || 0);
    if (s < 60) return "less than a minute";
    if (s < 3600) return Math.ceil(s / 60) + " min";
    const m = Math.round((s % 3600) / 60);
    return Math.floor(s / 3600) + " h" + (m ? " " + m + " min" : "");
  }
  function lockWords(w) {
    if (!w.unlocked) return "Locked";
    const first = w.active ? "Active" : "Unlocked";
    if (w.locks_in_secs === null || w.locks_in_secs === undefined) return first + " \u00b7 never locks itself";
    return first + " \u00b7 locks in " + untilWords(w.locks_in_secs);
  }
  function stateLine(w) {
    return [!w.unlocked && w.active ? "Selected" : null, lockWords(w), w.backup_confirmed ? null : "backup not confirmed", w.miner_pays ? "the miner pays here" : null]
      .filter(Boolean).join(" \u00b7 ");
  }
  // Keys of put(): the minutes of a countdown, never its seconds, so nothing is rebuilt every poll.
  const keyOf = (S) => [S.app.network, S.wallets.map((w) => [w.id, w.name, w.active, w.unlocked, w.backup_confirmed, w.miner_pays, w.balance,
    w.locks_in_secs === null || w.locks_in_secs === undefined ? null : Math.ceil(w.locks_in_secs / 60)]), S.wallet_totals];

  // ---------------------------------------------------------------- actions

  async function switchTo(w, S) {
    if (w.active && S.unlocked) return;
    const r = await api("/api/wallets/use", { id: w.id });
    await refreshNow();
    if (r.unlocked) toast("Now showing " + w.name + ".");
  }
  async function lockOne(w) {
    await api("/api/lock", { id: w.id });
    await refreshNow();
    toast(w.name + " is locked. Its keys are no longer in memory.");
  }
  async function lockAll() {
    const r = await api("/api/lock", { all: true });
    await refreshNow();
    toast(r.locked === 1 ? "One wallet was locked." : r.locked + " wallets were locked. Their keys are no longer in memory.");
  }
  async function rename(w) {
    const input = h("input", { type: "text", maxlength: "40", value: w.name, autocomplete: "off" });
    if (!(await confirmModal({ title: "Rename " + w.name, ok: "Rename", body: [field("Name", input)] }))) return;
    await api("/api/wallets/rename", { id: w.id, name: input.value });
    await refreshNow();
  }
  function add(S) {
    if (S.wallet_totals.unlocked >= S.wallet_totals.max_unlocked) {
      toast("At most " + S.wallet_totals.max_unlocked + " wallets can be unlocked at the same time. Lock one first.", true);
      return;
    }
    hooks.onAdd();
  }

  // ---------------------------------------------------------------- the total

  function totalBlock(S) {
    const t = S.wallet_totals;
    const none = t.unlocked === 0;
    const label = t.wallets === 1 ? "Balance of the unlocked wallet" : "Total of the unlocked wallets \u00b7 " + t.unlocked + " of " + t.wallets;
    return h("div", { class: "wl-total" + (none ? " is-empty" : ""), role: "group", "aria-label": "Total of the unlocked wallets" },
      h("span", { class: "wl-total-k", text: none ? "No wallet is unlocked" : label }),
      none ? h("b", { class: "wl-total-v wl-none", text: "No total" }) : h("b", { class: "wl-total-v tnum" }, amount(t.total)),
      none ? null : h("span", { class: "wl-total-s tnum", text: "Confirmed " + qbq(t.confirmed) + " \u00b7 Pending " + qbq(t.pending) + " QBQ" }),
      t.locked > 0 ? h("span", { class: "wl-total-n" }, icon("lock"),
        h("span", { text: (t.locked === 1 ? "1 locked wallet is" : t.locked + " locked wallets are") + " not included: a locked wallet's balance is not known until it is unlocked." })) : null);
  }

  // ---------------------------------------------------------------- one wallet as a row

  function row(w, S, where) {
    const b = w.balance;
    const main = h("button", { class: "wl-main", type: "button", "aria-current": w.active ? "true" : null,
      title: w.active ? (w.unlocked ? "The active wallet" : "Unlock " + w.name) : w.unlocked ? "Switch to " + w.name : "Choose " + w.name + " and unlock it",
      on: { click: async () => { if (where === "panel") closePanel(); try { await switchTo(w, S); } catch (e) { fail(e); } } } },
      h("span", { class: "wl-ic" }, icon(w.unlocked ? "wallet" : "lock")),
      h("span", { class: "wl-t" }, h("b", { text: w.name }), h("small", { text: stateLine(w) })),
      b ? h("span", { class: "wl-amt tnum" }, h("b", null, amount(b.total)),
        b.pending ? [h("small", { text: "Confirmed " + qbq(b.confirmed) }), h("small", { class: "wl-pending", text: "Pending " + qbq(b.pending) })] : h("small", { text: "All confirmed" }))
        : h("span", { class: "wl-amt wl-hidden" }, h("small", { text: "No amount while locked" })));
    const acts = [];
    const wide = where === "settings";
    if (wide) {
      if (!w.active || !w.unlocked) acts.push(button(w.unlocked ? "Switch" : "Unlock", { small: true, on: () => switchTo(w, S) }));
      acts.push(button("Rename", { small: true, on: () => rename(w) }));
    }
    if (w.unlocked) {
      const lock = button(wide ? "Lock" : "", { small: true, icon: "lock", kind: wide ? "" : "btn-ghost btn-icon", title: "Lock " + w.name + " only", on: () => lockOne(w) });
      if (!wide) lock.setAttribute("aria-label", "Lock " + w.name);
      acts.push(lock);
    }
    const del = button(wide ? "Delete" : "", { small: true, kind: "btn-ghost wl-del" + (wide ? "" : " btn-icon"), icon: "trash", title: "Delete " + w.name + " from this computer",
      on: () => { if (where === "panel") closePanel(); deleteFlow(w); } });
    if (!wide) del.setAttribute("aria-label", "Delete " + w.name);
    acts.push(del);
    return h("div", { class: "wl-row", data: { state: w.unlocked ? "unlocked" : "locked", active: w.active ? "1" : "" } }, main, h("span", { class: "wl-acts" }, acts));
  }

  // ---------------------------------------------------------------- the list behind the chip

  const box = document.getElementById("switcher");
  box.classList.add("wl-panel");
  let panelState = null;
  function panelBody(S) {
    return [
      h("div", { class: "wl-head" }, h("span", { class: "t-label", text: "Wallets on this computer" }), h("span", { class: "tag net" + (S.app.devnet ? " devnet" : ""), text: netWords(S) })),
      totalBlock(S),
      h("div", { class: "wl-list", role: "list" }, S.wallets.map((w) => row(w, S, "panel"))),
      h("div", { class: "wl-foot" },
        button("Add a wallet", { small: true, icon: "plus", on: async () => { closePanel(); add(S); } }),
        S.wallet_totals.unlocked > 0 ? button(S.wallet_totals.unlocked > 1 ? "Lock all" : "Lock", { small: true, icon: "lock", on: async () => { closePanel(); await lockAll(); } }) : null,
        button("Manage in Settings", { small: true, kind: "btn-ghost", on: () => { closePanel(); hooks.go("settings"); } })),
    ];
  }
  function togglePanel(S) {
    if (!box.hidden) { closePanel(); return; }
    panelState = S;
    box._memo = undefined;
    put(box, keyOf(S), () => panelBody(S));
    box.hidden = false;
    const first = box.querySelector(".wl-main[aria-current]") || box.querySelector(".wl-main");
    if (first) setTimeout(() => first.focus(), 20);
  }
  function closePanel() { box.hidden = true; panelState = null; }
  function refreshPanel(S) { if (!box.hidden && panelState) { panelState = S; put(box, keyOf(S), () => panelBody(S)); } }
  box.addEventListener("keydown", (e) => { if (e.key === "Escape") { e.preventDefault(); closePanel(); document.getElementById("walletChip").focus(); } });

  // The chip of the top bar: the active wallet, and how many are unlocked.
  function chip(S) {
    const active = S.wallets.find((w) => w.active);
    const el = document.getElementById("walletChip");
    el.hidden = !active || !S.app.launched;
    if (!active) return;
    setText(document.getElementById("walletChipName"), active.name);
    const t = S.wallet_totals;
    if (t.wallets > 1) el.dataset.more = t.unlocked + " of " + t.wallets + " unlocked"; else delete el.dataset.more;
    el.dataset.state = active.unlocked ? "unlocked" : "locked";
    el.title = "Wallets: " + t.unlocked + " of " + t.wallets + " unlocked. Click to switch.";
  }

  // Every wallet view says which wallet it shows.
  function badge(el, S, tab) {
    const w = S && S.wallet;
    const show = !!w && WALLET_TABS.includes(tab);
    el.hidden = !show;
    if (!show) return;
    put(el, [w.name, S.wallet_totals.unlocked], () => [icon("wallet"), h("span", { text: "Showing " }), h("b", { text: w.name }),
      S.wallet_totals.unlocked > 1 ? h("small", { text: "one of " + S.wallet_totals.unlocked + " unlocked wallets" }) : null]);
  }

  // ---------------------------------------------------------------- the list in Settings

  const card = h("div", { class: "wl-card", id: "walletsCard" });
  function updateCard(S) {
    put(card, keyOf(S), () => [
      totalBlock(S),
      h("div", { class: "wl-list", role: "list" }, S.wallets.map((w) => row(w, S, "settings"))),
      h("p", { class: "faint wl-fine", text: "Every wallet has its own password and locks on its own timer. Deleting a wallet moves its file to the Recycle Bin unless you choose to delete it permanently; only its recovery phrase can restore it after that." }),
      h("div", { class: "cluster" },
        button("Add a wallet", { icon: "plus", on: () => add(S) }),
        S.wallet_totals.unlocked > 1 ? button("Lock all", { icon: "lock", on: lockAll }) : null),
    ]);
  }

  // ---------------------------------------------------------------- deleting a wallet

  function deleteFlow(w) {
    const S = c.state();
    const fresh = () => (c.state().wallets.find((x) => x.id === w.id) || w);
    const net = netWords(S);
    const typed = h("input", { type: "text", autocomplete: "off", spellcheck: "false", autocapitalize: "off", id: "delName", placeholder: w.name });
    const pw = h("input", { type: "password", autocomplete: "current-password", id: "delPw" });
    const noBackup = h("input", { type: "checkbox", id: "delNoBackup" });
    const forever = h("input", { type: "checkbox", id: "delForever" });
    const modeBin = h("input", { type: "radio", name: "delMode", value: "bin", checked: true, id: "delModeBin" });
    const modeGone = h("input", { type: "radio", name: "delMode", value: "gone", id: "delModeGone" });
    const err = h("p", { class: "field-error wl-err", role: "alert", hidden: true });
    const go = h("button", { class: "btn btn-danger", type: "button", id: "delGo", disabled: true }, icon("trash"), h("span", { text: "Move to the Recycle Bin" }));
    const foreverBox = h("label", { class: "switch wl-forever", hidden: true }, forever,
      h("span", null, h("b", { text: "I understand that this cannot be undone" }), h("small", { text: "The file is deleted from the disk. Windows cannot bring it back." })));
    const b = w.balance;
    const summary = h("div", { class: "wl-del-sum" },
      h("span", { class: "wl-ic" }, icon(w.unlocked ? "wallet" : "lock")),
      h("div", { class: "wl-t" }, h("b", { text: w.name }), h("small", { text: net + " \u00b7 " + (w.unlocked ? "unlocked" : "locked") + (w.backup_confirmed ? " \u00b7 backup confirmed" : " \u00b7 backup never confirmed") })),
      b ? h("div", { class: "wl-amt tnum" }, h("b", null, amount(b.total)), h("small", { text: "Confirmed " + qbq(b.confirmed) + " \u00b7 Pending " + qbq(b.pending) }))
        : h("div", { class: "wl-amt wl-hidden" }, h("small", { text: "Balance not known while locked" })));
    const lockedNote = w.unlocked ? null : h("div", { class: "wl-del-locked" },
      h("p", { class: "muted", text: "This wallet is locked, so its balance is not known. Unlock it first to see what it holds, or type its password below to delete it without looking." }),
      button("Unlock it first", { small: true, on: async () => { closeModal(); await api("/api/wallets/use", { id: w.id }); await refreshNow(); } }));
    const check = () => {
      const x = fresh();
      const nameOk = typed.value.trim() === x.name;
      const ok = nameOk && (x.backup_confirmed || noBackup.checked) && (!modeGone.checked || forever.checked) && (x.unlocked || pw.value.length > 0) && !x.miner_pays;
      go.disabled = !ok;
      typed.setAttribute("aria-invalid", typed.value && !nameOk ? "true" : "false");
      foreverBox.hidden = !modeGone.checked;
      go.className = "btn btn-danger" + (modeGone.checked ? " wl-go-forever" : "");
      setText(go.querySelector("span"), modeGone.checked ? "Delete permanently" : "Move to the Recycle Bin");
    };
    for (const el of [typed, pw]) el.addEventListener("input", () => { err.hidden = true; check(); });
    for (const el of [noBackup, forever, modeBin, modeGone]) el.addEventListener("change", () => { err.hidden = true; check(); });
    go.addEventListener("click", async () => {
      if (go.disabled) return;
      const x = fresh();
      go.disabled = true;
      err.hidden = true;
      try {
        const r = await api("/api/wallets/delete", { id: w.id, typed_name: typed.value, password: x.unlocked ? "" : pw.value,
          permanent: modeGone.checked, confirm_permanent: forever.checked, confirm_no_backup: x.backup_confirmed || noBackup.checked });
        pw.value = "";
        closeModal();
        await refreshNow();
        if (r.how === "recycle_bin") {
          openModal({ title: r.name + " is in the Recycle Bin",
            body: [notice("ok", "Moved, not destroyed", "Windows keeps the file " + r.files[0] + " in the Recycle Bin. To restore it, open the Recycle Bin, right-click that file and choose Restore: the wallet lists it again within seconds, under the same name, and it opens with the same password."),
              notice("warn", "Emptying the Recycle Bin deletes it for good", "After that, only the recovery phrase of " + r.name + " can bring its coins back.")],
            actions: [button("Done", { kind: "btn-primary", on: () => closeModal() })] });
        } else {
          toast(r.name + " was deleted from this computer. Only its recovery phrase can restore it.");
        }
      } catch (e) {
        err.replaceChildren(icon("alert"), h("span", { text: e.message }));
        err.hidden = false;
        if (e.status === 400 && /password/i.test(e.message)) { pw.setAttribute("aria-invalid", "true"); pw.focus(); pw.select(); }
        check();
      }
    });
    openModal({
      title: "Delete " + w.name + "?",
      wide: true,
      body: [
        summary,
        lockedNote,
        w.miner_pays ? notice("bad", "The miner pays its rewards to this wallet", "Stop mining first, or start it again for another wallet. New rewards would otherwise go to an address whose keys are no longer on this computer.") : null,
        notice("warn", "Keep the recovery phrase", "Deleting removes the wallet file from this computer. The coins stay on the chain, and the 24 words of the recovery phrase are the only way to get them back on any computer. Without the phrase, the coins are lost for good."),
        w.backup_confirmed ? null : h("div", { class: "wl-danger" },
          notice("bad", "The backup of this wallet was never confirmed", "Nobody has checked that you have a correct copy of its recovery phrase, and there may be no other copy of this wallet anywhere. If you delete it without the phrase, its coins cannot be recovered by anyone."),
          h("label", { class: "switch" }, noBackup, h("span", null, h("b", { text: "I have the recovery phrase, or I accept losing these coins" }), h("small", { text: "Confirming the backup first (Security) is the safer way." })))),
        h("fieldset", { class: "wl-mode" }, h("legend", { class: "field-label", text: "How" }),
          h("label", { class: "wl-opt" }, modeBin, h("span", null, h("b", { text: "Move to the Recycle Bin (recommended)" }), h("small", { text: "The file can be restored from the Recycle Bin; the wallet then lists it again." }))),
          h("label", { class: "wl-opt wl-opt-danger" }, modeGone, h("span", null, h("b", { text: "Delete permanently" }), h("small", { text: "The file is erased from the disk. It cannot be undone." })))),
        foreverBox,
        w.unlocked ? null : field("Password of " + w.name, pw, "Needed because the wallet is locked. It is checked against the file and not kept."),
        field("Type the name of the wallet to confirm: " + w.name, typed),
        err,
      ],
      actions: [button("Cancel", { on: () => closeModal() }), go],
    });
    setTimeout(() => { (w.unlocked ? typed : pw).focus(); }, 40);
  }

  // ---------------------------------------------------------------- the lock screen

  /* The qubit of the start screen, measured: the vector stands still on |0>, a definite
     state, while a slow orbit turns around the sphere. Pure SVG; the movement is CSS and
     stops with reduced motion (system or Settings). Gradient ids differ from the splash's. */
  function lockOrb() {
    const svg = svgEl("svg", { class: "lk-svg", viewBox: "0 0 200 200", focusable: "false", "aria-hidden": "true" });
    const defs = svgEl("defs");
    const grad = (id, kind, stops, attrs) => {
      const g = svgEl(kind, Object.assign({ id }, attrs));
      for (const [cls, off] of stops) g.appendChild(svgEl("stop", { class: cls, offset: off }));
      defs.appendChild(g);
    };
    grad("lkBody", "radialGradient", [["lk-body-hi", "0"], ["lk-body-mid", ".55"], ["lk-body-lo", "1"]], { cx: "40%", cy: "34%", r: "72%" });
    grad("lkHalo", "radialGradient", [["lk-halo-in", "0"], ["lk-halo-out", "1"]], { cx: "50%", cy: "50%", r: "50%" });
    svg.appendChild(defs);
    const add = (tag, attrs) => { const e = svgEl(tag, attrs); svg.appendChild(e); return e; };
    add("circle", { class: "lk-orbit", cx: 100, cy: 100, r: 88 });
    add("circle", { class: "lk-sweep", cx: 100, cy: 100, r: 88, pathLength: 100 });
    add("circle", { class: "lk-body", cx: 100, cy: 100, r: 62 });
    add("path", { class: "lk-eq lk-eq-back", d: "M38 100A62 18.32 0 0 1 162 100" });
    add("ellipse", { class: "lk-meridian", cx: 100, cy: 100, rx: 26, ry: 62 });
    add("path", { class: "lk-axis", d: "M100 40.77V159.23" });
    add("path", { class: "lk-eq lk-eq-front", d: "M38 100A62 18.32 0 0 0 162 100" });
    add("circle", { class: "lk-rim", cx: 100, cy: 100, r: 62 });
    add("path", { class: "lk-vec", d: "M100 100V47" });
    const tip = add("g", { class: "lk-tip", transform: "translate(100 40.77)" });
    tip.appendChild(svgEl("circle", { class: "lk-halo", r: 17 }));
    tip.appendChild(svgEl("circle", { class: "lk-dot", r: 5.2 }));
    tip.appendChild(svgEl("circle", { class: "lk-core", r: 1.8 }));
    add("circle", { class: "lk-centre", cx: 100, cy: 100, r: 2.2 });
    add("circle", { class: "lk-pole", cx: 100, cy: 159.23, r: 2.4 });
    const ket = (x, y, t) => { const e = add("text", { class: "lk-ket", x, y }); e.textContent = t; };
    ket(108, 33, "|0\u27e9");
    ket(108, 174, "|1\u27e9");
    return h("div", { class: "lk-orb" }, svg, h("span", { class: "lk-seal", title: "Locked" }, icon("lock")));
  }

  // The password field outlives a rebuild of the screen: typing is never lost.
  const pw = h("input", { type: "password", autocomplete: "current-password", id: "unlockPw", spellcheck: "false", autocapitalize: "off", "aria-describedby": "unlockErr unlockCaps unlockHint" });
  const eye = h("button", { class: "lk-eye", type: "button", "aria-label": "Show password", "aria-pressed": "false", "aria-controls": "unlockPw", title: "Show password" }, icon("eye"));
  const caps = h("p", { class: "lk-caps", id: "unlockCaps", role: "status", hidden: true }, icon("alert"), h("span", { text: "Caps Lock is on" }));
  const err = h("p", { class: "lk-err", id: "unlockErr", role: "alert", hidden: true }, icon("alert"), h("span"));
  const go = h("button", { class: "btn btn-primary btn-lg lk-go", type: "button", id: "unlockBtn" }, h("span", { class: "lk-spin", "aria-hidden": "true" }), h("span", { class: "lk-go-t", text: "Unlock" }));
  const pwWrap = h("div", { class: "lk-pw" }, pw, eye);
  let lockId = null, busy = false, lockRoot = null;

  function setShown(on) {
    pw.type = on ? "text" : "password";
    eye.setAttribute("aria-pressed", on ? "true" : "false");
    eye.setAttribute("aria-label", on ? "Hide password" : "Show password");
    eye.title = on ? "Hide password" : "Show password";
    eye.replaceChildren(icon(on ? "eye-off" : "eye"));
  }
  function showErr(text) {
    setText(err.querySelector("span"), text);
    err.hidden = false;
    pw.setAttribute("aria-invalid", "true");
    if (lockRoot) lockRoot.dataset.error = "1";
    pwWrap.classList.remove("lk-shake");
    void pwWrap.offsetWidth;
    pwWrap.classList.add("lk-shake");
  }
  function clearErr() {
    err.hidden = true;
    pw.removeAttribute("aria-invalid");
    if (lockRoot) delete lockRoot.dataset.error;
  }
  function capsFrom(e) { if (e.getModifierState) caps.hidden = !e.getModifierState("CapsLock"); }
  pw.addEventListener("keydown", (e) => { capsFrom(e); if (e.key === "Enter") { e.preventDefault(); unlock(); } });
  pw.addEventListener("keyup", capsFrom);
  pw.addEventListener("input", clearErr);
  pw.addEventListener("blur", () => { caps.hidden = true; });
  eye.addEventListener("click", () => { setShown(pw.type === "password"); pw.focus(); });
  go.addEventListener("click", () => unlock());
  pwWrap.addEventListener("animationend", () => pwWrap.classList.remove("lk-shake"));

  async function unlock() {
    if (busy || !lockId) return;
    if (!pw.value) { showErr("Type the password of this wallet."); pw.focus(); return; }
    busy = true;
    clearErr();
    go.disabled = true;
    setText(go.querySelector(".lk-go-t"), "Unlocking\u2026");
    if (lockRoot) lockRoot.dataset.busy = "1";
    try {
      await api("/api/unlock", { id: lockId, password: pw.value });
      pw.value = "";
      setShown(false);
      await refreshNow();
    } catch (e) {
      showErr(e.message);
      pw.focus();
      pw.select();
    } finally {
      busy = false;
      go.disabled = false;
      setText(go.querySelector(".lk-go-t"), "Unlock");
      if (lockRoot) delete lockRoot.dataset.busy;
    }
  }

  function renderLock(root, S) {
    const active = S.wallets.find((w) => w.active) || S.wallets[0];
    if (lockId !== active.id) { lockId = active.id; pw.value = ""; setShown(false); clearErr(); caps.hidden = true; }
    const others = S.wallets.filter((w) => w.id !== active.id);
    const st = S.settings;
    const mining = S.miner.phase !== "stopped";
    put(root, [active.id, active.name, S.app.network, S.app.network_name, st.auto_lock_sentence, st.auto_lock_never, mining && S.miner.phase_words,
      others.map((w) => [w.id, w.name, w.unlocked])], () => {
      lockRoot = h("div", { class: "lk", "aria-labelledby": "lkName" },
        h("div", { class: "lk-card" },
          lockOrb(),
          h("div", { class: "lk-meta" },
            h("span", { class: "lk-chip" }, icon("lock"), h("span", { text: "Locked" })),
            h("span", { class: "lk-chip net" + (S.app.devnet ? " devnet" : "") }, icon("globe"), h("span", { text: netWords(S) }))),
          h("h1", { class: "lk-name", id: "lkName", text: active.name }),
          h("p", { class: "lk-sub", text: "Type the password of this wallet to unlock it." }),
          h("div", { class: "lk-field" },
            h("label", { for: "unlockPw", text: "Password" }),
            pwWrap, caps, err),
          go,
          h("p", { class: "lk-hint", id: "unlockHint", text: "Unlocking takes a few seconds on purpose: the password is stretched with Argon2id, which makes guessing it slow." }),
          h("div", { class: "lk-foot" }, icon("security"),
            h("p", { text: "Its keys are in memory only while it is unlocked. " + st.auto_lock_sentence })),
          st.auto_lock_never ? h("p", { class: "lk-never" }, icon("alert"), h("span", { text: "Automatic lock is off (Settings, Locking)." })) : null),
        others.length ? h("div", { class: "lk-others" },
          h("span", { class: "t-label", text: "Other wallets on this computer" }),
          h("div", { class: "lk-list" }, others.map((w) => h("button", { class: "lk-other", type: "button", data: { state: w.unlocked ? "unlocked" : "locked" },
            title: w.unlocked ? "Switch to " + w.name + " (unlocked)" : "Unlock " + w.name + " instead",
            on: { click: async () => { try { await switchTo(w, c.state()); } catch (e) { fail(e); } } } },
            icon(w.unlocked ? "wallet" : "lock"), h("b", { text: w.name }), h("small", { text: w.unlocked ? "Unlocked \u00b7 switch" : "Locked" }))))) : null,
        h("div", { class: "lk-actions" }, button("Add another wallet", { kind: "btn-ghost", small: true, icon: "plus", on: () => add(c.state()) })),
        mining ? notice("info", "Mining continues while the wallet is locked", "The miner only has the payout address, never a key. State: " + S.miner.phase_words + ".") : null);
      return [lockRoot];
    });
    if (!busy && document.activeElement !== pw && !document.querySelector("#modal:not([hidden])")) setTimeout(() => { if (!root.hidden && document.activeElement === document.body) pw.focus(); }, 60);
  }

  return { togglePanel, closePanel, refreshPanel, chip, badge, card, updateCard, deleteFlow, renderLock };
}
