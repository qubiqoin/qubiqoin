/* Contract descriptors and partially signed transactions (PSQTs) travel
   between wallets as text. Only wallet-core builds policies or signs them. */
const templates = {
  vault: {
    name: "Vault", icon: "lock", title: "Choose who signs",
    intro: "Keep separate wallets on independent devices. Require several signatures, a future block height, or both.",
    guide: [
      ["Collect keys", "Each device generates its own public key ID. Check every ID directly with its owner."],
      ["Set a threshold", "Choose how many signatures a withdrawal needs. A block lock applies to every signer."],
      ["Withdraw together", "Each signer reviews the same deposit and payout. Pass the partially signed transaction to the next device."],
    ],
  },
  inheritance: {
    name: "Inheritance", icon: "history", title: "Set the heir’s delay",
    intro: "The owner keeps access. The heir gains the right to claim each unspent deposit after its block delay.",
    guide: [
      ["Name an heir", "Exchange public key IDs with the heir. Each wallet needs a copy of the descriptor."],
      ["Start the delay", "The clock starts when a deposit confirms. Opening the wallet or sending other coins has no effect."],
      ["Claim or renew", "The owner can withdraw or spend back into the contract to restart the delay. The heir must claim manually. No death or inactivity check runs."],
    ],
  },
  escrow: {
    name: "Escrow", icon: "security", title: "Agree on three roles",
    intro: "The buyer deposits QBQ. Two participants approve a release to the seller or a refund to the buyer.",
    guide: [
      ["Verify the agreement", "Compare all three roles and the full descriptor. Swapping roles leaves the escrow address unchanged."],
      ["Deposit and check", "The buyer funds escrow. The seller checks the confirmed amount before delivery."],
      ["Release or refund", "The arbiter can sign with either party in a dispute. Any two keys control the funds. The chain cannot verify delivery or enforce the roles."],
    ],
  },
};

const short = value => value.slice(0, 9) + "…" + value.slice(-7);
const ownerLock = data => data.kind === "vault" && Number.isSafeInteger(data.owner_return_at) &&
  data.owner_return_at > 0 && data.owner_return_at <= 8640000000000 &&
  data.members.length === 1 && data.members[0].own === true;
const earliestReturn = data => "Earliest return · " +
  new Date(data.owner_return_at * 1000).toISOString().slice(0, 19).replace("T", " ") + " UTC";
function integer(input, label, max = 4294967295) {
  const text = input.value.trim();
  if (!/^[1-9][0-9]*$/.test(text) || Number(text) > max) throw new Error("Enter a whole number from 1 to " + max + " for " + label + ".");
  return Number(text);
}

export function buildPlans(c, openReview) {
  const { h, api, button, icon, field, notice, hashbox, qbq, int, state, openModal, closeModal, copyChecked, toast } = c;
  const note = text => h("p", { class: "muted", text });
  const group = (...kids) => h("div", { class: "cluster" }, kids);
  const panel = (title, symbol, ...kids) => h("div", { class: "card plan-card" }, h("h3", null, icon(symbol), title), kids);
  const primary = (label, on, symbol) => button(label, { kind: "btn-primary", on, icon: symbol });
  const input = (placeholder, opts = {}) => h("input", { type: "text", placeholder, autocomplete: "off", spellcheck: "false", ...opts });
  const area = (placeholder, rows, maxlength) => h("textarea", { class: "plan-text", placeholder, rows, maxlength, autocomplete: "off", spellcheck: "false" });
  const check = (box, label) => h("label", { class: "switch" }, box, h("span", { text: label }));
  const tag = text => h("span", { class: "plan-tag", text });
  const section = (label, value) => h("div", { class: "stack-sm" }, h("b", { text: label }), value);
  const cancel = () => button("Cancel", { on: closeModal });
  const steps = t => h("ol", { class: "plan-steps" }, t.guide.map(([title, body], i) =>
    h("li", null, h("span", { text: i + 1 }), h("div", null, h("strong", { text: title }), note(body)))));
  const members = data => h("div", { class: "plan-members" }, data.members.map(m =>
    h("div", null, group(h("b", { text: m.role }), m.own ? tag("This wallet") : null), h("code", { text: m.key }))));
  const details = data => [
    note(ownerLock(data) ? earliestReturn(data) : data.rule), members(data), section("Contract address", hashbox(data.address)),
    section("Descriptor with checksum", hashbox(data.descriptor, "Copy")),
  ];
  const views = {};

  for (const [kind, t] of Object.entries(templates)) {
    const root = h("section", { class: "view", id: "view-" + kind, hidden: true });
    let owner, mode, generation = 0, feed, height, lastTip, lastRequest = 0, dialog;
    // Never carry key IDs, notices or a signing request across wallet changes.
    function reset() {
      generation++;
      if (dialog?.isConnected) closeModal();
      root.replaceChildren();
      owner = feed = height = lastTip = dialog = null;
    }
    const active = id => !!id && state()?.unlocked && state().active === id;
    async function request(op, args = {}) {
      const wallet = owner, start = generation;
      if (!active(wallet)) throw new Error("Open the same wallet and try again.");
      const answer = await api("/api/plans/" + op, { wallet, args });
      if (start !== generation || !active(wallet)) throw new Error("The open wallet changed. Review again.");
      return answer;
    }
    function modal(title, children, actions, onClose) {
      dialog = h("div", { class: "stack plan-dialog" }, children);
      openModal({ title, wide: true, body: dialog, actions, onClose });
    }

    function inspect(data) {
      if (data.kind !== kind) throw new Error("Open " + templates[data.kind].name + " to import this descriptor.");
      const ack = h("input", { type: "checkbox" });
      const save = primary("Save contract", async () => {
        if (!ack.checked) throw new Error("Check the descriptor backup first.");
        await request("save", { descriptor: data.descriptor, backed_up: true });
        closeModal();
        toast("Contract saved. Deposits appear after the wallet scans the chain.");
        await load();
      }, "check");
      save.disabled = true;
      ack.addEventListener("change", () => { save.disabled = !ack.checked; });
      modal("Verify " + t.name, [
        ...details(data),
        notice("warn", "Keep a separate backup", "Your recovery phrase alone cannot restore these terms. Compare the full descriptor with each participant and keep a copy outside this wallet. Saving triggers a chain rescan."),
        check(ack, "I verified the keys and roles and saved a copy of this descriptor."),
      ], [cancel(), save]);
    }

    function importDescriptor() {
      const text = area("Paste the descriptor, including its checksum", 5, 1200);
      modal("Import " + t.name, [
        field("Descriptor", text, "This wallet must hold exactly one of the participant keys."),
        note("Verify the terms and back up your copy before saving."),
      ], [cancel(), primary("Check descriptor", async () => inspect(await request("inspect", { descriptor: text.value.trim() })), "eye")]);
    }

    function builder() {
      const own = input("Generate or paste your key ID");
      const issued = h("div", { class: "stack-sm", hidden: true });
      const generate = button("Generate key ID", { icon: "key", on: async b => {
        const data = await request("key");
        own.value = data.key;
        b.hidden = true;
        issued.hidden = false;
        issued.replaceChildren(hashbox(data.key, "Copy ID"), note("Public key ID · " + data.path + " · Send this ID to the other participants."));
      } });
      const fields = [
        note("Share only public key IDs from independent wallets. Never paste a recovery phrase or private key."),
        field("Your public key ID", own, kind === "escrow" ? "The buyer creates the contract. Sellers and arbiters generate an ID and import the buyer’s descriptor." :
          kind === "inheritance" ? "The owner creates the contract. The heir generates an ID and imports the owner’s descriptor." : "Generate an ID on each device. Only one device needs to create the contract."),
        group(generate, button("Import descriptor", { on: importDescriptor, icon: "download" })),
        issued,
      ];
      const key = () => input("64 hexadecimal characters");
      let draft;
      if (kind === "vault") {
        const peers = area("One public key ID per line", 3, 1024);
        const required = input("2", { value: "2", inputmode: "numeric", maxlength: 2 });
        const lock = input("Optional", { inputmode: "numeric", maxlength: 10 });
        const rule = h("div", { class: "plan-rule", "aria-live": "polite" });
        const keys = () => peers.value.split(/\s+/).filter(Boolean);
        const update = () => {
          rule.textContent = (required.value || "—") + " of " + (1 + keys().length) + " signatures" +
            (lock.value ? " · From block " + lock.value : " · No time lock");
        };
        [peers, required, lock].forEach(el => el.addEventListener("input", update));
        update();
        fields.push(field("Other device IDs", peers, "Add up to 15. A single-key vault needs a block lock."),
          h("div", { class: "plan-pair" }, field("Signatures required", required), field("Unlock at block", lock)), rule);
        draft = () => {
          const ids = [own.value.trim(), ...keys()];
          const n = integer(required, "signatures", 16);
          if (ids.length > 16 || n > ids.length || (ids.length > 1 && n < 2)) throw new Error("Set a threshold between two and the number of devices. Add at most 16 keys.");
          if (ids.length === 1 && !lock.value.trim()) throw new Error("Choose an unlock height for a single device.");
          return { kind, keys: ids, required: n, height: lock.value.trim() ? integer(lock, "unlock height") : null };
        };
      } else if (kind === "inheritance") {
        const heir = key(), blocks = input("Number of blocks", { inputmode: "numeric", maxlength: 10 });
        fields.push(field("Heir key ID", heir), field("Delay after each deposit", blocks, "Counted in confirmed blocks. The delay applies separately to each deposit."));
        draft = () => ({ kind, owner: own.value.trim(), heir: heir.value.trim(), blocks: integer(blocks, "delay") });
      } else {
        const seller = key(), arbiter = key();
        fields.push(field("Seller key ID", seller), field("Arbiter key ID", arbiter),
          h("div", { class: "plan-rule", text: "2 of 3 signatures · Release or refund" }));
        draft = () => ({ kind, buyer: own.value.trim(), seller: seller.value.trim(), arbiter: arbiter.value.trim() });
      }
      fields.push(group(primary("Review contract", async () => inspect(await request("preview", { template: draft() })), "eye")));
      return panel(t.title, t.icon, fields);
    }

    function fund(data) {
      const amount = input("0.00", { inputmode: "decimal", maxlength: 24 });
      modal("Fund " + t.name, [
        ...details(data),
        field("Amount in QBQ", amount, "Available · " + qbq(state().wallet.balance.available) + " QBQ"),
        notice("warn", "Check the agreement", "Confirm every participant imported the same descriptor and verified their own signing key. A mistyped key or lost backup can make the deposit permanently inaccessible."),
      ], [cancel(), primary("Review deposit", async () => openReview(await request("fund", {
        descriptor: data.descriptor, amount: amount.value.trim(),
      })), "eye")]);
    }

    function partial(plan) {
      const d = plan.detail;
      let signed = false;
      const wallet = owner;
      const ack = h("input", { type: "checkbox" });
      const approve = primary("Sign and export PSQT", async () => {
        const result = await request("share", { id: plan.id, acknowledged: ack.checked });
        signed = true;
        const output = area("", 4, 768 * 1024);
        output.value = result.psqt;
        output.readOnly = true;
        modal("Signature added", [
          notice("ok", (d.previous + 1) + " of " + d.required + " signatures", "Nothing has been broadcast. Give this text to the next signer over a private channel."),
          note("They must open the same contract, choose the same deposit and payout, then paste this partially signed transaction (PSQT)."),
          field("PSQT · Base64", output, "Keep a copy before closing. Anyone with enough signatures can broadcast the payout."),
        ], [button("Done", { on: closeModal }), primary("Copy PSQT", b => copyChecked(result.psqt, b), "copy")]);
      }, "key");
      approve.disabled = true;
      ack.addEventListener("change", () => { approve.disabled = !ack.checked; });
      modal(plan.title, [
        tag(d.contract_network === "mainnet" ? "Mainnet · real QBQ" : "Devnet · test QBQ"),
        note(d.contract_note),
        section("Pay this address", hashbox(d.address)),
        h("div", { class: "plan-pair" }, section("Payout", qbq(d.amount) + " QBQ"), section("Network fee", qbq(plan.fee) + " QBQ")),
        plan.guard.warnings.map(w => notice(w.severity === "danger" ? "bad" : "warn", w.title, w.text)),
        notice("warn", "Your approval can be used by the next signer", "A partial signature cannot be recalled. The payout will be public once fully signed and broadcast."),
        check(ack, "I checked the deposit, payout and fee."),
      ], [cancel(), approve], () => {
        if (!signed && active(wallet)) request("discard", { id: plan.id }).catch(c.fail);
      });
    }

    function withdraw(data, deposit) {
      const dest = input("Receiving address on this network", { maxlength: 120 });
      const psqt = area("Paste a PSQT from the previous signer", 4, 768 * 1024);
      const role = name => data.members.find(m => m.role === name);
      const body = [note(data.rule), section("Deposit · " + qbq(deposit.value) + " QBQ", hashbox(deposit.outpoint))];
      if (kind === "vault") body.push(field("Withdraw to", dest, "Every signer must enter the same receiving address."));
      if (kind === "escrow") body.push(section("Seller receives a release", hashbox(role("Seller").address)),
        section("Buyer receives a refund", hashbox(role("Buyer").address)));
      if (kind === "inheritance") {
        body.push(section("Your withdrawal address", hashbox(data.members.find(m => m.own).address)));
        if (data.renewable) body.push(note("Restarting pays the deposit back to this contract, minus a network fee. The new delay begins on confirmation."));
      }
      if (deposit.required > 1) body.push(field("Prior signatures · optional for the first signer", psqt,
        "Use the latest PSQT only. Each wallet verifies all earlier signatures. The final signer reviews and sends."));
      const review = (label, destination) => primary(label, async () => {
        const plan = await request("spend", {
          descriptor: data.descriptor, outpoint: deposit.outpoint,
          destination: destination || dest.value.trim(), psqt: psqt.value.trim() || null,
        });
        if (plan.partial) partial(plan); else openReview(plan);
      });
      const actions = [cancel()];
      if (kind === "escrow") actions.push(review("Review refund", "refund"), review("Review release", "release"));
      else if (kind === "inheritance") {
        if (data.renewable) actions.push(review("Review restart", "renew"));
        actions.push(review(role("Owner").own ? "Review withdrawal" : "Review claim", "claim"));
      } else actions.push(review("Review withdrawal"));
      modal("Spend one deposit", body, actions);
    }

    function record(data) {
      const role = data.members.find(m => m.own).role;
      const owner = ownerLock(data);
      const exchange = data.exchange_deposit === true;
      function actions(o) {
        if (o.automatic_return) return tag("Automatic return tracked · See Locks and returns");
        if (o.blocked) return tag(owner && o.blocked.startsWith("Locked until chain median time ")
          ? "Waiting for network time" : o.blocked);
        if (!data.backup) return null;
        const review = owner && o.required === 1 && o.blocked === null ? button("Review return", {
          kind: "btn-primary", small: true, on: async () => {
            const plan = await request("spend", {
              descriptor: data.descriptor, outpoint: o.outpoint, destination: "return_to_owner", psqt: null,
            });
            if (plan.partial || plan.detail?.owner_return !== true || plan.detail.address !== data.members[0].address)
              throw new Error("The return destination changed. Refresh the contract and try again.");
            openReview(plan);
          },
        }) : null;
        if (exchange) return review;
        return group(review, button("Spend", { small: true, on: () => withdraw(data, o) }));
      }
      const deposits = data.outputs.map(o => h("div", { class: "plan-deposit" },
        h("div", { class: "stack-sm" },
          h("strong", { text: qbq(o.value) + " QBQ" }),
          h("small", { text: "Block " + int(o.height) + " · " + short(o.outpoint), title: o.outpoint }),
          o.claim_height ? h("small", { text: "Heir can claim from block " + int(o.claim_height) }) : null),
        actions(o)));
      return h("article", { class: "stack-sm plan-record" },
        group(tag(exchange ? "Exchanger deposit" : role), h("code", { text: short(data.address), title: data.address })),
        owner ? h("strong", { text: earliestReturn(data) }) : note(data.rule),
        owner ? note("The network clock controls when this deposit opens. A return pays this wallet’s original key after the network fee.") : null,
        group(button("View descriptor", { icon: "eye", small: true, on: () => modal(t.name, details(data), [button("Close", { on: closeModal })]) }),
          !data.backup ? button("Verify backup", { small: true, on: () => inspect(data) }) :
            !exchange && !data.funding_blocked ? button("Fund", { small: true, icon: "plus", on: () => fund(data) }) : null),
        !exchange && data.funding_blocked ? note(data.funding_blocked) : null,
        deposits.length ? deposits : note("No confirmed deposits in this wallet’s last scan."));
    }

    async function load() {
      const start = generation, id = owner;
      const number = ++lastRequest;
      if (!feed || !active(id)) return;
      try {
        const result = await api("/api/plans");
        if (number !== lastRequest || generation !== start || !active(id) || result.wallet !== id) return;
        const items = result.contracts.filter(item => item.kind === kind)
          .sort((a, b) => Number(b.exchange_deposit === true) - Number(a.exchange_deposit === true));
        height.textContent = result.next_height ? "Next block " + int(result.next_height) : "Awaiting sync";
        c.put(feed, items, () => items.length ? items.map(record) : [note("Your saved contracts and confirmed deposits will appear here.")]);
      } catch (e) {
        if (generation === start && lastRequest === number) c.put(feed, "failed", () =>
          [notice("warn", "Unable to read contracts", e.message)]);
      }
    }

    function mount(s) {
      owner = s.active;
      mode = s.chain.mode;
      if (c.paired || mode !== "full") {
        root.replaceChildren(panel(t.title, t.icon, note(t.intro), steps(t),
          c.paired ? notice("info", "Open the desktop wallet", "Contract setup and approvals require an unlocked desktop wallet.") :
            notice("info", "Use Full DNA", "Choose Full DNA and let your local node sync to verify deposits and sign contract payments.",
              group(button("Open DNA", { on: () => c.go("dna") })))));
        return;
      }
      feed = h("div", { class: "stack", "aria-live": "polite" }, note("Reading contracts…"));
      height = tag("Checking height");
      const saved = panel("Saved contracts", "list",
        group(height, button("Refresh", { icon: "refresh", small: true, on: load })), feed);
      root.replaceChildren(
        h("div", { class: "plan-intro" }, tag(s.app.devnet ? "Devnet · test QBQ" : "Mainnet · real QBQ"), note(t.intro)),
        h("div", { class: "plan-layout" }, builder(),
          h("div", { class: "stack" }, saved,
            panel("How it works", "info", steps(t), note("Use Full DNA on the same chain for all signatures and deposits.")))));
    }
    function update(s) {
      if (!s?.unlocked) return reset();
      if (owner !== s.active || mode !== s.chain.mode) { reset(); mount(s); }
      const tip = [s.wallet?.height, s.signing?.outcome?.txid, s.wallet?.balance?.contracts].join("/");
      if (feed && tip !== lastTip) { lastTip = tip; load(); }
    }
    c.onState(s => {
      if (owner && (!s.unlocked || owner !== s.active)) reset();
    });
    views[kind] = { id: kind, root, update, shown: () => { lastTip = null; } };
  }
  return views;
}
