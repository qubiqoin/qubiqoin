/* QUBIQOIN Wallet: the sections of the page (Overview, Send, Receive, History, Q-ID, Mining,
   DNA, Settings, Security, About).

   Every section is built once and then updated from the polled state. Parts a person types
   into are never rebuilt by an update. All text goes into the document as text nodes.

   The mining calculator is the website's own module (website/shared/calc.js), served here
   unchanged, so the site and the wallet compute the same numbers. The DNA Map uses the
   website's own stylised world (website/shared/worldmap.js) in the same way. */

import { estimate } from "/assets/calc.js";
import { buildStudio, showCard } from "/ui/studio.js";
import { paymentRequest, paymentHistory } from "/ui/payments.js";
import { buildEchange } from "/ui/echange.js";
import { buildPlans } from "/ui/plans.js";
import { neuralMap, linesCaption, countryList, sizeBars, countryName } from "/ui/netmap.js";
import * as live from "/ui/live.js";
import { feeControl, feeFor, waitWords, tierName, relativeFee, coinControl, addressTable, renameDialog, estimateInputs, paymentSize, parseSplitList, splitAmounts } from "/ui/spend.js";

export function buildViews(c) {
  const { h, icon, svgEl, put, setText, api, toast, fail, openModal, closeModal, confirmModal, button, field, notice, pill, hashbox, qbq, int, hashrate, bytes, duration, when, go, refreshNow, openLink } = c;
  const S = () => c.state();
  const view = (id, ...kids) => ({ id, root: h("section", { class: "view", id: "view-" + id, hidden: true }, ...kids) });
  const card = (title, ic, ...kids) => h("div", { class: "card" }, title ? h("h3", null, ic ? icon(ic) : null, title) : null, ...kids);
  const row = (label, value, sans) => h("div", { class: "row" }, h("span", { text: label }), h("b", { class: sans ? "sans" : null }, value));
  const kpi = (label, id, note, ic) => h("div", { class: "card kpi" }, h("span", { class: "k-label" }, ic ? icon(ic) : null, label), h("span", { class: "k-value", id }), note ? h("span", { class: "k-note", id: id + "Note", text: note }) : h("span", { class: "k-note", id: id + "Note" }));
  const amount = (q) => [qbq(q), h("small", { text: "QBQ" })];
  const empty = (ic, title, text) => h("div", { class: "empty" }, icon(ic), h("b", { text: title }), text ? h("p", { text }) : null);
  const need = (s) => !!(s && s.wallet);
  /* An amount with its direction; when nothing moved (a name update, for example) it has no sign. */
  const signed = (r) => (r.amount === 0 ? "" : r.direction === "in" ? "+" : "\u2212") + qbq(r.amount);

  // ================================================================ the review dialog

  /* One dialog for every transaction: the plan, the warnings, the signing progress and the
     result. `plan` is the summary the server made. */
  function openReview(plan) {
    let timer = 0, finished = false;
    const body = h("div", { class: "stack" });
    const acts = h("div", { class: "cluster-end grow" });
    const ack = h("input", { type: "checkbox" });
    const stop = () => { clearInterval(timer); timer = 0; };
    const d = plan.detail || {};

    function reviewList(items, label, render) {
      const batch = 25;
      if (items.length <= batch) return h("div", { class: "stack" }, items.map(render));
      const list = h("div", { class: "review-list", tabindex: "0" });
      const position = h("b", { role: "status" });
      let start = 0;
      const back = button("Previous", { small: true, on: () => show(start - batch) });
      const more = button("Next", { small: true, on: () => show(start + batch) });
      function show(at) {
        start = at;
        back.disabled = start === 0;
        more.disabled = start + batch >= items.length;
        setText(position, label + " " + (start + 1) + "–" + Math.min(items.length, start + batch) + " of " + int(items.length));
        list.replaceChildren(...items.slice(start, start + batch).map((x, i) => render(x, i + start)));
        list.scrollTop = 0;
      }
      show(0);
      return h("div", { class: "stack" }, h("div", { class: "cluster" }, position, back, more), list);
    }

    function summary() {
      const rows = [];
      if (plan.kind === "payment") {
        if (d.contract) rows.push(notice("warn", d.contract_network === "mainnet" ? "Mainnet contract · real QBQ" : "Devnet contract", d.contract_note || "Double-check the amounts, contract, times and your backup. Cancelling an offer cannot unlock a funded contract early."));
        if (d.split) {
          rows.push(notice("warn","One public transaction","All recipients can see these payments together. Verify every amount and full address."));
          if (plan.review_expires) rows.push(row("Review expires", new Date(plan.review_expires * 1000).toLocaleTimeString()));
          rows.push(reviewList(d.split, "Recipients", (p, i) => h("div", { class: "resolved" },
            h("b",{text:(i+1)+". "+(p.name ? p.name+".q · " : "")+qbq(p.amount)+" QBQ"}),h("span",{class:"addr",text:p.address}))));
        } else rows.push(h("div", { class: "resolved" },
          h("span", { class: "t-label" }, icon("user"), d.name ? "Pays " + d.name + ".q, which resolves to this address" : "Pays this address"),
          h("span", { class: "addr", text: d.address }),
          d.name ? h("span", { class: "faint", text: d.verification }) : null));
        rows.push(h("div", { class: "rows" },
          row("Amount", qbq(d.amount) + " QBQ"),
          plan.fee_rate ? row(plan.fee_estimate ? tierName(plan.fee_estimate) + " rate" : "Fee rate", int(plan.fee_rate) + " qubits/kB") : null,
          row("Network fee", qbq(plan.fee) + " QBQ"),
          row(d.contract ? "Total including fee" : "Total leaving your wallet", qbq(d.total) + " QBQ")));
      } else {
        rows.push(h("div", { class: "resolved" }, h("span", { class: "t-label" }, icon("qid"), "Name"), h("span", { class: "addr", text: d.name + ".q" }),
          d.address ? h("span", { class: "addr", text: d.address }) : null));
        if (d.steps) rows.push(h("ul", { class: "practices" }, d.steps.map((s) => h("li", { text: s }))));
        if (d.fee_note) rows.push(h("p", { class: "muted", text: d.fee_note }));
        if (d.note) rows.push(h("p", { class: "muted", text: d.note }));
        rows.push(h("div", { class: "rows" },
          d.set_aside ? row("Set aside for the registration", qbq(d.set_aside) + " QBQ") : null,
          plan.name_fee ? row("Name fee (to miners)", qbq(plan.name_fee) + " QBQ") : null,
          row("Network fee of this transaction", qbq(plan.network_fee) + " QBQ")));
      }
      rows.push(h("div", { class: "rows" },
        row("Size", int(plan.size) + " bytes"),
        row("Funding inputs", int(plan.inputs)),
        row("Outputs", int(plan.outputs.length) + (plan.change ? " (one is your change: " + qbq(plan.change) + " QBQ)" : "")),
        row("Signatures to make", int(plan.signatures) + " (two post-quantum signatures each)"),
        row("Expected signing time", "about " + (plan.expected_secs < 10 ? plan.expected_secs.toFixed(1) + " s" : duration(Math.round(plan.expected_secs))) + ": " + plan.threads + (plan.threads === 1 ? " signature" : " signatures") + " at a time, " + (plan.measured ? plan.per_signature_secs.toFixed(1) + " s a round when last measured on this computer" : "about 2 s a round (not measured on this computer yet)"), true)));
      if (plan.fee_estimate) {
        const e = plan.fee_estimate;
        const w = waitWords(e, e, int, bytes, S()?.chain);
        if (e.adaptive && e.rate < 1000) {
          rows.push(notice("info", tierName(e) + " · " + relativeFee(plan.fee, d.amount) + " of the payment",
            "Only upgraded nodes and miners can include this low-fee payment. Confirmation may take longer. Check History before sending again."));
        }
        rows.push(e.extra_fee
          ? notice("warn", "Small remainder included", qbq(e.extra_fee) + " QBQ was too small to return as change and is included in the fee.")
          : notice("info", w.head, [w.text, w.pace, "Confirmation times vary."].filter(Boolean).join(" ")));
      }
      const g = plan.guard;
      rows.push(h("h3", { class: "card-title" }, icon("security"), "Transaction Guard"));
      rows.push(g.warnings.length
        ? h("div", { class: "guard-list" }, reviewList(g.warnings, "Warnings", w => notice(w.severity === "danger" ? "bad" : w.severity === "caution" ? "warn" : "info", w.title, w.text)))
        : notice("ok", "Nothing unusual found", "The recipient, the amount and the fee passed every check of the guard."));
      rows.push(notice("info", "This transaction is public", plan.public_notice));
      if (plan.needs_acknowledgement) rows.push(h("label", { class: "switch" }, ack, h("span", null, h("b", { text: "I have read the warning above and want to continue" }), h("small", { text: "Signing stays disabled until this is ticked." }))));
      return rows;
    }

    function showReview() {
      stop();
      body.replaceChildren(...summary());
      const sign = button(plan.signatures > 0 ? "Sign and send" : "Send", { kind: "btn-primary", id: "signBtn", on: async () => {
        await api("/api/send/execute", { id: plan.id, acknowledged: ack.checked });
        await refreshNow();
        showProgress();
      } });
      if (plan.needs_acknowledgement) { sign.disabled = true; ack.addEventListener("change", () => { sign.disabled = !ack.checked; }); }
      acts.replaceChildren(button("Discard", { on: async () => { await api("/api/send/discard", {}); finished = true; closeModal(); await refreshNow(); } }), sign);
    }

    function showProgress() {
      const title = h("b", { class: "mine-words" });
      const bar = h("i");
      const sub = h("p", { class: "muted" });
      const cancel = button("Stop signing", { on: async () => { const r = await api("/api/send/cancel", {}); toast(r.stopping ? "Signing stops after the signatures that are being made now. Nothing will be sent." : "Too late to stop: every signature is made and the transaction is being checked and sent.", !r.stopping); } });
      body.replaceChildren(h("div", { class: "stack" }, title, h("div", { class: "progress", role: "progressbar", "aria-label": "Signing progress" }, bar), sub,
        notice("info", "Nothing has been sent yet", "The transaction is handed to the network only after every input is signed and the wallet has checked the result against the consensus rules.")));
      acts.replaceChildren(cancel);
      const tick = () => {
        const s = S() && S().signing;
        if (!s) return;
        if (s.active) {
          const words = s.phase === "signing" ? "Signing input " + s.current + " of " + s.total : s.phase === "verifying" ? "Checking the signed transaction" : "Handing it to the network";
          setText(title, words);
          bar.style.transform = "scaleX(" + (s.total ? Math.min(1, s.done / s.total) : 0) + ")";
          setText(sub, s.done + " of " + s.total + " signatures made \u00b7 " + duration((s.elapsed_ms || 0) / 1000) + " so far");
          cancel.hidden = s.phase !== "signing";
          return;
        }
        if (s.outcome) { stop(); showOutcome(s.outcome); }
      };
      tick();
      timer = setInterval(tick, 200);
    }

    function showOutcome(o) {
      if (o.result === "sent") {
        c.tone("sent");
        finished = true;
        body.replaceChildren(notice("ok", "Sent", "The network took the transaction. It shows as pending in History until a block confirms it."),
          h("div", { class: "rows" }, row("Fee paid", qbq(o.fee) + " QBQ"), row("Size", int(o.size) + " bytes")),
          h("div", { class: "field" }, h("span", { class: "field-label", text: "Transaction id" }), hashbox(o.txid)));
        acts.replaceChildren(button("Open History", { on: () => { closeModal(); go("history"); } }), button("Done", { kind: "btn-primary", on: () => closeModal() }));
      } else if (o.result === "interrupted") {
        body.replaceChildren(notice("warn", "Signing was stopped", o.message), h("p", { class: "muted", text: "The signatures already made are kept. Continue to finish and send the payment, or discard it. Nothing was broadcast." }));
        acts.replaceChildren(button("Discard", { on: async () => { await api("/api/send/discard", {}); finished = true; closeModal(); await refreshNow(); } }),
          button(o.done >= o.total ? "Continue and send" : "Continue signing", { kind: "btn-primary", on: async () => { await api("/api/send/execute", { id: plan.id, acknowledged: true }); await refreshNow(); showProgress(); } }));
      } else {
        finished = true;
        body.replaceChildren(notice(o.result === "unknown" ? "warn" : "bad", o.result === "unknown" ? "The wallet does not know whether it was sent" : "Not sent", o.message));
        acts.replaceChildren(button("Open History", { on: () => { closeModal(); go("history"); } }), button("Close", { kind: "btn-primary", on: () => closeModal() }));
      }
      refreshNow();
    }

    /* A plan can be discarded from the page under the dialog, and it goes away when the wallet
       locks. A review of a plan that no longer exists is closed, not left standing. */
    let known = false;      // the polled state has shown this plan: only then can it be seen to go away
    const watch = setInterval(() => {
      const st = S();
      if (finished || !st) return;
      const sg = st.signing || {};
      if (st.plan && st.plan.id === plan.id) { known = true; return; }
      if (known && !sg.active && !sg.outcome) { finished = true; closeModal(); }
    }, 600);
    openModal({ title: plan.title, body, actions: [acts], wide: true, onClose: () => { stop(); clearInterval(watch); if (!finished) refreshNow(); } });
    const s = S() && S().signing;
    if (s && s.active) showProgress();
    else if (s && s.outcome && s.outcome.result === "interrupted") showOutcome(s.outcome);
    else showReview();
  }

  // ================================================================ Overview

  // Shared with Q-Pay and History. No pool value ever enters the wallet
  // balance, coin selection or transaction planning.
  let incoming = null;
  function onIncoming(next) {
    incoming = next;
    const s = S();
    if (!next) {
      for (const el of [ovEl("ovPending"), histPending, recvPending]) el.hidden = true;
      for (const el of [ovEl("ovPending"), ovEl("ovRecent"), histPending, histBody, recvPending, recvWatch]) put(el, null, () => []);
      return;
    }
    if (!ov.root.hidden) overviewActivity(s);
    if (!history.root.hidden) history.update(s);
    if (!receive.root.hidden) receive.update(s);
  }
  function pendingSummary(el, s) {
    const { count, total, coverage } = incoming?.wallet === s.wallet.id ? incoming : {};
    el.hidden = !(count > 0 && total > 0 && (coverage === "complete" || coverage === "partial"));
    if (el.hidden) { put(el, null, () => []); return; }
    put(el, [count, total, coverage], () => [
      h("div", { class: "pending-line" }, icon("receive"), h("span", { text: "Pending incoming" }),
        h("strong", { text: "+" + qbq(total) + " QBQ" })),
      h("small", { text: (count === 1 ? "1 payment" : count + " payments") +
        " awaiting confirmation. Not spendable." + (coverage === "partial" ? " Partial scan." : "") }),
    ]);
  }
  function changeNote(b) {
    const ready = b.eligible_change || 0;
    const held = Math.max(0, (b.unconfirmed || 0) + (b.unconfirmed_untrusted || 0) - ready);
    return [ready ? qbq(ready) + " QBQ of pending change is available for another payment." : "",
      held ? qbq(held) + " QBQ pending and unavailable until verified or confirmed." : ""].filter(Boolean).join(" ");
  }
  function activities(s) {
    return incoming?.wallet === s.wallet.id ? paymentHistory(s.wallet.history, incoming.rows) : s.wallet.history;
  }
  function showActivity(row) {
    if (row.observed) {
      if (incoming?.wallet === S().wallet?.id) incoming.open(row.id);
    } else openDetail(row.id);
  }
  // Filter the public activity list in memory. A wallet change must never
  // carry a filter over and make a new account appear empty.
  let activityWallet = null, activityFilter = "all";
  const activityFilters = h("div", { class: "ov-filters", role: "group", "aria-label": "Filter recent activity" },
    ...[["all", "All"], ["in", "Incoming"], ["out", "Outgoing"]].map(([value, label]) =>
      h("button", { type: "button", text: label, data: { flow: value }, "aria-pressed": String(value === "all"),
        on: { click: () => {
          const s = S();
          if (!need(s)) return;
          activityFilter = value;
          overviewActivity(s);
        } } })));
  const ov = view("overview",
    h("div", { class: "layered" }, h("div", { class: "card hero lift" },
      h("div", null,
        h("span", { class: "t-label" }, icon("wallet"), "Available to spend"),
        h("p", { class: "figure lg" }, h("span", { id: "ovAvail", text: "0.00" }), h("span", { class: "unit", text: "QBQ" })),
        h("p", { class: "faint", id: "ovConfirming", hidden: true }),
        h("div", { class: "pending-incoming", hidden: true, id: "ovPending", role: "status" }),
        h("div", { class: "hero-sub" }, h("button", {type:"button", class:"linkbtn", id:"ovPrice", text:"QBQ / BTC   ·   No verified price", on:{click:()=>go("echange")}})),
        h("div", { class: "hero-acts" }, c.paired ? null : button("Send", { kind: "btn-primary", icon: "send", on: () => go("send") }), button("Receive", { icon: "receive", on: () => go("receive") }), button("Invoices", { icon: "qpay", on: () => go("qpay") }))),
      c.emblem("lg"))),
    h("div", { class: "card ov-activity" },
      h("div", { class: "card-head" },
        h("h3", null, "Recent activity"),
        h("button", { class: "linkbtn", type: "button", on: { click: () => go("history") } }, "View history", icon("send"))),
      activityFilters,
      h("div", { id: "ovRecent" })),
    h("div", { class: "card ov-verify" }, h("div", { id: "ovVerify", class: "stack-sm" })));
  const ovLedger = h("div", { class: "card ov-ledger" },
    h("h3", null, "Balance details"),
    kpi("Pending change", "ovUnc", "Awaiting confirmation", "history"),
    kpi("Name deposits", "ovNames", "Held in Q-ID records", "qid"),
    kpi("Mining rewards", "ovImm", "Awaiting maturity", "mining"),
    kpi("Unpaid credits", "ovUnpaid", "", "coins"));
  const ovEl = (id) => ov.root.querySelector("#" + id);

  // The network summary stays visible. Expand details for live traffic and node statistics.
  const ovMap = neuralMap({ compact: true });
  const ovMapCol = h("aside", { class: "card ov-map", "aria-label": "Live DNA Map" },
    h("div", { class: "card-head" },
      h("h3", null, "Network map", h("span", { class: "live-dot", id: "ovLiveDot", title: "Pulses when a block or a transaction arrives" })),
      h("button", { class: "linkbtn", type: "button", on: { click: () => go("map") } }, "Open map", icon("send"))),
    h("p", { class: "ov-map-sum", id: "ovMapSum" }),
    h("div", { class: "ov-map-box" }, ovMap.root),
    h("p", { class: "faint ov-map-cap", id: "ovMapCap" }),
    h("ol", { class: "nm-list", id: "ovMapList" }),
    h("p", { class: "faint map-credit", id: "ovMapCredit" }),
    h("details", { class: "ov-network" },
      h("summary", null, icon("dna"), "Network activity", icon("chevron")),
      h("div", { class: "ov-map-live" },
        h("ol", { class: "ov-feed", id: "ovFeed" }),
        h("div", { id: "ovNet", class: "rows" }),
        h("button", { class: "linkbtn", type: "button", text: "Node details", on: { click: () => go("dna") } }))));
  ov.root.replaceChildren(h("div", { class: "ov-main" }, ...ov.root.children),
    h("div", { class: "stack ov-side" }, ovLedger, ovMapCol));
  const ovM = (id) => ovMapCol.querySelector("#" + id);
  function renderOvMap(d) {
    const s = S(), nm = d && d.netmap;
    if (!s) return;
    if (!d || !d.available) { setText(ovM("ovMapSum"), d && d.why ? d.why : "Waiting for your DNA."); return; }
    ovMap.update(nm);
    const light = s.chain.mode === "light";
    const total = nm ? nm.nodes_total ?? nm.nodes.length : 0, counted = nm && nm.geography === "country" ? nm.countries.length : 0;
    setText(ovM("ovMapSum"), !nm ? "Map unavailable" : !total
      ? (s.app.devnet ? "Private Devnet · No peers to show" : "Waiting for peers")
      : int(total) + (total === 1 ? " node" : " nodes") + (counted ? " · " + counted + (counted === 1 ? " country" : " countries") : ""));
    setText(ovM("ovMapCap"), !total ? "" : nm.geography === "country"
      ? (light ? "Countries observed by the remote node." : "Countries observed by your node.") : "Country data unavailable.");
    put(ovM("ovMapList"), nm ? [nm.countries, nm.peer_countries] : null, () => (nm ? countryList(h, nm, 8) : []));
    sizeBars(ovM("ovMapList"));
    setText(ovM("ovMapCredit"), counted && nm.geography_attribution ? nm.geography_attribution : "");
  }
  function renderOvFeed() {
    const ev = live.recentEvents().slice(0, 4);
    put(ovM("ovFeed"), ev.map((x) => [x.kind, x.at, x.height, x.count, Math.floor((Date.now() - x.at) / 15000)]), () => ev.length
      ? ev.map((x) => h("li", { class: x.kind }, h("b", { text: x.kind === "block" ? (x.count > 1 ? x.count + " blocks, to " + int(x.height) : "Block " + int(x.height)) : (x.count === 1 ? "1 transaction" : x.count + " transactions") }),
        h("span", { class: "faint", text: (x.kind === "block" ? "arrived " : "entered the mempool ") + duration(Math.max(1, Math.round((Date.now() - x.at) / 1000))) + " ago" })))
      : [h("li", { class: "faint", text: "Waiting for the next block or transaction." })]);
  }
  live.onData((d) => { if (!ov.root.hidden) renderOvMap(d); });
  live.onEvent((ev) => {
    if (ov.root.hidden) return;
    ovMap.pulse(ev);
    renderOvFeed();
    const dot = ovM("ovLiveDot");
    dot.classList.remove("on"); void dot.offsetWidth; dot.classList.add("on");
  });
  let ovMapShown = false;
  c.onState((s) => {
    const shown = !ov.root.hidden && !!s.app.launched;
    live.want("overview-map", shown ? 6000 : null);
    if (shown) { renderOvFeed(); if (!ovMapShown && live.current()) renderOvMap(live.current()); }
    ovMapShown = shown;
  });
  function activityRow(r) {
    const mined = r.kind === "mined", incoming = r.direction === "in";
    const label = mined ? "Mining payout" : r.kind === "name" ? "Name update" : r.kind === "internal" ? "To yourself" : incoming ? "Received" : "Sent";
    const state = { pending: "Pending", absent: "No longer seen", unknown: "Status unavailable", confirmed: r.confirmations + (r.confirmations === 1 ? " confirmation" : " confirmations"), replaced: "Replaced", conflicted: "Conflicted", reorged: "Reorganised out", immature: "Immature until height " + r.spendable_at, spendable: "Mature" }[r.state] || r.state;
    return h("div", { class: "act" }, h("span", { class: "act-ic " + (mined ? "mine" : r.kind === "name" ? "name" : incoming ? "in" : "out") }, icon(mined ? "mining" : r.kind === "name" ? "qid" : incoming ? "receive" : "send")),
      h("span", { class: "act-t" }, h("b", { text: r.observed ? "Incoming" : label }), h("small", { text: state + (r.height ? " \u00b7 block " + int(r.height) : "") })));
  }
  function activityAmount(r) {
    return h("span", { class: "amt " + (r.observed ? "observed" : r.kind === "name" ? "name" : r.direction === "in" ? "in" : "") },
      r.observed ? qbq(r.amount) : signed(r), h("small", { text: "QBQ" }));
  }
  function rowProps(r) {
    return { class: "clickable", tabindex: "0", data: { txid: r.id, state: r.state },
      on: { click: () => showActivity(r), keydown: e => { if (e.key === "Enter") showActivity(r); } } };
  }
  function overviewActivity(s) {
    pendingSummary(ovEl("ovPending"), s);
    if (activityWallet !== s.wallet.id) {
      activityWallet = s.wallet.id;
      activityFilter = "all";
    }
    for (const btn of activityFilters.children) btn.setAttribute("aria-pressed", String(btn.dataset.flow === activityFilter));
    const recent = activities(s);
    const visible = activityFilter === "all" ? recent : recent.filter(r => r.direction === activityFilter);
    put(ovEl("ovRecent"), [activityFilter, visible.slice(0, 6)], ([filter, rows]) => rows.length
      ? h("table", null, h("tbody", null, rows.map(r => h("tr", rowProps(r), h("td", null, activityRow(r)),
          h("td", { class: "num" }, activityAmount(r))))))
      : empty("history", filter === "all" ? "No activity yet" : filter === "in" ? "No incoming payments" : "No outgoing payments",
        filter === "all" ? "Payments and mining payouts will appear here." : null));
  }
  ov.update = (s) => {
    if (!need(s)) return;
    const w = s.wallet, b = w.balance, ch = s.chain;
    // The wallet's own unconfirmed change is part of what it can spend, shown as confirming.
    const available = qbq(b.spendable ?? b.available);
    setText(ovEl("ovAvail"), available);
    ovEl("ovAvail").classList.toggle("long-amount", available.length > 13);
    ovEl("ovConfirming").hidden = !changeNote(b);
    setText(ovEl("ovConfirming"), changeNote(b));
    put(ovEl("ovImm"), b.immature, () => amount(b.immature));
    const confirming = (b.unconfirmed || 0) + (b.unconfirmed_untrusted || 0);
    put(ovEl("ovUnc"), confirming, () => amount(confirming));
    put(ovEl("ovNames"), b.names, () => amount(b.names));
    const acct = s.miner_account;
    put(ovEl("ovUnpaid"), acct ? acct.unpaid : null, () => (acct ? amount(acct.unpaid) : ["-"]));
    setText(ovEl("ovUnpaidNote"), !acct ? "Waiting for node" : acct.unpaid > 0 && acct.next_payout_height ? "Eligible at block " + int(acct.next_payout_height) : "Mining credits");
    overviewActivity(s);
    put(ovEl("ovVerify"), [ch.verification, ch.mode, ch.height, ch.stage], () => [
      h("div", { class: "cluster" }, pill(ch.verification.level === "full" ? "ok" : ch.verification.level === "none" ? "bad" : ch.verification.level === "light" ? "info" : "warn", ch.mode === "full" ? "Full DNA" : "Light DNA", "dna"),
        h("span", { class: "faint", text: ch.height === null ? "" : "verified to block " + int(ch.height) })),
      ch.verification.level === "full"
        ? h("details", { class: "ov-proof" }, h("summary", { text: ch.verification.title }), h("p", { class: "muted", text: ch.verification.text }))
        : h("div", { class: "stack-sm" }, h("b", { text: ch.verification.title }), h("p", { class: "muted", text: ch.verification.text }))]);
    put(ovEl("ovNet"), [ch.mode, ch.height, ch.peers, ch.difficulty, ch.block_time_avg, ch.reachable], () => [
      row("Verified height", ch.height === null ? "-" : int(ch.height)),
      ch.mode === "full" ? row("Connected peers", ch.peers === null ? "-" : int(ch.peers)) : row("Remote node peers", ch.peers === null ? "-" : int(ch.peers)),
      row("Difficulty", ch.difficulty || "-"),
      row("Avg. block time", ch.block_time_avg ? ch.block_time_avg.toFixed(1) + " s" : "-")]);
  };

  // ================================================================ History detail (also opened from Overview)

  async function openDetail(id) {
    let d;
    try { d = await api("/api/history/detail?id=" + encodeURIComponent(id)); } catch (e) { fail(e); return; }
    const r = d.row, tx = d.tx;
    const stateTone = { pending: "warn", confirmed: "ok", replaced: "warn", conflicted: "bad", reorged: "warn", immature: "warn", spendable: "ok" }[r.state] || "info";
    const stateWord = { pending: "Pending", confirmed: "Confirmed", replaced: "Replaced", conflicted: "Conflicted", reorged: "Reorganised out", immature: "Immature", spendable: "Mature" }[r.state] || r.state;
    const io = (list, isOut) => list.length ? h("div", { class: "table-wrap" }, h("table", null, h("thead", null, h("tr", null, h("th", { text: isOut ? "Output" : "Input" }), h("th", { text: "Address" }), h("th", { class: "num", text: "QBQ" }))),
      h("tbody", null, list.map((x, i) => h("tr", null,
        h("td", { class: "nowrap" }, isOut ? "#" + (x.index ?? i) + " " + (x.kind || "") : (x.reward ? "reward" : "coin")),
        h("td", null, h("span", { class: "addr", text: x.address || (x.data ? "data: " + x.data : "-") }), x.mine ? [" ", h("span", { class: "tag accent", text: "yours" })] : null, x.name ? [" ", h("span", { class: "tag", text: x.name + ".q " + (x.op || "") })] : null),
        h("td", { class: "num", text: x.value === null || x.value === undefined ? "-" : qbq(x.value) })))))) : h("p", { class: "faint", text: "None." });
    const body = [
      h("div", { class: "cluster" }, pill(stateTone, stateWord), h("span", { class: "muted", text: r.note })),
      h("div", { class: "rows" },
        row(r.direction === "in" ? "Received" : r.kind === "internal" ? "Moved" : "Sent to others", qbq(r.amount) + " QBQ"),
        r.fee !== null && r.fee !== undefined ? row("Fee", qbq(r.fee) + " QBQ") : null,
        tx && tx.size ? row("Size", int(tx.size) + " bytes") : r.size ? row("Size", int(r.size) + " bytes") : null,
        row("Confirmations", int(r.confirmations)),
        r.height ? row("Block", int(r.height)) : null,
        r.time ? row("Block time", when(r.time), true) : null,
        r.spendable_at ? row("Spendable from height", int(r.spendable_at)) : null),
      h("div", { class: "field" }, h("span", { class: "field-label", text: r.kind === "mined" ? "Payout id" : "Transaction id" }), hashbox(r.id)),
    ];
    if (tx) body.push(h("h3", { class: "card-title", text: "Inputs" }), io(tx.inputs, false), h("h3", { class: "card-title", text: "Outputs" }), io(tx.outputs, true));
    else if (r.kind !== "mined") body.push(notice("info", "Inputs and outputs are not available now", "The node did not return this transaction (it may not be reachable, or the transaction is no longer in its memory pool)."));
    body.push(h("p", { class: "faint", text: d.note }));
    const a = S().app;
    const acts = [];
    if (a.has_public_explorer) acts.push(button("Open in the block explorer", { icon: "external", on: () => openLink(r.kind === "mined" ? "explorer-block" : "explorer-tx", r.kind === "mined" ? String(r.height) : r.id) }));
    else body.push(h("p", { class: "faint", text: a.devnet ? "Devnet is a private chain on this computer: the public block explorer does not show it." : "The public block explorer shows mainnet only." }));
    acts.push(button("Close", { kind: "btn-primary", on: () => closeModal() }));
    openModal({ title: r.kind === "mined" ? "Mining payout" : "Transaction", body, actions: acts, wide: true });
  }

  // ================================================================ Send

  const sendTo = h("input", { type: "text", id: "sendTo", autocomplete: "off", spellcheck: "false", autocapitalize: "off", placeholder: "Address, Q-ID name or Q-Pay request" });
  const requestInfo = h("div", { id: "sendInvoice", hidden: true });
  const sendAmt = h("input", { type: "text", id: "sendAmt", inputmode: "decimal", autocomplete: "off", placeholder: "0.00" });
  const sendResolved = h("div", { id: "sendResolved" });
  const sendGuard = h("div", { class: "guard-list", id: "sendGuard" });
  const ceilingIn = h("input", { type: "text", inputmode: "decimal", id: "ceilingIn" });
  const sendPending = h("div", { id: "sendPending" });
  const maxNote = h("div", { class: "field-hint", id: "maxNote" });
  const amtHint = h("div", { class: "field-hint", id: "amtHint" });
  let useMax = false, owner = null, checkSeq = 0, checkTimer = 0;
  const pickedCoins = new Set();
  const typedQubit = t => {
    const m = /^(\d+)(?:\.(\d{0,8}))?$/.exec(String(t || "").trim().replace(/,/g, ""));
    const n = m && Number(m[1]) * 100000000 + Number((m[2] || "").padEnd(8, "0"));
    return Number.isSafeInteger(n) ? n : null;
  };
  function sendModel(o, rate) {
    const coins = S()?.wallet?.coins || [];
    if (!useMax) return estimateInputs(o, coins, typedQubit(sendAmt.value), rate, pickedCoins);
    const available = coins.filter(x => x.spendable);
    const inputs = pickedCoins.size ? available.filter(x => pickedCoins.has(x.outpoint)) :
      available.filter(x => x.value > feeFor(o.input_bytes, rate)).sort((a,b) => b.value - a.value).slice(0, o.max_inputs);
    const size = paymentSize(o, Math.max(1, inputs.length), false);
    const cost = feeFor(size, rate);
    const amount = inputs.reduce((sum, x) => sum + x.value, 0) - cost;
    const enough = amount >= Math.max(o.dust_floor, feeFor(o.input_bytes, rate)) &&
      (pickedCoins.size ? inputs.length === pickedCoins.size : rate !== o.rate || o.max?.amount === amount);
    return { inputs: inputs.length, size, fee: cost, amount, change: false, enough, extra: 0 };
  }
  const fee = feeControl(c, "fee", sendModel, (o, est, rate) => {
    if (!ceilingIn.value) ceilingIn.value = qbq(o.fee_ceiling);
    const min = Math.max(o.dust_floor, feeFor(o.input_bytes, rate));
    const small = !useMax && est.amount > 0 && est.amount < min;
    setText(amtHint, small ? "Minimum payment at this rate is " + qbq(min) + " QBQ." : "");
    amtHint.classList.toggle("warn", small);
    if (useMax) {
      sendAmt.value = est.enough ? qbq(est.amount) : "";
      setText(maxNote, !est.enough ? "No valid maximum at this fee. Check spendable inputs." :
        pickedCoins.size ? "Selected inputs after the fee." : o.max?.transactions_for_everything > 1 ?
        "Maximum for one transaction. Remaining funds stay in your wallet." : "Available balance after the fee.");
    }
  });
  const sizeChanged = fee.recompute;
  const coinCtl = coinControl(c, pickedCoins, sizeChanged);
  const loadOpts = () => fee.load();
  c.onState(s => {
    const current = s.unlocked ? s.active : null;
    if (current === owner) return;
    owner = current;
    fee.reset();
    pickedCoins.clear();
    useMax = false;
    ceilingIn.value = "";
    setText(maxNote, "");
    setText(amtHint, "");
  });
  const maxButton = button("Max", { id: "maxBtn", on: async () => {
    if (sendAmt.readOnly) return;
    useMax = true;
    await loadOpts();
  } });
  const shareButtons = [30, 50].map(p => button(p + "%", { small:true, on:() => {
    if (sendAmt.readOnly) return;
    const wallet = S()?.wallet;
    const available = pickedCoins.size ? (wallet?.coins || []).filter(x => x.spendable && pickedCoins.has(x.outpoint))
      .reduce((n,x) => n+x.value,0) : (wallet?.balance?.spendable ?? wallet?.balance?.available);
    if (!Number.isSafeInteger(available) || available <= 0) throw new Error("No spendable balance.");
    const amount = Number(BigInt(available)*BigInt(p)/100n);
    sendAmt.value = amount ? qbq(amount) : "";
    sendAmt.dispatchEvent(new Event("input"));
  } }));
  let requestExpires = 0;
  function liveCheck() {
    clearTimeout(checkTimer);
    const mine = ++checkSeq;
    let text = sendTo.value.trim();
    if (sendAmt.readOnly) {
      requestExpires = 0;
      sendAmt.value = "";
      sendAmt.readOnly = maxButton.disabled = false;
      shareButtons.forEach(b => b.disabled = false);
      requestInfo.hidden = true;
      requestInfo.replaceChildren();
      sizeChanged();
    }
    if (/^qubiqoin:/i.test(text)) {
      useMax = false;
      sendAmt.readOnly = maxButton.disabled = true;
      shareButtons.forEach(b => b.disabled = true);
      sendAmt.value = "";
      setText(maxNote, "");
      sendResolved.replaceChildren();
      try {
        const request = paymentRequest(text, S().app.address_prefix);
        text = request.address;
        requestExpires = request.expires;
        sendAmt.value = request.amount;
        requestInfo.replaceChildren(notice("info", "Q-Pay · " + request.id,
          "Expires " + when(request.expires) + ". Check the address and amount independently." +
            (request.label ? " The requester added “" + request.label + "”." : "")));
        requestInfo.hidden = false;
      } catch (e) {
        sendGuard.replaceChildren(notice("bad", "Cannot use this request", e.message));
        return;
      } finally { sizeChanged(); }
    }
    if (!text) { sendResolved.replaceChildren(); sendGuard.replaceChildren(h("p", { class: "muted", text: "Enter a recipient: the guard checks it as you type." })); return; }
    checkTimer = setTimeout(async () => {
      try {
        const r = await api("/api/send/check", { recipient: text, amount: sendAmt.value });
        if (mine !== checkSeq) return;
        sendResolved.replaceChildren(h("div", { class: "resolved" },
          h("span", { class: "t-label" }, icon(r.is_name ? "qid" : "check"), r.is_name ? r.name + ".q resolves to this address" : "A valid address of this network"),
          h("span", { class: "addr", id: "resolvedAddr", text: r.address }),
          r.is_name ? h("span", { class: "faint", text: r.verification }) : null));
        sendGuard.replaceChildren(...(r.warnings.length ? r.warnings.map((w) => notice(w.severity === "danger" ? "bad" : w.severity === "caution" ? "warn" : "info", w.title, w.text)) : [notice("ok", "Nothing unusual about this recipient", "Amount and fee are checked when you review.")]));
      } catch (e) {
        if (mine !== checkSeq) return;
        sendResolved.replaceChildren();
        sendGuard.replaceChildren(notice("bad", "This recipient cannot be paid", e.message));
      }
    }, 420);
  }
  sendTo.addEventListener("input", liveCheck);
  let requestWallet = S().active;
  c.onState(s => {
    if ((!s.unlocked || s.active !== requestWallet) && sendAmt.readOnly) {
      sendTo.value = "";
      liveCheck();
    }
    requestWallet = s.active;
  });
  sendAmt.addEventListener("input", () => { useMax = false; setText(maxNote, ""); sizeChanged(); });
  const send = view("send",
    sendPending,
    h("div", { class: "grid-side" },
      h("div", { class: "card" },
        h("div", { class: "field" }, h("div", { class: "card-head" },
          h("label", { for: "sendTo", text: "Recipient" }),
          !c.paired ? button("Split payment", { id: "sendSplit", small: true, icon: "qsplit", title: "Pay multiple recipients", on: () => go("split") }) : null),
          sendTo, requestInfo, sendResolved),
        h("div", { class: "field" }, h("label", { for: "sendAmt", text: "Amount" }),
          h("div", { class: "field-row" }, h("div", { class: "input-suffix" }, sendAmt, h("span", { text: "QBQ" })),
            maxButton),
          h("div",{class:"cluster"},shareButtons),
          h("div", { class: "field-hint", id: "sendAvail" }), amtHint, maxNote),
        h("div", { class: "field" }, fee.root),
        coinCtl.root,
        h("details", { class: "adv", id: "sendAdv" }, h("summary", null, icon("chevron"), "Advanced fee limit"),
          h("div", { class: "stack" },
            h("div", { class: "field" }, h("label", { for: "ceilingIn", text: "Maximum allowed network fee" }),
              h("div", { class: "field-row" }, h("div", { class: "input-suffix" }, ceilingIn, h("span", { text: "QBQ" })),
                button("Save", { on: async () => { const r = await api("/api/send/fee-ceiling", { ceiling: ceilingIn.value }); ceilingIn.value = qbq(r.fee_ceiling); toast("Fee ceiling saved."); await loadOpts(); } })),
              h("div", { class: "field-hint", text: "This safety limit blocks expensive payments. Only the fee in your review is charged." })))),
        h("div", { class: "cluster" }, button("Review payment", { kind: "btn-primary btn-lg", id: "reviewBtn", on: async () => {
          const request = paymentRequest(sendTo.value.trim(), S().app.address_prefix);
          const quote = fee.quote();
          let plan;
          try {
            plan = await api("/api/send/plan", { ...quote, recipient: request?.address ?? sendTo.value,
              amount: request?.amount ?? sendAmt.value, invoice_expires: request?.expires,
              max: !request && useMax, coins: pickedCoins.size ? [...pickedCoins] : null });
          } catch (e) { loadOpts(); throw e; }
          await refreshNow();
          if (!S().unlocked || S().active !== quote.wallet) return;
          openReview(plan);
        } }), h("span", { class: "faint", text: "Nothing is signed or sent until you confirm the review." }))),
      h("div", { class: "stack" },
        h("div", { class: "card" }, h("h3", null, icon("security"), "Transaction Guard"), h("p", { class: "muted", text: "Before you sign, the wallet checks the payment for the mistakes and tricks that lose coins: a wrong network, an address you never paid, a look-alike of one you know, your whole balance, an unusual fee, and a name that changed hands, is about to expire or is easily confused." }), sendGuard),
        notice("info", "Payments are public", "QUBIQOIN is a transparent ledger. Addresses, amounts and times are visible to everyone, permanently."))));
  send.shown = () => { loadOpts(); liveCheck(); };
  send.update = (s) => {
    if (!need(s)) return;
    if (requestExpires && requestExpires * 1000 <= Date.now()) liveCheck();
    if (sendAmt.readOnly) maxButton.disabled = true;
    const b = s.wallet.balance;
    setText(send.root.querySelector("#sendAvail"), "Available · " + qbq(b.spendable ?? b.available) + " QBQ. " + changeNote(b));
    // A new block changes the pool and so the expected wait.
    if (!send.root.hidden) fee.tick();
    put(sendPending, s.plan && !s.signing.active ? [s.plan.id, s.signing.phase] : s.signing.active ? "signing" : null, () => {
      if (s.signing.active) return [notice("info", "The wallet is signing a transaction", "Open the progress to follow it or to stop it.", h("div", { class: "cluster" }, button("Show progress", { small: true, on: () => openReview(s.plan || { title: "Signing", kind: "payment", detail: {}, outputs: [], guard: { warnings: [] } }) })))];
      if (!s.plan) return [];
      return [notice("warn", "A transaction is waiting for your decision", s.plan.title + ". Nothing has been sent.", h("div", { class: "cluster" },
        button("Review", { small: true, kind: "btn-primary", on: () => openReview(s.plan) }),
        button("Discard", { small: true, on: async () => { await api("/api/send/discard", {}); await refreshNow(); } })))];
    });
    coinCtl.update(s.wallet.coins);
  };

  // ================================================================ Receive

  const qrBox = h("div", { class: "qr-box", id: "qrBox" });
  const recvAddr = h("div", { id: "recvAddr" });
  const recvLabel = h("input", { type: "text", maxlength: "60", id: "recvLabel", placeholder: "For example: invoice 12" });
  const recvList = h("div", { id: "recvList" });
  const recvMining = h("div", { id: "recvMining" });
  let qrFor = "";
  const recvPending = h("div", { class: "pending-incoming", hidden: true, id: "recvPending", role: "status" });
  const recvWatch = h("small", { id: "recvWatch", class: "muted" });
  const receive = view("receive",
    h("div", { class: "card" },
      recvPending, h("div", { class: "recv" }, qrBox,
        h("div", { class: "stack" },
          h("div", { class: "field" }, h("span", { class: "field-label", text: "Your receiving address" }), recvAddr,
            h("div", { class: "field-hint", text: "The wallet shows a fresh address after each payment. Older addresses still work." }), recvWatch),
          h("div", { class: "field" }, h("label", { for: "recvLabel", text: "Label (kept in this wallet only)" }),
            h("div", { class: "field-row" }, recvLabel, button("Save label", { on: async () => { const a = S().wallet.receive.current; if (!a) return; await api("/api/receive/label", { address: a, label: recvLabel.value }); recvLabel.value = ""; toast("Label saved."); await refreshNow(); } }))),
          h("div", { class: "cluster" }, button("New address", { icon: "plus", id: "newAddrBtn", on: async () => { await api("/api/receive/new", { label: recvLabel.value }); recvLabel.value = ""; await refreshNow(); toast("A new address is ready."); } }))))),
    h("div", { class: "card" }, h("h3", null, icon("receive"), "Addresses of this wallet"), recvList),
    h("div", { class: "card" }, h("h3", null, icon("mining"), "Mining address"), recvMining));
  receive.update = (s) => {
    if (!need(s)) return;
    pendingSummary(recvPending, s);
    const ready = incoming?.wallet === s.wallet.id && ["complete", "partial"].includes(incoming.coverage);
    put(recvWatch, [ready, incoming?.live], () => [!ready ? "Waiting for a current payment scan." :
      (incoming.live ? "Live detection on" : "Automatic checks on") + " · All addresses in this wallet. Wait for confirmation before accepting a payment."]);
    const r = s.wallet.receive;
    put(recvAddr, r.current, (a) => (a ? [hashbox(a, "Copy address"), button("Share address card", {icon:"download", on:()=>showCard(c,"",a)})] : [h("p", { class: "muted", text: "The wallet is preparing an address." })]));
    if (r.current && qrFor !== r.current) {
      qrFor = r.current;
      api("/api/qr?d=" + encodeURIComponent(r.current)).then((m) => { if (qrFor === r.current) qrBox.replaceChildren(c.drawQr(m)); }).catch(() => { qrFor = ""; });
    }
    put(recvList, r.addresses, (list) => list.length
      ? addressTable(c, list, (address, label) => renameDialog(c, address, label))
      : empty("receive", "No address yet", ""));
    put(recvMining, s.wallet.mining.address, (a) => [
      h("p", { class: "muted", text: "Mining rewards are paid by consensus to this separate address, so mining income is not mixed with the addresses you hand out. The miner is given this address and nothing else: it never has a key." }),
      a ? hashbox(a, "Copy address") : h("p", { class: "faint", text: "Made when the wallet is first unlocked." })]);
  };

  // ================================================================ History

  function historyActions(r, app) {
    if (!/^[a-f0-9]{64}$/i.test(r.id)) return null;
    const block = r.kind === "mined";
    const target = block ? "explorer-block" : "explorer-tx";
    const key = block ? String(r.height) : r.id;
    const link = app.has_public_explorer && !app.devnet && (!block || Number.isSafeInteger(r.height) && r.height >= 0)
      ? app.explorer_base + (block ? "block/" : "tx/") + key : null;
    const control = (name, glyph, run) => h("button", {
      type: "button", title: name, "aria-label": name, class: "history-action",
      on: { click: e => { e.stopPropagation(); run(); }, keydown: e => e.stopPropagation() }
    }, icon(glyph));
    return h("div", { class: "history-actions" },
      control(block ? "Copy payout ID" : "Copy transaction ID", "copy", () => c.copyChecked(r.id)),
      link ? control("Copy explorer link", "link", () => c.copyChecked(link)) : null,
      link && !c.paired ? control("Open in explorer", "external", () => openLink(target, key)) : null);
  }
  let histFilter = "all";
  const histSeg = h("div", { class: "seg", role: "group", "aria-label": "Filter" });
  const histBody = h("div", { id: "histBody" });
  const histPending = h("div", { class: "pending-incoming", hidden: true, id: "histPending", role: "status" });
  const history = view("history", h("div", { class: "card" }, histPending, h("div", { class: "card-head" }, histSeg, h("span", { class: "faint", id: "histCount" })), histBody));
  const FILTERS = [["all", "All", () => true], ["pending", "Not confirmed", (r) => r.observed || ["pending", "replaced", "conflicted", "reorged"].includes(r.state)], ["in", "Received", (r) => r.direction === "in" && r.kind !== "mined"], ["out", "Sent", (r) => r.direction === "out" && r.kind !== "name"], ["mined", "Mining", (r) => r.kind === "mined"], ["name", "Names", (r) => r.kind === "name"]];
  function renderHistSeg() { histSeg.replaceChildren(...FILTERS.map(([k, label]) => h("button", { type: "button", "aria-pressed": histFilter === k ? "true" : "false", text: label, on: { click: () => { histFilter = k; renderHistSeg(); histBody._memo = null; history.update(S()); } } }))); }
  renderHistSeg();
  history.update = (s) => {
    if (!need(s)) return;
    const f = FILTERS.find((x) => x[0] === histFilter)[2];
    pendingSummary(histPending, s);
    const rows = activities(s).filter(f);
    setText(history.root.querySelector("#histCount"), rows.length + (rows.length === 1 ? " entry" : " entries"));
    put(histBody, [histFilter, rows], () => rows.length ? h("div", { class: "table-wrap" }, h("table", null,
      h("thead", null, h("tr", null, h("th", { text: "What" }), h("th", { text: "State" }), h("th", { text: "When" }), h("th", { class: "num", text: "Amount" }))),
      h("tbody", null, rows.map((r) => {
        const tone = { pending: "warn", confirmed: "ok", replaced: "warn", conflicted: "bad", reorged: "warn", immature: "warn", spendable: "ok" }[r.state] || "info";
        const word = { pending: "Pending", absent: "No longer seen", unknown: "Status unavailable", confirmed: "Confirmed", replaced: "Replaced", conflicted: "Conflicted", reorged: "Reorganised out", immature: "Immature until " + r.spendable_at, spendable: "Mature" }[r.state] || r.state;
        return h("tr", rowProps(r),
          h("td", null, activityRow(r), historyActions(r, s.app)), h("td", null, pill(tone, word)),
          h("td", { class: "nowrap" }, r.height ? h("span", null, "Block " + int(r.height), h("br"), h("small", { class: "faint", text: when(r.time) })) : h("span", { class: "faint", text: r.observed ? "Unconfirmed" : "Not in a block" })),
          h("td", { class: "num" }, activityAmount(r),
            r.fee ? [h("br"), h("small", { class: "faint", text: "fee " + qbq(r.fee) })] : null));
      })))) : empty("history", histFilter === "all" ? "No transactions yet" : "Nothing of this kind", histFilter === "all" ? "Payments you receive or send and mining payouts appear here, each with its state." : ""));
  };

  // ================================================================ Q-ID

  const qidIn = h("input", { type: "text", id: "qidIn", maxlength: "34", autocomplete: "off", spellcheck: "false", autocapitalize: "off", placeholder: "a name, 3 to 32 characters" });
  const qidResult = h("div", { id: "qidResult" });
  const qidJobs = h("div", { id: "qidJobs" });
  const qidMine = h("div", { id: "qidMine" });
  let qidShown = null;
  async function lookup() {
    const r = await api("/api/qid/lookup?name=" + encodeURIComponent(qidIn.value.trim()));
    qidShown = r;
    renderLookup();
  }
  function renderLookup() {
    const r = qidShown;
    if (!r) { qidResult.replaceChildren(); return; }
    const tone = { available: "ok", active: "info", grace: "warn", opening_soon: "warn" }[r.state];
    const word = { available: "Available", active: "Registered", grace: "Expired, in grace period", opening_soon: "Opening soon" }[r.state];
    const kids = [h("div", { class: "cluster" }, h("b", { class: "t-h3", text: r.name + ".q" }), pill(tone, word), r.mine ? h("span", { class: "tag accent", text: "yours" }) : null), h("p", { class: "muted", text: r.text })];
    if (r.target) kids.push(h("div", { class: "resolved" }, h("span", { class: "t-label", text: "Resolves to" }), h("span", { class: "addr", text: r.target }), h("span", { class: "faint", text: r.verification })));
    if (r.state === "active" && r.target) kids.push(button("Q-ID card", {icon:"download",on:()=>showCard(c,r.name+".q",r.target)}));
    for (const other of r.confusable_with) kids.push(notice("bad", "Easily confused with " + other + ".q", "You own or have paid " + other + ".q. The two names differ only by characters that look alike (0 and o, 1 and l, rn and m). Make sure this is the name you mean."));
    if (r.state === "available") {
      kids.push(h("p", { class: "muted", text: "Registration costs " + qbq(r.fee_to_register) + " QBQ: 50 QBQ for a name of 3 characters, 10 for 4, 1 for 5 or more. The fee is paid to miners through the reward pool. A name is yours for a fixed number of blocks and can be renewed." }));
      kids.push(h("div", { class: "cluster" }, r.registering ? pill("info", "Registration in progress") : button("Register " + r.name + ".q", { kind: "btn-primary", id: "qidRegister", on: async () => { const plan = await api("/api/qid/plan", { op: "register", name: r.name }); await refreshNow(); openReview(plan); } })));
    }
    qidResult.replaceChildren(h("div", { class: "card inset stack" }, kids));
  }
  qidIn.addEventListener("keydown", (e) => { if (e.key === "Enter") lookup().catch(fail); });
  function nameAction(kind, n) {
    const input = h("input", { type: "text", autocomplete: "off", spellcheck: "false", placeholder: "An address of this network" });
    const texts = {
      update: ["Point " + n.name + ".q to another address", "Payments to the name will go to this address. You stay the owner.", "New target address", "Review"],
      transfer: ["Transfer " + n.name + ".q", "The name gets a new owner. After the transfer is confirmed you cannot change or take it back.", "Address of the new owner", "Review transfer"],
    }[kind];
    openModal({ title: texts[0], body: [h("p", { class: "muted", text: texts[1] }), field(texts[2], input)],
      actions: [button("Cancel", { on: () => closeModal() }), button(texts[3], { kind: "btn-primary", on: async () => { const plan = await api("/api/qid/plan", { op: kind, name: n.name, address: input.value }); await refreshNow(); openReview(plan); } })] });
  }
  const qid = view("qid",
    h("div", { class: "card" }, h("h3", null, icon("search"), "Find a name"),
      h("div", { class: "field-row" }, h("div", { class: "input-suffix" }, qidIn, h("span", { text: ".q" })), button("Look up", { kind: "btn-primary", id: "qidLookup", on: lookup })),
      h("div", { class: "field-hint", text: "Letters a to z, digits and single hyphens inside. The answer comes from the chain your wallet verifies." }), qidResult),
    qidJobs,
    h("div", { class: "card" }, h("h3", null, icon("qid"), "Your names"), qidMine));
  qid.update = (s) => {
    if (!need(s)) return;
    put(qidJobs, s.qid_jobs, (jobs) => jobs.length ? [h("div", { class: "card" }, h("h3", null, icon("refresh"), "Registrations"), jobs.map((j) => h("div", { class: "stack-sm" },
      h("div", { class: "cluster" }, h("b", { text: j.name + ".q" }), pill(j.state === "done" ? "ok" : j.state === "failed" ? "bad" : "info", j.state === "done" ? "Registered" : j.state === "failed" ? "Failed" : "Step " + j.step + " of 2"),
        j.state === "done" || j.state === "failed" ? h("button", { class: "linkbtn", type: "button", text: "Dismiss", on: { click: async () => { try { await api("/api/qid/dismiss", { name: j.name }); await refreshNow(); } catch (e) { fail(e); } } } }) : null),
      h("p", { class: "muted", text: j.text }),
      j.progress !== null && j.state !== "done" ? h("div", { class: "progress" }, Object.assign(h("i"), { _p: j.progress })) : null,
      j.error ? h("p", { class: "warn", text: j.error }) : null)))] : []);
    for (const bar of qidJobs.querySelectorAll(".progress i")) bar.style.transform = "scaleX(" + Math.max(0, Math.min(1, bar._p || 0)) + ")";
    put(qidMine, [s.wallet.names, s.wallet.next_height], () => s.wallet.names.length ? h("div", { class: "table-wrap" }, h("table", null,
      h("thead", null, h("tr", null, h("th", { text: "Name" }), h("th", { text: "State" }), h("th", { text: "Expires" }), h("th", { text: "Resolves to" }), h("th", { text: "" }))),
      h("tbody", null, s.wallet.names.map((n) => h("tr", null,
        h("td", null, h("b", { text: n.name + ".q" })),
        h("td", null, pill(n.state === "active" ? "ok" : n.state === "grace" ? "warn" : "info", { active: "Active", grace: "Grace period", expired: "Expired", unknown: "Checking" }[n.state])),
        h("td", { class: "nowrap" }, n.expiry === null ? "-" : h("span", null, "Height " + int(n.expiry), h("br"), h("small", { class: "faint", text: n.state === "active" ? int(n.blocks_left) + " blocks left" : n.state === "grace" ? "renew before height " + int(n.grace_until) : "" }))),
        h("td", null, h("span", { class: "addr", text: n.target }), n.points_to_this_wallet ? [" ", h("span", { class: "tag accent", text: "this wallet" })] : null),
        h("td", null, h("div", { class: "cluster-end" },
          n.state === "active" ? button("Q-ID card", {small:true, icon:"download", on:()=>showCard(c,n.name+".q",n.target)}) : null,
          button("Renew", { small: true, on: async () => { const plan = await api("/api/qid/plan", { op: "renew", name: n.name }); await refreshNow(); openReview(plan); } }),
          button("Change address", { small: true, disabled: n.state !== "active", on: () => nameAction("update", n) }),
          button("Transfer", { small: true, disabled: n.state !== "active", on: () => nameAction("transfer", n) })))))))) : empty("qid", "You own no name yet", "Look a name up above. If it is available you can register it; the wallet does both steps for you."));
  };

  // ================================================================ Mining

  const mineState = h("div", { id: "mineState" });
  const mineCtl = h("div", { id: "mineCtl", class: "cluster" });
  const deviceSel = h("select", { id: "deviceSel", "aria-label": "Mining device" });
  const cpuRange = h("input", { type: "range", min: "5", max: "100", step: "5", id: "cpuRange" });
  const cpuOut = h("output", { for: "cpuRange" });
  const threadsIn = h("input", { type: "number", min: "0", max: "512", step: "1", id: "threadsIn", value: "0", inputmode: "numeric" });
  const deviceNote = h("div", { class: "field-hint", id: "deviceNote", text: "Looking for devices that can mine." });
  const resumeBox = h("input", { type: "checkbox", id: "resumeBox" });
  const mineStages = h("div", { class: "stage-list", id: "mineStages" });
  const mineCalc = h("div", { id: "mineCalc" });
  const spark = svgEl("svg", { class: "spark", viewBox: "0 0 300 64", preserveAspectRatio: "none", "aria-hidden": "true" });
  let devices = null, samples = [], cpuTouched = false, devicesAsked = false;
  cpuRange.addEventListener("input", () => { cpuTouched = true; setText(cpuOut, cpuRange.value + " %"); });
  cpuRange.addEventListener("change", () => api("/api/settings", { max_cpu: Number(cpuRange.value) }).catch(fail));
  deviceSel.addEventListener("change", () => api("/api/settings", { backend: deviceSel.value }).catch(fail));
  resumeBox.addEventListener("change", async () => { try { await api("/api/settings", { resume_mining: resumeBox.checked }); await refreshNow(); } catch (e) { fail(e); } });
  async function loadDevices(s) {
    if (devicesAsked) return;
    devicesAsked = true;
    try {
      devices = await api("/api/mining/devices");
      const usable = (b) => devices.gpus.some((g) => g.backend === b && g.usable);
      const any = devices.gpus.some((g) => g.usable);
      const opts = [["auto", "Automatic: " + (any ? "the graphics card" : "the CPU (no usable graphics card found)")], ["cpu", "CPU (" + devices.cpu_threads + " logical cores)"]];
      if (usable("cuda")) opts.push(["cuda", "NVIDIA graphics card (CUDA) only"]);
      if (usable("opencl")) opts.push(["opencl", "Graphics card (OpenCL) only"]);
      deviceSel.replaceChildren(...opts.map(([v, t]) => h("option", { value: v, text: t })));
      deviceSel.value = s.settings.mining.backend || devices.suggested.backend;
      if (!s.settings.mining.backend) await api("/api/settings", { backend: deviceSel.value });
      const names = devices.gpus.map((g) => g.name + " (" + g.backend.toUpperCase() + (g.usable ? "" : ", not usable: " + (g.error || "unknown reason")) + ")");
      setText(deviceNote, devices.suggested.why + (names.length ? " Found: " + names.join("; ") + "." : ""));
    } catch (e) { devicesAsked = false; setText(deviceNote, e.message); deviceSel.replaceChildren(h("option", { value: "cpu", text: "CPU" })); }
  }
  /* What NVML says about the NVIDIA cards, as the miner reads it (read-only). Absent without
     the NVIDIA driver; nothing is shown in its place. */
  const gpuBody = h("div", { id: "gpuBody" });
  const gpuCard = h("div", { class: "card", id: "gpuCard" }, h("div", { class: "card-head" }, h("h3", null, icon("mining"), "Graphics card"), h("span", { class: "faint", text: "read through NVML, read-only" })), gpuBody);
  function renderGpuCard(m) {
    const running = !["stopped", "error"].includes(m.phase);
    const cards = (m.gpus || []).slice().sort((a, b) => (b.mining === true) - (a.mining === true));
    put(gpuBody, [cards, running], () => {
      if (!cards.length) return [h("p", { class: "faint", text: !running ? "The miner reads the temperature, power, fan and clocks of NVIDIA cards while it runs." : "No NVIDIA card telemetry: the driver's NVML was not found, or the card is not an NVIDIA card. AMD and Intel cards are not read." })];
      const v = (x, unit) => (x === null || x === undefined ? "-" : int(x) + unit);
      return cards.map((g) => h("div", { class: "gpu-item" },
        h("div", { class: "cluster" }, h("b", { text: g.name || "NVIDIA card " + g.index }), pill(g.mining === true ? "ok" : "info", g.mining === true ? "Mining" + (g.cuda_index !== null ? " (CUDA " + g.cuda_index + ")" : "") : g.mining === false ? "Not used by this miner" : "Use not known (OpenCL)")),
        h("div", { class: "gpu-figs" },
          h("div", { class: "gpu-fig" + (g.temperature_c >= 88 ? " bad" : g.temperature_c >= 80 ? " warn" : "") }, h("span", { text: "Temperature" }), h("b", { text: v(g.temperature_c, "\u00b0C") })),
          h("div", { class: "gpu-fig" }, h("span", { text: "Power" }), h("b", { text: g.power_w === null ? "-" : Math.round(g.power_w) + " W" }), h("small", { text: g.power_limit_w ? "of " + Math.round(g.power_limit_w) + " W" : "" })),
          h("div", { class: "gpu-fig" }, h("span", { text: "Fan" }), h("b", { text: v(g.fan_percent, " %") })),
          h("div", { class: "gpu-fig" }, h("span", { text: "Load" }), h("b", { text: v(g.utilization_gpu_percent, " %") }))),
        h("div", { class: "rows" },
          row("Clocks", v(g.clock_sm_mhz, " MHz") + " SM, " + v(g.clock_mem_mhz, " MHz") + " memory"),
          row("Graphics memory", g.memory_used_mib === null ? "-" : int(g.memory_used_mib) + " of " + int(g.memory_total_mib) + " MiB"),
          g.pci_bus_id ? row("PCI bus", g.pci_bus_id) : null)));
    });
  }
  const mining = view("mining",
    h("div", { class: "card lift" }, mineState, mineCtl),
    h("div", { class: "grid-4" }, kpi("Hashrate", "mHash", "", "mining"), kpi("Accepted shares", "mAcc", "", "check"), kpi("Stale / rejected", "mBad", "", "alert"), kpi("Blocks found", "mBlocks", "", "box")),
    h("div", { class: "grid-side" },
      h("div", { class: "stack" },
        h("div", { class: "card" }, h("h3", null, icon("overview"), "Rewards, stage by stage"), h("p", { class: "muted", id: "mineRule" }), mineStages),
        h("div", { class: "card" }, h("h3", null, icon("mining"), "Calculator"), mineCalc)),
      h("div", { class: "stack" },
        h("div", { class: "card" }, h("h3", null, icon("settings"), "Device"),
          h("div", { class: "field" }, h("label", { for: "deviceSel", text: "Mine with" }), deviceSel, deviceNote),
          h("div", { class: "field" }, h("label", { for: "cpuRange", text: "CPU limit" }), h("div", { class: "range-row" }, cpuRange, cpuOut), h("div", { class: "field-hint", text: "The share of the processor's cores the miner may use when it mines on the CPU. Half by default, so the computer stays usable." })),
          h("details", { class: "adv" }, h("summary", null, icon("chevron"), "Advanced"), h("div", { class: "stack" }, field("CPU threads (0: from the limit above)", threadsIn))),
          h("label", { class: "switch" }, resumeBox, h("span", null, h("b", { text: "Resume mining after a restart" }), h("small", { text: "Off by default. Mining never starts by itself: not when the wallet is installed, started or unlocked. With this on, it starts again after a restart only if it was running when the wallet closed." })))),
        h("div", { class: "card" }, h("div", { class: "card-head" }, h("h3", null, icon("overview"), "Hashrate"), h("button", { class: "linkbtn", type: "button", text: "Open the dashboard", on: { click: () => document.getElementById("dashBtn").click() } })), spark, h("p", { class: "faint", id: "sparkNote", text: "Measured by the miner while it searches. Kept in this window only." })),
        gpuCard,
        notice("info", "The miner never has a key", "It is given the address of your DNA and your payout address, nothing else. Rewards are credited by consensus to the address inside the mined header."))));
  const mEl = (id) => mining.root.querySelector("#" + id);
  mining.shown = (s) => { if (s) loadDevices(s); };
  mining.update = (s) => {
    if (!need(s) && !s.wallets.length) return;
    const m = s.miner, ph = m.phase;
    const running = !["stopped", "error"].includes(ph);
    const orb = ph === "mining" ? "on" : ph === "error" ? "err" : running ? "wait" : "";
    const project = s.settings.uses_project_node;
    put(mineState, [ph, m.reason, m.next_step, m.problem, m.attempt, m.devices, m.last_event, m.height, project], () => [h("div", { class: "mine-state" },
      h("span", { class: "mine-orb " + orb }, icon("mining")),
      h("div", { class: "mine-words" }, h("b", { id: "mineWords", text: m.phase_words }),
        h("span", { class: "muted", text: ph === "mining" ? "Searching at height " + int(m.height) + (m.devices.length ? " on " + m.devices.join(", ") : "") + (m.last_event ? ". " + m.last_event + "." : ".")
          : project && !running ? "The public project node does not offer mining. Use Full DNA or a node that provides mining work."
          : ph === "stopped" ? "Not mining. Press Start to mine to this wallet's mining address."
          : ph === "paused" ? "Paused. The mining data is kept; press Resume to continue."
          : m.reason ? m.reason + (m.attempt ? " (attempt " + m.attempt + ")" : "") : m.phase_words + "." }))),
      m.problem ? notice(m.problem.fatal ? "bad" : "warn", m.problem.fatal ? "The miner stopped" : "The miner reported a problem", m.problem.message, h("p", { text: "Next step: " + m.problem.next_step })) : null,
      !m.problem && m.next_step && running ? notice("info", "What happens next", m.next_step) : null]);
    put(mineCtl, [running, ph, s.unlocked, s.chain.stage, project], () => {
      if (!running && project) return [button("Open DNA", { icon: "dna", on: () => go("dna") })];
      const out = [];
      if (!running) out.push(button(ph === "error" ? "Start again" : "Start mining", { kind: "btn-primary btn-lg", icon: "play", id: "mineStart", on: async () => {
        await api("/api/mining/start", { backend: deviceSel.value || "cpu", max_cpu: Number(cpuRange.value) || 50, threads: Number(threadsIn.value) || 0 });
        samples = []; await refreshNow();
      } }));
      else {
        out.push(button("Stop mining", { kind: "btn-lg", icon: "stop", id: "mineStop", on: async () => { await api("/api/mining/stop", {}); await refreshNow(); } }));
        if (ph === "mining") out.push(button("Pause", { icon: "pause", on: async () => { await api("/api/mining/pause", { paused: true }); await refreshNow(); } }));
        if (ph === "paused") out.push(button("Resume", { icon: "play", on: async () => { await api("/api/mining/pause", { paused: false }); await refreshNow(); } }));
      }
      if (s.chain.stage !== "ready" && !running) out.push(h("span", { class: "faint", text: "Your node is not ready yet; the miner would wait for it." }));
      return out;
    });
    put(mEl("mHash"), [ph, m.hashrate_hs], () => (m.hashrate_hs ? [hashrate(m.hashrate_hs)] : ["-"]));
    setText(mEl("mHashNote"), ph === "mining" && !m.hashrate_hs ? "The first measurement arrives a few seconds after the search starts" : ph === "mining" ? "Measured over the last report" : "No hashrate while the miner is not searching");
    setText(mEl("mAcc"), int(m.accepted_shares)); setText(mEl("mAccNote"), m.last_share_at ? "Last accepted " + when(m.last_share_at) : "Counted when your node accepts them");
    setText(mEl("mBad"), int(m.stale_shares) + " / " + int(m.rejected_shares)); setText(mEl("mBadNote"), "Stale shares came too late to be included; rejected ones were refused");
    setText(mEl("mBlocks"), int(m.blocks)); setText(mEl("mBlocksNote"), "Shares that were also blocks");
    if (!cpuTouched) { cpuRange.value = String(s.settings.mining.max_cpu); setText(cpuOut, cpuRange.value + " %"); }
    if (resumeBox.checked !== s.settings.mining.resume) resumeBox.checked = s.settings.mining.resume;
    // The hashrate as the miner reported it, one point per report (live.js keeps them).
    samples = live.history.hashrate.slice(-120).map((p) => p[1]).filter((v) => v > 0);
    spark.style.display = samples.length < 2 ? "none" : "";
    renderGpuCard(m);
    setText(mEl("sparkNote"), samples.length < 2
      ? (ph === "mining" ? "The line is drawn from the second measurement the miner reports; one has arrived so far or none." : "Nothing to draw while the miner is not searching. The line shows the hashrate the miner measures, in this window only.")
      : "Measured by the miner while it searches. Kept in this window only.");
    put(spark, samples.slice(), (pts) => {
      if (pts.length < 2) return [];
      const max = Math.max(...pts) * 1.15, w = 300, hh = 64;
      const xy = pts.map((v, i) => [(i / (pts.length - 1)) * w, hh - (v / max) * (hh - 6) - 2]);
      const line = "M" + xy.map((p) => p[0].toFixed(1) + " " + p[1].toFixed(1)).join("L");
      return [svgEl("path", { class: "a", d: line + "L" + w + " " + hh + "L0 " + hh + "Z" }), svgEl("path", { class: "l", d: line })];
    });
    const w = s.wallet, acct = s.miner_account, ch = s.chain;
    const mi = w ? w.mining : null;
    setText(mEl("mineRule"), "A share is not money yet. Shares must be included within " + (mi ? mi.share_window : "a fixed number of") + " blocks; rewards are proportional when miners follow the reference software. After that a share goes through these stages, each a rule of consensus that anyone can check.");
    put(mineStages, [acct, mi ? [mi.immature, mi.spendable, mi.payouts, mi.maturity, mi.payout_interval] : null, ch.height], () => {
      const unpaid = acct ? acct.unpaid : null, due = acct && acct.next_payout_height ? acct.next_payout_height : null;
      const queued = unpaid > 0 && due !== null && ch.height !== null && ch.height + 1 >= due;
      const item = (n, has, title, text, value) => h("div", { class: "stage-item" + (has ? " has" : "") }, h("span", { class: "stage-n", text: String(n) }), h("div", null, h("b", { text: title }), h("p", { text })), h("span", { class: "stage-v", text: value }));
      return [
        item(1, unpaid > 0, "Unpaid credits", "What your accepted shares have earned and consensus has not paid out yet. Kept on the chain per mining address, not by anyone's server.", unpaid === null ? "-" : qbq(unpaid) + " QBQ"),
        item(2, unpaid > 0 && !queued, "Eligible at height", "Credits are paid as one output " + (mi ? mi.payout_interval : "a fixed number of") + " blocks after the first credit of a round.", due === null ? "-" : int(due)),
        item(3, queued, "Queued", "Due and waiting for a block. A block pays at most 64 miners; when more are due, the longest-waiting go first.", queued ? qbq(unpaid) + " QBQ" : "nothing"),
        item(4, mi && mi.immature_total > 0, "Immature", mi && mi.immature.length ? "Paid out, in a block, but not spendable yet. Next: " + qbq(mi.immature[0].value) + " QBQ can be spent from height " + int(mi.immature[0].spendable_at) + "." : "A payout can be spent " + (mi ? mi.maturity : "some") + " blocks after its block.", mi ? qbq(mi.immature_total) + " QBQ" : "-"),
        item(5, mi && mi.spendable > 0, "Spendable", "Mature payouts not spent yet. They are part of the available balance. Payouts so far: " + (mi ? mi.payouts : 0) + ".", mi ? qbq(mi.spendable) + " QBQ" : "-")];
    });
    put(mineCalc, [m.hashrate_hs, ch.hashrate, ch.height, ch.subsidy, s.app.devnet], () => {
      if (!m.hashrate_hs) return [empty("mining", "Start mining to measure your hashrate", "The calculator uses the hashrate your own miner measures and the live figures of the network. It shows nothing it would have to guess.")];
      const e = estimate({ hashrate: m.hashrate_hs, networkHashrate: ch.hashrate || 0, includesOwn: true, height: (ch.height || 0) + 1, subsidy: ch.subsidy });
      if (!e.valid) return [notice("info", "The network's hashrate is not known yet", "Your node estimates it from recent blocks. With too few blocks there is nothing to compute an expectation from.")];
      const line = (name, p) => h("tr", null, h("td", { text: name }), h("td", { class: "num", text: qbq(p.expected) }), h("td", { class: "num", text: qbq(p.low) + " to " + qbq(p.high) }), h("td", { class: "num", text: p.shares.toFixed(p.shares < 10 ? 1 : 0) }));
      return [
        h("div", { class: "rows" }, row("Your hashrate (measured)", hashrate(m.hashrate_hs)), row("Network hashrate (your node's estimate)", hashrate(ch.hashrate)), row("Your share of the network", (e.share * 100).toFixed(e.share < 0.01 ? 4 : 2) + " %"), row("Reward per block", qbq(e.rewardPerBlock) + " QBQ")),
        h("div", { class: "table-wrap" }, h("table", null, h("thead", null, h("tr", null, h("th", { text: "Period" }), h("th", { class: "num", text: "Expected QBQ" }), h("th", { class: "num", text: "9 times in 10" }), h("th", { class: "num", text: "Shares" }))),
          h("tbody", null, line("Day", e.periods.day), line("Week", e.periods.week), line("Month", e.periods.month)))),
        h("p", { class: "faint", text: "A statistical expectation at today's difficulty and reward, not a promise: your hashrate, the network's hashrate and fees all change. The same calculator as on qubiqoin.com." + (s.app.devnet ? " On Devnet these are test coins without value, and one computer is the whole network." : "") }),
        h("p", { class: "faint", text: "Amounts are in QBQ only; no value in another currency is shown." })];
    });
  };

  // ================================================================ DNA

  const dnaMode = h("div", { class: "choice", id: "dnaMode" });
  const lightIn = h("input", { type: "text", id: "lightIn", autocomplete: "off", spellcheck: "false" });
  const projectNode = button("Use project node", { small: true, id: "projectNode", on: () => {
    lightIn.value = S().settings.suggested_light_node;
    lightIn.focus();
  } });
  const dnaStatus = h("div", { class: "rows", id: "dnaStatus" });
  const dnaConn = h("div", { id: "dnaConn" });
  const dnaHealth = h("div", { id: "dnaHealth" });
  const dnaMap = h("div", { id: "dnaMap" });
  const dnaPeers = h("div", { id: "dnaPeers" });
  const dnaManual = h("div", { id: "dnaManual" });
  const dnaSeeds = h("div", { id: "dnaSeeds" });
  const peerIn = h("input", { type: "text", id: "peerIn", autocomplete: "off", spellcheck: "false", placeholder: "host:port" });
  const inboundBox = h("input", { type: "checkbox", id: "inboundBox" });
  const upnpBox = h("input", { type: "checkbox", id: "upnpBox" });
  const mapSeg = h("div", { class: "seg", role: "group", "aria-label": "Map view" });
  let details = null, detailsAt = 0, mapMode = "map";
  async function setMode(mode) {
    const s = S();
    if (s.settings.dna_mode === mode) return;
    const light = mode === "light";
    const node = light ? lightIn.value.trim() : "";
    if (light && !node) { toast("Enter the address of a node for Light DNA first.", true); lightIn.focus(); return; }
    const okd = await confirmModal({ title: light ? "Switch to Light DNA?" : "Switch to Full DNA?", ok: light ? "Use Light DNA" : "Use Full DNA",
      text: light
        ? "Your local node will stop. Downloaded blocks stay on disk. The wallet will verify headers and proofs using " + node + ". The node can see requests and withhold data. The project node does not offer mining."
        : "The wallet starts its own node and downloads and verifies every block. Your existing wallet and history stay in place." + (s.settings.allow_inbound ? " This node will accept incoming peer connections." : "") + (s.settings.upnp ? " It will ask your router to open the peer port." : "") });
    if (!okd) return;
    await api("/api/dna/mode", { mode, node });
    toast(light ? "Light DNA is on." : "Full DNA is starting.");
    details = null; detailsAt = 0;
    await refreshNow();
  }
  async function saveInbound() { try { await api("/api/dna/inbound", { allow_inbound: inboundBox.checked, upnp: upnpBox.checked && inboundBox.checked }); toast("Saved. Your DNA starts again with the new setting."); await refreshNow(); } catch (e) { fail(e); } }
  inboundBox.addEventListener("change", saveInbound);
  upnpBox.addEventListener("change", saveInbound);
  function renderMapSeg() { mapSeg.replaceChildren(...[["map", "Map"], ["table", "Table"]].map(([k, t]) => h("button", { type: "button", "aria-pressed": mapMode === k ? "true" : "false", text: t, on: { click: () => { mapMode = k; renderMapSeg(); dnaMap._memo = null; dna.update(S()); } } }))); }
  renderMapSeg();
  /* The DNA Map draws counts, never DNAs: how many of the DNAs this node observes are in each
     country, each count at the centre of its country in whole degrees (docs/spec/api.md,
     section 8). Its DNA finds the country in a table on this computer and asks nobody. The
     drawing is the overview's (ui/netmap.js): lines to the countries of the DNA's own
     connections, pulses on real blocks and transactions. */
  const dnaNmap = neuralMap({});
  live.onEvent((ev) => { if (!dna.root.hidden && mapMode === "map") dnaNmap.pulse(ev); });
  c.onState(() => { live.want("dna-map", !dna.root.hidden ? 6000 : null); });
  const dna = view("dna",
    h("div", { class: "card lift" }, h("h3", null, icon("dna"), "How this wallet verifies"), dnaMode,
      h("div", { class: "field", id: "lightField" }, h("label", { for: "lightIn", text: "Node for Light DNA" }),
        h("div", { class: "field-row" }, lightIn, button("Save node", { id: "saveLightNode", on: async () => {
          const node = lightIn.value.trim();
          if (!node) { lightIn.focus(); throw new Error("Enter a node address first."); }
          await api("/api/dna/mode", { mode: S().settings.dna_mode, node });
          details = null;
          detailsAt = 0;
          toast("Light DNA node saved.");
          await refreshNow();
        } })),
        h("div", { class: "cluster" }, projectNode),
        h("div", { class: "field-hint", id: "lightHint" })),
      dnaConn),
    h("div", { class: "grid-2" },
      h("div", { class: "card" }, h("h3", null, icon("overview"), "Status"), dnaStatus),
      h("div", { class: "card" }, h("h3", null, icon("security"), "Network health, as this node sees it"), dnaHealth)),
    h("div", { class: "card" }, h("div", { class: "card-head" }, h("h3", null, icon("globe"), "DNA Map"), mapSeg), dnaMap),
    h("div", { class: "grid-2" },
      h("div", { class: "card" }, h("h3", null, icon("dna"), "Connected DNA"), dnaPeers),
      h("div", { class: "card" }, h("h3", null, icon("settings"), "Connections"),
        dnaSeeds,
        h("label", { class: "switch" }, inboundBox, h("span", null, h("b", { text: "Let other DNAs connect to mine" }), h("small", { id: "inboundNote", text: "" }))),
        h("label", { class: "switch" }, upnpBox, h("span", null, h("b", { text: "Ask my router to open the port (UPnP or NAT-PMP)" }), h("small", { text: "Off until you allow it: until then your router is never asked. Home routers turn incoming connections away; with this, your DNA asks the router to let them through on its one port. Only used together with the switch above." }))),
        h("div", { class: "field" }, h("label", { for: "peerIn", text: "Add a peer by hand" }),
          h("div", { class: "field-row" }, peerIn, button("Add", { on: async () => { await api("/api/dna/peer", { peer: peerIn.value.trim() }); peerIn.value = ""; toast("Added. Your DNA starts again to connect to it."); await refreshNow(); } })),
          h("div", { class: "field-hint", text: "Enter a peer address as host:port. Peer settings apply to Full DNA only." })),
        dnaManual)));
  const dEl = (id) => dna.root.querySelector("#" + id);
  dna.shown = () => { detailsAt = 0; };
  dna.update = (s) => {
    const ch = s.chain, st = s.settings, full = st.dna_mode === "full";
    put(dnaMode, [st.dna_mode, ch.low_disk], () => [
      h("button", { class: "choice-btn", type: "button", id: "modeFull", "aria-pressed": full ? "true" : "false", on: { click: () => setMode("full").catch(fail) } },
        h("b", null, icon("dna"), "Full DNA"), h("span", { class: "tag", text: "Default" }),
        h("span", { text: "The wallet runs its own node. It downloads the whole chain and checks every block, transaction and signature itself. Nobody is trusted, and your node helps others stay in sync. Needs disk space for the chain." })),
      h("button", { class: "choice-btn", type: "button", id: "modeLight", "aria-pressed": full ? "false" : "true", on: { click: () => setMode("light").catch(fail) } },
        h("b", null, icon("globe"), "Light DNA"), ch.low_disk ? h("span", { class: "tag accent", text: "Suggested: disk is low" }) : null,
        h("span", { text: "The wallet checks headers and proofs locally and downloads selected blocks from your chosen node. Uses less storage. The node can see requests and delay or withhold data." }))]);
    const configuredNode = st.light_nodes[0] || st.suggested_light_node || "";
    if (document.activeElement !== lightIn && lightIn.dataset.configured !== configuredNode) {
      lightIn.value = configuredNode;
      lightIn.dataset.configured = configuredNode;
    }
    projectNode.parentNode.hidden = !st.suggested_light_node;
    setText(dEl("lightHint"), "Use a trusted node API such as " + st.light_node_example + ". " + (full ? "Select Light DNA above to switch modes." : "Save to reconnect to this node."));
    dnaSeeds.hidden = !st.seed_peers?.length;
    if (!dnaSeeds.hidden) put(dnaSeeds, [full, st.seed_peers], () => [
      h("p", { class: "muted", text: full ? "Full DNA automatically finds peers through the network seed. If you have trouble connecting, check that outbound connections to this address are allowed." : "Your Light node handles peer discovery. These settings apply when you use Full DNA." }),
      st.seed_peers.map(peer => h("div", { class: "cluster" }, h("span", { class: "addr", text: peer }),
        full ? button("Use seed address", { small: true, on: () => { peerIn.value = peer; peerIn.focus(); } }) : null))
    ]);
    /* Two different facts, shown apart: what is verified, and how the node is connected. */
    const few = full && s.app.launched && !s.app.devnet && ch.dna.phase === "running" && ch.dna.net_state === "Degraded";
    put(dnaConn, [ch.connection, ch.verification.title, ch.verification.level, few, st.allow_inbound, st.upnp, ch.dna.portmap, ch.dna.listen_port], () => {
      const lv = ch.verification.level, tone = ch.connection.tone;
      const word = ch.connection.word || { ok: "Connected", info: "Connecting", warn: "Few connections", bad: "Not running" }[tone] || "Connecting";
      const pm = ch.dna.portmap;
      let help = "";
      if (!st.allow_inbound) help = "You can help the network grow: turn on \u201cLet other DNAs connect to mine\u201d under Connections, and, if you like, \u201cAsk my router to open the port\u201d.";
      else if (!st.upnp) help = "You can help the network grow: under Connections, let your DNA ask your router to open port " + (ch.dna.listen_port || "") + " (UPnP or NAT-PMP). It stays off until you allow it, and only that one port is asked for.";
      else if (pm && pm.mapped) help = "Your router opened the port (" + pm.method + "). Other DNAs find yours over the coming hours.";
      else if (pm && pm.note) help = "Your DNA asked your router to open the port, without success: " + pm.note + ".";
      const showSetting = button("Show the setting", { small: true, on: () => { const box = st.allow_inbound ? upnpBox : inboundBox; box.closest(".card").scrollIntoView({ behavior: "smooth", block: "center" }); box.focus({ preventScroll: true }); } });
      return [h("div", { class: "stack-sm" },
        notice(lv === "full" || lv === "light" ? "ok" : lv === "none" ? "warn" : "info", ch.verification.title, ""),
        h("div", { class: "cluster" }, pill(tone, word), h("span", { class: "muted", text: ch.connection.text })),
        few ? notice("info", "Finding more peers",
          "Your DNA is still looking for outgoing connections. Check the seed address under Connections or add a known peer." + (help ? " " + help : ""),
          !st.allow_inbound || !st.upnp ? h("div", { class: "cluster" }, showSetting) : null) : null)];
    });
    const d = ch.dna;
    /* The node's best_peer_height is what peers said when they connected, raised only when a
       peer sends this node a block. A block this DNA had first (mined here, or from another
       peer) does not raise it, so it can stay below the verified height: labelled as what it is. */
    const anyPeer = (d.outbound ?? 0) + (d.inbound ?? 0) > 0, peerBehind = anyPeer && ch.height !== null && ch.best_peer_height < ch.height;
    const listenWords = d.listening === null ? "-" : !d.listening ? "No"
      : d.inbound > 0 ? "Yes, port " + d.listen_port + ": " + d.inbound + " connected"
      : d.portmap && d.portmap.mapped ? "Port " + d.listen_port + ", opened on your router; none yet"
      : s.app.devnet ? "Port " + d.listen_port + ", this computer only"
      : "Port " + d.listen_port + "; none yet, a router usually blocks them";
    put(dnaStatus, [ch.mode, ch.height, ch.best_peer_height, d, ch.storage_bytes, ch.free_disk, ch.node_label, ch.stage_text, ch.node_version, s.app.devnet], () => [
      row("Mode", full ? "Full DNA (own node)" : "Light DNA", true),
      row("State", ch.stage_text, true),
      row("Verified height", ch.height === null ? "-" : int(ch.height)),
      full ? row("Best height heard from peers", anyPeer ? int(ch.best_peer_height) + (peerBehind ? " (yours is newer)" : "") : "no peer connected") : row("Reads from", ch.node_label || "-", true),
      full ? row("Connected DNA", (d.outbound ?? 0) + " outgoing, " + (d.inbound ?? 0) + " incoming") : null,
      full ? row("Accepts incoming connections", listenWords, true) : null,
      full ? row("Storage used by the chain", bytes(ch.storage_bytes)) : null,
      row("Free disk space", bytes(ch.free_disk)),
      full && d.uptime_secs !== null ? row("Running for", duration(d.uptime_secs), true) : null,
      ch.node_version ? row("Node software", ch.node_version, true) : null,
      full && peerBehind ? h("p", { class: "faint row-note", text: "A peer's height is what it said when it connected, updated when it sends your DNA a block. Blocks your DNA had first, from another peer or mined here, do not count, so this can be below your verified height." }) : null]);
    setText(dEl("inboundNote"), s.app.devnet ? "On Devnet the DNA always listens on this computer only." : "Your DNA shares blocks and transactions, which are public. It never shares anything of your wallet.");
    if (document.activeElement !== inboundBox) inboundBox.checked = st.allow_inbound;
    if (document.activeElement !== upnpBox) upnpBox.checked = st.upnp;
    upnpBox.disabled = !st.allow_inbound;
    put(dnaManual, st.manual_peers, (peers) => peers.length ? [h("div", { class: "rows" }, peers.map((p) => h("div", { class: "row" }, h("span", { class: "addr", text: p }), h("button", { class: "linkbtn", type: "button", text: "Remove", on: { click: async () => { try { await api("/api/dna/peer", { peer: p, remove: true }); await refreshNow(); } catch (e) { fail(e); } } } }))))] : [h("p", { class: "faint", text: "No peer was added by hand." })]);
    // Health, peers and the map are asked for while this tab is open.
    if (!dna.root.hidden && Date.now() - detailsAt > 6000) {
      detailsAt = Date.now();
      api("/api/dna/details").then((x) => { details = x; dna.update(S()); }).catch(() => { details = { available: false, why: "The wallet's server did not answer." }; });
    }
    put(dnaHealth, details, (x) => {
      if (!x) return [h("span", { class: "skel" }, "loading")];
      if (!x.available || !x.health) return [empty("dna", "Not available now", x.why || "The node did not answer.")];
      const hl = x.health, ppm = (v) => (v === null ? "-" : (v / 10000).toFixed(1) + " %");
      return [h("div", { class: "cluster" }, pill(hl.status === "ok" ? "ok" : hl.status === "warning" ? "bad" : "warn", { ok: "Healthy", degraded: "Degraded", warning: "Warning" }[hl.status] || hl.status), h("span", { class: "faint", text: "Indicators with published thresholds; there is no score." })),
        hl.reasons.length ? h("ul", { class: "practices" }, hl.reasons.map((r) => h("li", { text: r }))) : null,
        h("div", { class: "rows" }, row("Network hashrate", hashrate(hl.hashrate)), row("Average block time", hl.block_time_avg ? hl.block_time_avg.toFixed(1) + " s (normal: " + hl.thresholds.block_time_min + " to " + hl.thresholds.block_time_max + " s)" : "-"),
          row("Largest miner's share of recent work", ppm(hl.top1_share_ppm)), row("Three largest together", ppm(hl.top3_share_ppm)),
          row("Reorganisations in 24 h", int(hl.reorgs_24h.count) + (hl.reorgs_24h.count ? " (deepest " + hl.reorgs_24h.max_depth + ")" : "")), row("DNA observed", int(hl.nodes_observed)))];
    });
    put(dnaPeers, details ? details.peers : null, (peers) => {
      if (peers === null) return [h("span", { class: "skel" }, "loading")];
      if (!peers || !peers.length) return [empty("dna", "No DNA connected", s.app.devnet ? "Devnet is a private chain on this computer. Add a peer by hand to connect two test DNAs." : "Your DNA is looking for peers.")];
      return [h("div", { class: "table-wrap" }, h("table", null, h("thead", null, h("tr", null, h("th", { text: "Direction" }), h("th", { text: "Software" }), h("th", { class: "num", text: "Height when it connected" }), h("th", { class: "num", text: "Connected" }))),
        h("tbody", null, peers.map((p) => h("tr", null, h("td", { text: p.direction === "inbound" ? "Incoming" : "Outgoing" }), h("td", null, h("span", { class: "addr", text: p.user_agent || "unknown" })), h("td", { class: "num", text: int(p.height) }), h("td", { class: "num", text: p.connected_for ? "about " + duration(p.connected_for) : "under an hour" })))))),
        h("p", { class: "faint", text: "No address of a peer is shown or kept here." })];
    });
    put(dnaMap, [details ? details.netmap : null, mapMode], () => {
      const nm = details ? details.netmap : null;
      if (!details) return [h("span", { class: "skel" }, "loading")];
      if (!nm) return [empty("globe", "The map is not available now", details.why || "")];
      const geo = nm.geography === "country", counts = geo ? nm.countries : [];
      const placed = counts.filter((k) => k.lat !== null && k.lon !== null);
      const total = nm.nodes_total ?? nm.nodes.length, counted = counts.reduce((a, k) => a + k.nodes, 0);
      // The credit the licence of the country table asks for, wherever its data is shown.
      const credit = geo && nm.geography_attribution ? h("p", { class: "faint map-credit", text: "Countries: " + nm.geography_attribution }) : null;
      if (mapMode === "table") {
        return [
          geo ? h("div", { class: "table-wrap" }, h("table", null, h("thead", null, h("tr", null, h("th", { text: "Country" }), h("th", { text: "On the map" }), h("th", { class: "num", text: "DNA counted" }))),
            h("tbody", null, counts.length ? counts.map((k) => h("tr", null, h("td", { text: countryName(k.country) + " (" + k.country + ")" }), h("td", { text: k.lat !== null && k.lon !== null ? "at the centre of the country" : "not drawn: no centre known" }), h("td", { class: "num", text: int(k.nodes) })))
              : h("tr", null, h("td", { colspan: "3", text: "No observed DNA has a known country yet." }))))) : null,
          geo ? h("p", { class: "faint", text: int(Math.min(counted, total)) + " of " + int(total) + " observed DNA have a known country; the others are not counted. No count is tied to a DNA below." }) : null,
          nm.nodes.length ? h("div", { class: "table-wrap" }, h("table", null, h("thead", null, h("tr", null, h("th", { text: "Node" }), h("th", { text: "Kind" }), h("th", { text: "Software" }), h("th", { text: "State" }), h("th", { text: "Last seen" }))),
            h("tbody", null, nm.nodes.map((n) => h("tr", null, h("td", null, h("span", { class: "addr", text: n.id || "-" })), h("td", { text: n.kind || "-" }), h("td", null, h("span", { class: "addr", text: n.version || "-" })), h("td", { text: n.state || "-" }), h("td", { text: when(n.last_seen) }))))))
            : empty("globe", "No DNA observed yet", ""),
          h("p", { class: "faint", text: (nm.observer || "") + " No DNA is listed with a country or a position." }),
          credit];
      }
      const why = !total ? ["No DNA observed yet", "This is what your own node observes from its connections, not a census. A node on a private Devnet observes nobody."]
        : geo ? ["No count can be placed", "Your DNA knows the country of none of the " + int(total) + " DNA it observes; an address on this computer or in a private network has none. Every one is listed in the table."]
        : ["No countries", "Your DNA runs without the country table that comes with the installed wallet, so nothing is placed on the map. " + (total === 1 ? "The DNA it observes is" : "The " + int(total) + " DNA it observes are") + " listed in the table."];
      dnaNmap.update(nm);
      const lines = geo ? linesCaption(nm, s.chain.mode === "light") : "";
      return [h("div", { class: "map-box nmap-box" }, dnaNmap.root,
        placed.length ? null : h("div", { class: "map-note" }, h("div", null, h("b", { text: why[0] }), h("span", { text: why[1] })))),
        lines && placed.length ? h("p", { class: "map-lines", text: lines }) : null,
        h("p", { class: "faint", text: (nm.observer || "") + (geo ? " Each mark counts the DNAs of one country and sits at the centre of that country, never at a DNA. Your DNA looks the countries up in a table on this computer and sends no address anywhere." : " No DNA is given a position, and addresses are never shown.") }),
        credit];
    });
  };

  // ================================================================ Settings

  const themeSeg = h("div", { class: "seg", role: "group", "aria-label": "Theme" });
  const fxSeg = h("div", { class: "seg", role: "group", "aria-label": "Effects" });
  const lockSel = h("select", { id: "lockSel" });
  const autoUpd = h("input", { type: "checkbox", id: "autoUpd" });
  const updSel = h("select", { id: "updSel" });
  const resume2 = h("input", { type: "checkbox", id: "resume2" });
  const setUpd = h("div", { id: "setUpd" });
  const setNet = h("div", { id: "setNet" });
  const setDna = h("div", { id: "setDna" });
  function renderThemeSeg() {
    const cur = document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light";
    themeSeg.replaceChildren(...[["light", "Light"], ["dark", "Dark"]].map(([k, t]) => h("button", { type: "button", id: "theme-" + k, "aria-pressed": cur === k ? "true" : "false", text: t, on: { click: () => { window.qbqSetTheme(k); renderThemeSeg(); } } })));
    const fx = document.documentElement.getAttribute("data-fx") === "low" ? "low" : "high";
    fxSeg.replaceChildren(...[["high", "Full effects"], ["low", "Reduced motion and effects"]].map(([k, t]) => h("button", { type: "button", id: "fx-" + k, "aria-pressed": fx === k ? "true" : "false", text: t, on: { click: () => { try { localStorage.setItem("qbq-fx", k); } catch (e) { /* this window only */ } document.documentElement.setAttribute("data-fx", k); renderThemeSeg(); c.placeCoin(); } } })));
  }
  window.addEventListener("qbq-theme", renderThemeSeg);
  renderThemeSeg();
  lockSel.addEventListener("change", async () => {
    const m = Number(lockSel.value), st = c.state().settings;
    if (m === 0 && !(await c.confirmModal({ title: "Never lock automatically?", danger: true, ok: "Never lock",
      text: "While a wallet is unlocked, anyone at this computer can send its coins: no password is asked before a payment. With this choice an unlocked wallet stays unlocked until you lock it or quit the wallet, also when you walk away." }))) {
      lockSel.value = String(st.auto_lock_minutes);
      return;
    }
    try {
      const r = await api("/api/settings", { auto_lock_minutes: m });
      await refreshNow();
      toast(m === 0 ? "Automatic lock is off. Lock your wallets by hand when you leave the computer." : "Every wallet now locks after " + r.auto_lock_label.toLowerCase() + " without input.");
    } catch (e) { fail(e); }
  });
  autoUpd.addEventListener("change", async () => { try { await api("/api/settings", { auto_update: autoUpd.checked }); await refreshNow(); } catch (e) { fail(e); } });
  updSel.addEventListener("change", async () => { try { await api("/api/settings", { update_check_minutes: Number(updSel.value) }); await refreshNow(); } catch (e) { fail(e); } });
  const checkLabel = (m) => m === 0 ? "Never by itself" : m === 15 ? "Every 15 minutes (default)" : m < 60 ? "Every " + m + " minutes" : m === 60 ? "Every hour" : m === 1440 ? "Once a day" : "Every " + (m / 60) + " hours";
  resume2.addEventListener("change", async () => { try { await api("/api/settings", { resume_mining: resume2.checked }); await refreshNow(); } catch (e) { fail(e); } });
  const soundSwitch = h("input", {type:"checkbox",id:"soundSwitch",on:{change:async()=>{
    try { await api("/api/settings",{sounds:soundSwitch.checked}); c.sounds(soundSwitch.checked); c.tone("open"); await refreshNow(); } catch(e){ fail(e); }
  }}});
  const settings = view("settings",
    h("div", { class: "grid-2" },
      card("Appearance", "theme",
        h("label",{class:"switch"},soundSwitch,h("span",null,h("b",null,"Wallet sounds"),h("small",null,"Opening, clicks, navigation, successful sends and locking."))),
        h("div", { class: "field" }, h("span", { class: "field-label", text: "Theme" }), themeSeg, h("div", { class: "field-hint", text: "Dark is the default. You can switch at any time." })),
        h("div", { class: "field" }, h("span", { class: "field-label", text: "Effects" }), fxSeg, h("div", { class: "field-hint", text: "Reduced turns off blur, the moving background and every animation, including the turning 3D coin, which is then a still picture. The system's reduced-motion setting does the same." }))),
      card("Locking", "lock",
        h("div", { class: "field" }, h("label", { for: "lockSel", text: "Lock a wallet after" }), lockSel, h("div", { class: "field-hint", text: "Every unlocked wallet counts on its own: the active one from your last click or key press in this window, another one from when you last switched away from it. Locking removes its keys from memory; mining continues." })),
        h("div", { id: "lockNever" }),
        h("div", { class: "cluster" }, button("Lock now", { icon: "lock", on: c.lockNow })))),
    card("Wallets on this computer", "wallet", c.walletsCard),
    h("div", { class: "grid-2" },
      card("Your DNA", "dna", setDna),
      card("Mining", "mining",
        h("label", { class: "switch" }, resume2, h("span", null, h("b", { text: "Resume mining after a restart" }), h("small", { text: "Off by default. Mining never starts by itself otherwise." }))),
        h("div", { class: "cluster" }, button("Open Mining", { on: () => go("mining") })))),
    h("div", { class: "grid-2" },
      card("Updates", "refresh",
        h("label", { class: "switch" }, autoUpd, h("span", null, h("b", { text: "Automatic updates" }), h("small", { id: "autoUpdNote", text: "" }))),
        h("div", { class: "field" }, h("label", { for: "updSel", text: "Look for updates" }), updSel, h("div", { class: "field-hint", text: "Plus up to 5 minutes at random. Looking costs a few hundred bytes when nothing changed. Turned off, the wallet warns after 7 days without current release information." })),
        setUpd),
      card("Network and data (Advanced)", "settings", setNet)),
    card("About and licences", "about", h("p", { class: "muted", text: "Version, the project this software is derived from, and the licences of the code and fonts." }), h("div", { class: "cluster" }, button("Open About", { on: () => go("about") }))));
  settings.update = (s) => {
    soundSwitch.checked = s.settings.sounds;
    const st = s.settings, scr = s.update.screen;
    put(lockSel, st.auto_lock_options, (list) => list.map((o) => h("option", { value: String(o.minutes), text: o.minutes === 0 ? "Never (not recommended)" : o.label })));
    if (document.activeElement !== lockSel) lockSel.value = String(st.auto_lock_minutes);
    put(settings.root.querySelector("#lockNever"), st.auto_lock_never, (never) => never ? notice("warn", "Automatic lock is off", "An unlocked wallet stays unlocked until you lock it or quit. Anyone at this computer can spend from it meanwhile.") : []);
    if (document.activeElement !== autoUpd) autoUpd.checked = scr.policy_has_effect && st.auto_update;
    autoUpd.disabled = !scr.policy_has_effect;
    put(updSel, st.update_check_choices, (list) => list.map((m) => h("option", { value: String(m), text: checkLabel(m) })));
    if (document.activeElement !== updSel) updSel.value = String(st.update_check_minutes);
    updSel.disabled = !scr.policy_has_effect;
    setText(settings.root.querySelector("#autoUpdNote"), scr.policy_has_effect ? "On by default: the wallet downloads and verifies a newer release by itself and installs it at a safe moment, never while a transaction is being signed, a payment is being prepared or the wallet is busy; it says \"Updating to\" first and restarts into the new version. When off, it shows every newer or mandatory release with a button to install it, and downloads nothing until you press it." : "Has no effect in this build: it cannot verify a release (see below).");
    if (document.activeElement !== resume2) resume2.checked = st.mining.resume;
    put(setUpd, scr, () => [notice(scr.tone === "ok" ? "ok" : scr.tone === "bad" ? "bad" : scr.tone === "warn" ? "warn" : "info", scr.title, scr.text),
      h("div", { class: "cluster" },
        /* Present only when the server says pressing it would do something: a release whose
           signature was verified, in a wallet that can install it. The server verifies the
           file again immediately before it starts the installer, and refuses otherwise. */
        scr.install ? button(scr.install, { kind: "btn-primary", icon: "download", id: "installBtn", on: async () => {
          if (!(await confirmModal({ title: scr.install + "?", text: "The wallet checks the downloaded file against the signed release once more, stops the miner and your DNA in order, starts the installer and closes. The installer starts the new wallet when it is done; mining resumes there if it was running.", ok: scr.install }))) return;
          openModal({ title: "Installing", locked: true, body: h("p", { class: "muted", text: "Downloading if needed, verifying and starting the installer. If anything does not match the signed release, nothing is started and this wallet keeps running." }) });
          try { await api("/api/update/install", {}); } catch (e) { closeModal(); fail(e); await refreshNow(); }
        } }) : null,
        scr.can_check ? button("Check now", { on: async () => { await api("/api/update/check", {}); await refreshNow(); } }) : null,
        scr.release_page ? button("Open the release page", { icon: "external", on: () => openLink("release") }) : null)]);
    put(setDna, [st.dna_mode, st.allow_inbound, st.upnp, st.manual_peers.length], () => [h("div", { class: "rows" },
      row("Mode", st.dna_mode === "full" ? "Full DNA (default)" : "Light DNA", true),
      row("Other DNAs may connect", st.allow_inbound ? "Yes" : "No", true),
      row("Router port mapping (UPnP or NAT-PMP)", st.upnp ? "Allowed" : "Off", true),
      row("Peers added by hand", String(st.manual_peers.length), true)),
      h("div", { class: "cluster" }, button("Open the DNA tab to change these", { on: () => go("dna") }))]);
    put(setNet, [s.app.network, s.app.data_dir], () => [h("div", { class: "rows" }, row("Network", s.app.devnet ? "Devnet (private test chain on this computer)" : s.app.network_name, true), row("Data directory", s.app.data_dir, true)),
      h("p", { class: "muted", text: s.app.devnet ? "Devnet coins have no value. Use the signed stable wallet for real funds. Test swap tickets require Devnet and Bitcoin regtest." : "Devnet is a private test chain for trying the wallet. Its coins have no value." }),
      h("div", { class: "cluster" }, s.app.devnet ? button("Switch to Mainnet", { on: () => c.switchNetwork("mainnet") }) : button("Switch to Devnet", { on: () => c.switchNetwork("devnet") }))]);
  };

  // ================================================================ Security

  const secBody = h("div", { class: "stack", id: "secBody" });
  const security = view("security", secBody);
  function changePassword() {
    const cur = h("input", { type: "password", autocomplete: "current-password" });
    const nw = h("input", { type: "password", autocomplete: "new-password" });
    const nw2 = h("input", { type: "password", autocomplete: "new-password" });
    const hint = h("div", { class: "field-hint" });
    nw.addEventListener("input", async () => { try { const r = await api("/api/password/strength", { password: nw.value }); setText(hint, r.ok ? "Strong enough: about " + Math.round(r.bits) + " bits." : r.hint); } catch (e) { /* advice only */ } });
    openModal({ title: "Change the wallet password", body: [h("p", { class: "muted", text: "The wallet file is encrypted again with the new password. The recovery phrase stays the same." }), field("Current password", cur), h("div", { class: "field" }, h("label", { for: "npw", text: "New password" }), Object.assign(nw, { id: "npw" }), hint), field("New password again", nw2)],
      actions: [button("Cancel", { on: () => closeModal() }), button("Change password", { kind: "btn-primary", on: async () => {
        if (nw.value !== nw2.value) throw new Error("The two new passwords are not the same.");
        await api("/api/security/password", { current: cur.value, new: nw.value });
        closeModal(); toast("The password was changed.");
      } })] });
  }
  async function reveal() {
    const r = await c.revealFlow("Show the recovery phrase");
    if (!r) return;
    let left = r.seconds;
    const count = h("span", { class: "countdown", text: left + " s" });
    const t = setInterval(() => { left -= 1; setText(count, left + " s"); if (left <= 0) closeModal(); }, 1000);
    openModal({ title: "Recovery phrase", wide: true, onClose: () => clearInterval(t),
      body: [h("div", { class: "card-head" }, h("span", { class: "muted" }, "Hidden again in ", count), r.fixture ? h("span", { class: "sample-mark", text: "Sample words, not a real phrase" }) : null),
        notice("warn", "Anyone who sees these words can take the coins", "Screen recording, screen sharing, remote support tools and cameras all count. The wallet cannot detect them: check for yourself before you look."),
        c.wordsGrid(r.tokens), c.practices()],
      actions: [button("Hide now", { kind: "btn-primary", on: () => closeModal() })] });
  }
  security.update = (s) => {
    if (!need(s)) return;
    const w = s.wallet, ch = s.chain, scr = s.update.screen, st = s.settings;
    put(secBody, [w.backup_confirmed, w.warnings, ch.verification, st.auto_lock_minutes, scr, st.dna_mode, s.app.version, w.name], () => {
      const item = (ic, title, tone, word, text, ...acts) => h("div", { class: "card" }, h("div", { class: "card-head" }, h("h3", null, icon(ic), title), pill(tone, word)), h("p", { class: "muted", text }), acts.length ? h("div", { class: "cluster" }, acts) : null);
      const weak = w.warnings.includes("weak_file_protection");
      return [
        item("security", "Signature profile", "info", s.app.signature_profile, "Every spend from this wallet carries two independent post-quantum signatures: ML-DSA-87 (a lattice scheme) and SLH-DSA-SHAKE-256s (a hash-based scheme). A transaction is valid only if both verify, so a break of one family alone does not let anyone spend your coins. The price is size and time: about 37 kB and about two seconds per input."),
        item("key", "Recovery phrase backup", w.backup_confirmed ? "ok" : "warn", w.backup_confirmed ? "Confirmed" : "Not confirmed", w.backup_confirmed ? "You typed back words of the phrase when asked, or restored this wallet from it. Keep the paper copy safe: it is the only way to recover the wallet." : "Nobody has checked that your paper copy is right. Until then, a lost or broken computer may mean lost coins.",
          w.backup_confirmed ? null : button("Confirm the backup now", { kind: "btn-primary", on: c.startBackupCheck }), button("Show the recovery phrase", { icon: "eye", id: "revealBtn", on: reveal })),
        item("lock", "Wallet file encryption", weak ? "bad" : "ok", weak ? "Weak" : "Encrypted", weak ? "The wallet file is protected with test-strength password hashing. Change the password to encrypt it again with the strong setting." : "The wallet file is encrypted with XChaCha20-Poly1305 under a key derived from your password with Argon2id (256 MiB of memory). Without the password the file cannot be read; a weak password can still be guessed offline, so length matters.",
          button("Change password", { id: "changePwBtn", on: changePassword })),
        item("lock", "Automatic lock", st.auto_lock_never ? "warn" : "ok", st.auto_lock_never ? "Off" : st.auto_lock_label, (st.auto_lock_never ? "This wallet never locks itself: until you lock it or quit, anyone at this computer can spend from it." : "This wallet locks itself after " + st.auto_lock_label.toLowerCase() + " without input.") + " Locked, its keys are not in memory.", button("Change in Settings", { on: () => go("settings") }), button("Lock now", { on: c.lockNow })),
        item("dna", "DNA mode and verification", ch.verification.level === "full" ? "ok" : ch.verification.level === "light" ? "info" : "warn", st.dna_mode === "full" ? "Full DNA" : "Light DNA", ch.verification.title + ". " + ch.verification.text, button("Open the DNA tab", { on: () => go("dna") })),
        item("refresh", "Software and updates", scr.tone === "ok" ? "ok" : scr.tone === "bad" ? "bad" : scr.tone === "warn" ? "warn" : "info", "Version " + s.app.version, scr.title + ". " + scr.text, button("Open Settings", { on: () => go("settings") })),
      ];
    });
  };

  // ================================================================ About

  async function showLicence(title, path) {
    try {
      const r = await fetch(path, { cache: "no-store" });
      const text = await r.text();
      openModal({ title, wide: true, body: h("div", { class: "license", text }), actions: [button("Close", { kind: "btn-primary", on: () => closeModal() })] });
    } catch (e) { fail(e); }
  }
  const aboutBody = h("div", { class: "stack", id: "aboutBody" });
  const about = view("about", aboutBody);
  about.update = (s) => {
    put(aboutBody, [s.app.version, s.app.network, s.chain.node_version], () => [
      h("div", { class: "card lift" }, h("div", { class: "prelaunch-top" }, c.emblem("sm"),
        h("div", null, h("h2", { class: "t-h2", text: "QBQ Wallet" }), h("p", { class: "muted", text: "Version " + s.app.version + " \u00b7 " + (s.app.devnet ? "Devnet" : s.app.network_name) + (s.chain.node_version ? " \u00b7 node " + s.chain.node_version : "") }),
          h("p", { class: "muted", text: "QBQ runs on the QUBIQOIN proof-of-work network. Each signer provides two post-quantum signatures. Choose Full DNA for local block validation or Light DNA for header and proof checks." })))),
      card("Origin", "info",
        h("p", { class: "muted", text: "QUBIQOIN is derived from the open-source project Genoryn Krypton. The structure of this wallet (a native window on a local server, one page, the node and miner as supervised child processes) and parts of its code come from Genoryn Krypton's wallet, by the Genoryn Krypton contributors, used under the MIT and Apache 2.0 licences. QUBIQOIN is a separate network with its own rules; it is not affiliated with or endorsed by Genoryn Krypton." })),
      card("Licences", "about",
        h("p", { class: "muted", text: "The software is licensed under MIT or Apache 2.0, at your option. Copyright the QUBIQOIN contributors and the Genoryn Krypton contributors. It comes without any warranty." }),
        h("p", { class: "muted", text: "Fonts: Inter, Space Grotesk and JetBrains Mono, each under the SIL Open Font License 1.1 and shipped inside the wallet; nothing is loaded from the network." }),
        h("div", { class: "cluster" }, button("Inter licence (OFL)", { small: true, on: () => showLicence("Inter: SIL Open Font License 1.1", "/assets/fonts/Inter-OFL.txt") }),
          button("Space Grotesk licence (OFL)", { small: true, on: () => showLicence("Space Grotesk: SIL Open Font License 1.1", "/assets/fonts/SpaceGrotesk-OFL.txt") }),
          button("JetBrains Mono licence (OFL)", { small: true, on: () => showLicence("JetBrains Mono: SIL Open Font License 1.1", "/assets/fonts/JetBrainsMono-OFL.txt") }))),
      card("Links", "external", h("p", { class: "muted", text: "These open in your browser. The wallet opens only QUBIQOIN's own sites and its source repository." }),
        h("div", { class: "cluster" }, button("qubiqoin.com", { icon: "external", on: () => openLink("website") }), button("Documentation", { icon: "external", on: () => openLink("docs") }), button("Source code", { icon: "external", on: () => openLink("source") }), button("Security", { icon: "external", on: () => openLink("security") })))]);
  };

  function splitView() {
    const fields = h("div", { class: "stack" });
    const add = button("Add recipient", { icon: "plus", on: () => append() });
    const budget = h("input", { inputmode: "decimal", placeholder: "Total QBQ to divide", "aria-label": "Split amount" });
    const list = h("textarea", { id: "splitBulk", rows: 10, autocomplete: "off", spellcheck: "false",
      "aria-label": "Bulk recipients", placeholder: "One address and amount per line\nalice.q, 0.25\nbob.q, 0.75" });
    const count = h("small", { class: "field-hint", role: "status", id: "splitCount" });
    const bulk = h("div", { class: "stack", hidden: true },
      h("p", { class: "muted", text: "Paste 2 to 1,000 rows. Separate each address or Q-ID and amount with a comma, tab or space. For equal amounts paste just the addresses and use Divide equally." }),
      list, count);
    const manual = button("Enter individually", { small: true, on: () => choose(false) });
    const paste = button("Bulk list", { small: true, id: "splitPaste", on: () => choose(true) });
    let entries = [], owner = null;
    function readRows() {
      return bulk.hidden ? entries.map(r => ({ address: r.address.value.trim(), amount: r.value.value.trim() }))
        : parseSplitList(list.value);
    }
    const fees = feeControl(c, "split", (o, rate) => {
      let rows = [];
      try { rows = readRows(); } catch { /* Keep the estimate illustrative while editing. */ }
      const amounts = rows.map(r => typedQubit(r.amount));
      const amount = amounts.every(n => n > 0) ? amounts.reduce((s, x) => s + x, 0) : 0;
      return estimateInputs(o, S()?.wallet?.coins || [], amount, rate, null, Math.max(2, rows.length));
    });
    fields.addEventListener("input", fees.recompute);
    list.addEventListener("input", fees.recompute);
    function choose(useBulk) {
      bulk.hidden = !useBulk;
      fields.hidden = add.hidden = useBulk;
      manual.setAttribute("aria-pressed", String(!useBulk));
      paste.setAttribute("aria-pressed", String(useBulk));
      fees.recompute();
    }
    function append() {
      if (entries.length >= 16) return;
      const address = h("input", { placeholder: "Address or name.q", "aria-label": "Recipient", autocomplete: "off", spellcheck: "false" });
      const value = h("input", { placeholder: "Amount in QBQ", "aria-label": "Amount", inputmode: "decimal" });
      const remove = button("Remove", { small: true, on: () => {
        entries = entries.filter(x => x.address !== address);
        root.remove();
        redraw();
      } });
      const root = h("div", { class: "stack" }, address, h("div", { class: "field-row" }, value, remove));
      entries.push({ address, value, remove });
      fields.append(root);
      redraw();
    }
    function redraw() {
      for (const r of entries) r.remove.disabled = entries.length <= 2;
      add.disabled = entries.length === 16;
      fees.recompute();
    }
    function describe() {
      const n = list.value.split(/\r\n?|\n/).filter(s => s.trim()).length;
      setText(count, int(n) + " / 1,000 rows · The wallet checks available funds, minimum amounts and transaction size before signing.");
    }
    list.addEventListener("input", describe);
    function reset() {
      fees.reset();
      fields.replaceChildren();
      entries = [];
      budget.value = list.value = "";
      choose(false);
      describe();
      append();
      append();
    }
    const divide = button("Divide equally", { on: () => {
      if (bulk.hidden) {
        const values = splitAmounts(budget.value, entries.length);
        entries.forEach((r, i) => { r.value.value = values[i]; });
      } else {
        list.value = parseSplitList(list.value, budget.value).map(r => r.address + ", " + r.amount).join("\n");
        describe();
      }
      fees.recompute();
    } });
    const review = button("Review split", { id: "splitReview", kind: "btn-primary", on: async () => {
      const wallet = S().active;
      const recipients = readRows();
      const quote = fees.quote();
      let plan;
      try {
        plan = await api("/api/send/split", { ...quote, recipients });
      } catch (e) { fees.load(); throw e; }
      await refreshNow();
      if (S().active !== wallet || !S().unlocked) return;
      openReview(plan);
    } });
    const split = view("split", c.paired ? notice("info", "Read only", "Open Split payment in the desktop wallet.") :
      h("div", { class: "grid-side" },
        card("Recipients", "qsplit", h("div", { class: "fee-choice" }, h("div", { class: "cluster" }, manual, paste)),
          fields, bulk, h("div", { class: "cluster" }, add, review)),
        card("Divide a total", "send", budget, divide,
          h("p", { class: "muted", text: "The first recipients receive any leftover qubits, one each. The network fee is added separately." }),
          fees.root)));
    c.onState(s => {
      const current = s.unlocked ? s.active : null;
      if (owner !== current) { owner = current; reset(); }
    });
    split.shown = () => { if (!c.paired) fees.load(); };
    split.update = () => { if (!c.paired && !split.root.hidden && S()?.unlocked) fees.tick(); };
    reset();
    return split;
  }
  const all = { split:splitView(), overview: ov, send, receive, history, qid, mining, dna, settings, security, about, ...buildStudio({ ...c, onIncoming }), ...buildEchange(c, openReview), ...buildPlans(c, openReview) };
  for (const v of Object.values(all)) if (!v.update) v.update = () => {};
  return all;
}
