// Private keys only persist encrypted. The independent public market ID
// lives inside the same wallet record, never in a watch-only entry.
export function payments({ $, el, api, target, validName, mainnet, amount, format, notice, go, tone, updateWatch, watch }) {
  const storage = chrome.storage.local;
  const lockName = "qbq-wallet";
  const transactionUrl = id => "https://qubiqoin.com/explorer/#/tx/" + id;
  const validId = id => typeof id === "string" && /^[0-9a-f]{64}$/.test(id);
  const validWallet = key => key?.v === 1 && mainnet(key.address) && /^[0-9a-f]{240}$/.test(key.vault);
  const active = () => !!wallet && wallet.address === watch()?.address;
  const pendingId = () => active() && pending?.owner === wallet.address && validId(pending.txid) ? pending.txid : null;
  let wallet, pending, draft, recovery, checking, idle, cancel, view, epoch = 0;
  class Alert extends Error {}
  const require = (condition, fault) => { if (!condition) throw new Alert(fault); };
  const current = ticket => { if (epoch !== ticket || document.hidden) throw new Error(); };

  function work(action, args, ticket) {
    current(ticket);
    return new Promise((resolve, reject) => {
      const worker = new Worker(chrome.runtime.getURL("signer.js"), { type: "module" });
      const end = () => {
        clearTimeout(timer);
        worker.terminate();
        cancel = null;
      };
      cancel = () => { end(); reject(new Error()); };
      const timer = setTimeout(() => {
        end();
        reject(new Alert("Signing engine timed out. No payment was submitted."));
      }, 180000);
      worker.onerror = () => { end(); reject(new Alert("Could not start the local wallet engine.")); };
      worker.onmessage = ({ data }) => {
        end();
        if (data.error) reject(new Alert(data.error));
        else resolve(data.value);
      };
      worker.postMessage({ action, args });
    });
  }

  function action(id, handler) {
    const node = $(id);
    const field = node.matches("form") ? node.querySelector("button") : node;
    node.addEventListener(node.matches("form") ? "submit" : "click", async event => {
      event.preventDefault();
      if (field.disabled) return;
      field.disabled = true;
      const ticket = epoch;
      notice("");
      try { await handler(ticket); }
      catch (error) {
        if (ticket === epoch) notice(error instanceof Alert ? error.message :
          "Unable to verify wallet data. Check your connection and try again.", true);
      } finally { field.disabled = false; }
    });
  }

  function clearSecrets() {
    clearTimeout(idle);
    epoch++;
    cancel?.();
    recovery = draft = checking = undefined;
    for (const id of ["newPhrase", "backupWords", "challenge"]) $(id).replaceChildren();
    for (const id of ["enrol", "reveal", "approve", "payment", "release"]) $(id).reset();
    for (const id of ["generated", "sensitive", "approve"]) $(id).hidden = true;
    for (const id of ["newWords", "reveal", "payment", "recovery"]) $(id).hidden = false;
    $("protectStage").textContent = "Wallet recovery";
    $("protectTitle").textContent = "Restore wallet";
  }
  function navigate(page) {
    clearSecrets();
    view = page;
    if (page === "watchOnly") $("watchSlot").append($("watch"));
    else if (page === "home") $("returnWallet").after($("watch"));
    render();
    if (["create", "restore", "security", "send"].includes(page)) armTimeout();
    if (page === "send") loadRates(epoch, true);
  }
  function armTimeout() {
    clearTimeout(idle);
    idle = setTimeout(() => {
      go("home");
      notice("Private fields cleared after inactivity.");
    }, 180000);
  }
  for (const id of ["create", "restore", "security", "send"]) $(id).addEventListener("input", armTimeout);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && ["create", "restore", "security", "send"].includes(view)) go("home");
  });
  window.addEventListener("pagehide", clearSecrets);

  function render() {
    const mine = active(), waiting = !!pendingId();
    $("balanceLabel").textContent = mine ? "My wallet · Confirmed" : "Watch only · Confirmed";
    $("pay").hidden = $("localActions").hidden = !mine;
    $("pay").disabled = !!waiting;
    $("watchActions").hidden = $("forget").hidden = mine;
    $("myWallet").textContent = wallet ? "Open my wallet" : "Create wallet";
    $("forget").textContent = wallet ? "Stop watching and return to my wallet" : "Forget this address";
    $("onboard").hidden = $("vaultEmpty").hidden = !!wallet;
    $("returnWallet").hidden = $("vaultActive").hidden = !wallet;
    $("vaultAddress").textContent = wallet?.address || "";
    $("pendingTx").hidden = $("resolve").hidden = !waiting;
    if (waiting) {
      $("pendingTx").href = transactionUrl(pending.txid);
      $("pendingTx").textContent = "Awaiting confirmation · " + pending.txid.slice(0, 12) + "… ↗";
    } else {
      $("pendingTx").removeAttribute("href");
      $("pendingTx").textContent = "";
    }
  }
  function hydrate(saved) {
    wallet = validWallet(saved.vault) ? saved.vault : null;
    pending = validId(saved.pending?.txid) ? saved.pending : null;
    render();
    if (saved.vault && !wallet) notice("Wallet data damaged. Keep your backup and recover in a fresh profile.", true);
  }
  function changed(changes) {
    if (changes.vault) {
      wallet = validWallet(changes.vault.newValue) ? changes.vault.newValue : null;
      if (["security", "send"].includes(view)) go("home");
    }
    if (changes.pending) {
      pending = validId(changes.pending.newValue?.txid) ? changes.pending.newValue : null;
      if (view === "reconcile" && checking !== pendingId()) go("home");
    }
    render();
  }
  async function open() {
    if (!wallet) return go("create");
    const next = { address: wallet.address, name: "" };
    await storage.set({ watch: next });
    updateWatch(next);
    go("home");
  }

  function marketAccount() {
    return active() ? { address:wallet.address, id:validId(wallet.market) ? wallet.market : null } : null;
  }
  function cancelMarket() {
    if (view === "exchange") { epoch++; cancel?.(); }
  }
  async function marketWork(op, owner, value, password) {
    const ticket = epoch;
    const validate = async () => {
      const saved = await storage.get(["vault", "watch"]);
      current(ticket);
      require(view === "exchange" && active() && owner?.address === wallet.address &&
        saved.watch?.address === owner.address && saved.vault?.vault === wallet.vault &&
        saved.vault?.address === owner.address && marketAccount().id === owner.id,
      "Wallet changed. Review the request again.");
    };
    return navigator.locks.request(lockName, { ifAvailable:true }, async lock => {
      require(lock, "The wallet is busy in another window.");
      await validate();
      const credentials = [wallet.vault, password, owner.address];
      if (op === "identity") {
        const id = await work("market_identity", credentials, ticket);
        await validate();
        require(validId(id), "Cannot derive the market ID.");
        await storage.set({ vault:{ ...wallet, market:id } });
        return id;
      }
      require(owner.id && ["sign", "verify"].includes(op), "Open the local market identity first.");
      require((op === "sign" ? value : JSON.parse(value))?.action?.kind === "cancel",
        "Only cancellation of an existing request is available.");
      const data = op === "sign"
        ? await work("market_sign", [JSON.stringify(value), Math.floor(Date.now()/1000), ...credentials, owner.id], ticket)
        : await work("market_verify", [value, owner.id], ticket);
      await validate();
      return JSON.parse(data);
    });
  }
  action("returnWallet", open);
  action("myWallet", open);

  function words(id, pairs) {
    $(id).replaceChildren(...pairs.map((pair, index) => {
      const word = el("span", pair);
      word.dataset.number = index + 1;
      return word;
    }));
  }
  action("newWords", async ticket => {
    const text = await work("generate", [], ticket);
    current(ticket);
    recovery = text.split(" ");
    words("newPhrase", recovery);
    $("generated").hidden = false;
    $("newWords").hidden = true;
    armTimeout();
  });
  action("quiz", () => {
    const pairs = recovery;
    go("restore");
    recovery = pairs;
    $("recovery").hidden = true;
    $("protectStage").textContent = "02 / 02 · Verify backup";
    $("protectTitle").textContent = "Protect your wallet";
    const indices = new Set();
    while (indices.size < 3) indices.add(crypto.getRandomValues(new Uint32Array(1))[0] % 24);
    for (const i of indices) {
      const label = el("label", "Pair " + (i + 1));
      const input = el("input");
      input.dataset.index = i;
      input.type = "password";
      input.maxLength = 16;
      input.autocomplete = "off";
      input.required = true;
      label.append(input);
      $("challenge").append(label);
    }
  });
  action("enrol", async ticket => {
    if (recovery) for (const field of $("challenge").querySelectorAll("input")) {
      require(field.value.trim() === recovery[field.dataset.index], "Check each requested pair against your backup.");
    }
    const backup = recovery ? recovery.join(" ") : $("phrase").value.trim();
    const password = $("password").value;
    require(password === $("repeat").value, "The two passwords must match.");
    $("password").value = $("repeat").value = "";
    notice("Encrypting and deriving your local address…");
    const key = JSON.parse(await work("protect", [backup, password], ticket));
    require(validWallet(key), "The wallet could not be saved.");
    await navigator.locks.request(lockName, async () => {
      const previous = await storage.get("vault");
      current(ticket);
      require(!previous.vault, "This profile already has a wallet. Open it from Wallet security.");
      const next = { name: "", address: key.address };
      await storage.set({ vault: key, watch: next });
      wallet = key;
      updateWatch(next);
      if (ticket === epoch) { go("home"); notice("Wallet encrypted and saved."); }
    });
  });
  action("reveal", async ticket => {
    const password = $("secret").value;
    $("secret").value = "";
    const result = await work("backup", [wallet.vault, password, wallet.address], ticket);
    current(ticket);
    words("backupWords", result.split(" "));
    $("sensitive").hidden = false;
    $("reveal").hidden = true;
    clearTimeout(idle);
    idle = setTimeout(() => go("security"), 60000);
  });
  action("conceal", () => go("security"));

  function parseAmount(value) {
    const match = /^(0|[1-9][0-9]{0,7})(?:\.([0-9]{1,8}))?$/.exec(value);
    const qubits = match && Number(match[1] + (match[2] || "").padEnd(8, "0"));
    require(amount(qubits) && qubits > 0, "Enter a positive QBQ amount with up to eight decimal places.");
    return qubits;
  }
  const upgradeWarning = "Economy and Standard need upgraded relays and miners. Confirmation may take longer.";
  const rate = () => Number($("feeRate").value);
  async function loadRates(ticket, initial = false) {
    const menu = $("feeRate"), previous = rate();
    menu.disabled = $("prepare").disabled = $("reloadFees").disabled = true;
    menu.value = "";
    $("feeStatus").textContent = "Checking available rates…";
    try {
      const relay = await api("fee");
      current(ticket);
      const floor = await work("fee_floor", [JSON.stringify(relay)], ticket);
      current(ticket);
      for (const option of menu.options) option.disabled = Number(option.value) < floor;
      // Never default to a more expensive rate, including on a legacy relay.
      if (initial && floor === 1) menu.value = "1";
      else if (previous >= floor) menu.value = String(previous);
      $("feeStatus").textContent = floor === 1000
        ? "Only Compatible is available. Select it to review the higher fee."
        : (floor === 10 ? "Economy is unavailable. " : "") + upgradeWarning;
      menu.disabled = $("prepare").disabled = false;
    } catch (error) {
      if (ticket === epoch) $("feeStatus").textContent = error instanceof Alert
        ? error.message : "Could not check the node. Refresh rates to try again.";
    } finally {
      if (ticket === epoch) $("reloadFees").disabled = false;
    }
  }
  $("reloadFees").addEventListener("click", () => {
    if (!$("prepare").disabled || $("feeRate").disabled) {
      notice("");
      loadRates(epoch);
    }
  });
  $("editPayment").addEventListener("click", () => {
    if ($("sign").disabled || pending) return;
    draft = undefined;
    $("signPassword").value = "";
    $("approve").hidden = true;
    $("payment").hidden = false;
    $("payment").closest("main").scrollTop = 0;
    notice("");
    loadRates(epoch);
  });

  async function plan(owner, to, value, selected, ticket) {
    const [info, relay, utxos] = await Promise.all([
      api("info"), api("fee"), api("address/" + owner + "/utxos?limit=100"),
    ]);
    require(info.network === "mainnet" && info.chain_id === "qubiqoin-mainnet-1" && info.synced === true,
      "The mainnet node is unavailable or syncing.");
    require(Array.isArray(utxos.utxos) && utxos.utxos.length <= 100, "Invalid funding response.");
    const request = JSON.stringify({
      owner, to, amount: value, height: info.height, genesis: info.genesis, rate: selected,
      relay, coins: utxos.utxos,
    });
    const review = JSON.parse(await work("review", [request], ticket));
    current(ticket);
    require(review.rate === selected, "Fee rate changed. Review again.");
    return { ...review, request };
  }
  action("payment", async ticket => {
    require(active() && !pending, "Open your own wallet and check pending payments first.");
    const owner = wallet.address;
    const dest = $("destination").value.trim();
    const value = parseAmount($("amount").value.trim());
    const selected = rate();
    require([1, 10, 1000].includes(selected) && !$("feeRate").disabled, "Choose a fee rate.");
    const name = validName(dest.toLowerCase()) ? dest.toLowerCase() : "";
    require(name || mainnet(dest), "Check the mainnet address or Q-ID.");
    const to = name ? await target(name) : dest;
    current(ticket);
    const review = await plan(owner, to, value, selected, ticket);
    require(active() && wallet.address === owner && !pending, "Wallet changed. Review again.");
    require(selected === rate() && dest === $("destination").value.trim() &&
      value === parseAmount($("amount").value.trim()), "Payment changed. Review again.");
    draft = Object.freeze({ ...review, name, to, owner, value, started: performance.now() });
    $("recipient").textContent = name || "Recipient address";
    $("receiver").textContent = to;
    $("reviewRate").textContent = $("feeRate").selectedOptions[0].textContent;
    for (const [id, n] of [["gets", value], ["debit", value + review.fee], ["fee", review.fee], ["change", review.change]]) {
      $(id).textContent = format(n) + " QBQ";
    }
    $("details").textContent = review.inputs + (review.inputs === 1 ? " input" : " inputs") + " · " +
      review.bytes.toLocaleString("en-US") + " bytes · Review expires in 2 min." +
      (selected < 1000 ? "\nRequires upgraded relays and miners." : "") +
      (review.remainder ? "\nFee includes " + format(review.remainder) + " QBQ of small change." : "");
    $("approve").hidden = false;
    $("payment").hidden = true;
    $("approve").closest("main").scrollTop = 0;
  });

  function outcome(id, accepted) {
    go("outcome");
    $("outcomeTitle").textContent = accepted ? "Payment submitted" : "Check payment status";
    $("outcomeDetail").textContent = accepted ?
      "The relay accepted your transaction. Wait for confirmation before sending again." :
      "The relay did not confirm receipt. Check this transaction before trying again to avoid a duplicate payment.";
    $("transaction").textContent = id;
    $("follow").href = transactionUrl(id);
    if (accepted) tone("sent");
  }
  action("approve", async ticket => {
    const d = draft;
    const password = $("signPassword").value;
    $("signPassword").value = "";
    const check = () => {
      current(ticket);
      require(d && draft === d && active() && wallet.address === d.owner && !pending && performance.now() - d.started < 120000,
        "Wallet state changed or review expired. Review again.");
    };
    await navigator.locks.request(lockName, { ifAvailable: true }, async lock => {
      require(lock, "Another tab is using this wallet.");
      check();
      const saved = await storage.get(["pending", "vault", "watch"]);
      require(!saved.pending && saved.vault?.vault === wallet.vault && saved.watch?.address === d.owner,
        "Another tab changed the wallet. Return home to refresh.");
      if (d.name) require(await target(d.name) === d.to, "The Q-ID destination changed. Review again.");
      const recheck = async () => {
        const latest = await plan(d.owner, d.to, d.value, d.rate, ticket);
        require(latest.txid === d.txid && latest.change === d.change && latest.fee === d.fee &&
          latest.bytes === d.bytes, "Available funds or fees changed. Review again.");
        check();
        return latest.request;
      };
      const request = await recheck();
      notice("Signing and checking both post-quantum signatures…");
      const result = JSON.parse(await work("sign", [request, d.txid, wallet.vault, password], ticket));
      check();
      require(result.txid === d.txid && result.hex.length === d.bytes * 2, "Signature check failed.");
      // Signing can take long enough for the pending queue to change.
      // Re-run the exact plan with fresh node data before saving or relaying.
      await recheck();
      // A closing popup or lost HTTP reply must never trigger an automatic retry.
      const record = { owner: d.owner, txid: d.txid, submitted: Date.now() };
      await storage.set({ pending: record });
      pending = record;
      render();
      current(ticket);
      const response = await api("tx", result.hex).catch(() => null);
      if (epoch === ticket) outcome(d.txid, response?.txid === d.txid);
    });
  });
  async function forgetPending(id) {
    const saved = await storage.get("pending");
    if (saved.pending?.txid === id) await storage.remove("pending");
  }
  async function reconcile(tx) {
    const id = pendingId();
    if (!id || tx?.txid !== id || tx.in_main_chain !== true || tx.status !== "confirmed" ||
        !Number.isSafeInteger(tx.confirmations) || tx.confirmations <= 0) return;
    await navigator.locks.request(lockName, async () => {
      if (pendingId() !== id) return;
      await forgetPending(id);
      if (view === "outcome" && $("transaction").textContent === id) {
        $("outcomeTitle").textContent = "Payment confirmed";
        $("outcomeDetail").textContent = "The mainnet node reports this transaction in a block. Check its current confirmations in Explorer.";
      }
    });
  }
  action("resolve", () => {
    go("reconcile");
    checking = pending.txid;
    $("waiting").textContent = checking;
    $("inspect").href = transactionUrl(checking);
  });
  action("release", async ticket => {
    require(checking && pending?.txid === checking && $("confirmId").value === checking.slice(-8), "Check the transaction ID again.");
    require(Date.now() - pending.submitted > 300000, "Allow five minutes for the relay to process the payment first.");
    const id = checking;
    await navigator.locks.request(lockName, async () => {
      current(ticket);
      await forgetPending(id);
      go("home");
    });
  });
  const marketError = error => error instanceof Alert ? error.message : "";
  return { hydrate, changed, navigate, render, open, pendingId, reconcile, marketAccount, marketWork, marketError, cancelMarket, hasWallet: () => !!wallet };
}
