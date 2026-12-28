// Only the native wallet can prepare, sign or submit these transactions.
// The final amount button authorizes just the reviewed lock, never a trade.
import {decimal, idOK, now} from "./market-model.mjs";

const DAY = 86400, HEX_LIMIT = 2000000;
const units = n => Number.isSafeInteger(n) && n > 0 && n <= 2100000000000000;
const time = n => Number.isSafeInteger(n) && n >= 500000000 && n <= 4102444800;
const depth = n => n === null || (Number.isSafeInteger(n) && n >= 0);
const stamp = t => new Date(t * 1000).toISOString().slice(0, 19).replace("T", " ") + " UTC";
const lifetime = t => t === 3600 ? "1 hour" : t === DAY ? "1 day" :
  t % DAY === 0 ? t / DAY + " days" : t + " seconds";
const principal = t => t.side === "buy" ? t.btc_sats : t.qbq_qubits;
const money = (t, n) => decimal(n) + (t.side === "buy" ? " BTC" : " QBQ");
const fileName = id => "QBQ-" + id + ".qbqlock";
const validKit = s => typeof s === "string" && s.length > 0 && s.length <= HEX_LIMIT &&
  s.length % 2 === 0 && /^[0-9a-f]+$/.test(s);
const plain = s => typeof s === "string" && s.length > 0 && s.length <= 4096 && /^[!-~]+$/.test(s);
const fresh = t => Math.abs(now() - t.created) < 300;

function matches(record, draft) {
  const {terms:t, plan:p, token} = record || {};
  if (!idOK(token) || !idOK(t?.txid) || t.vout !== 0 || !p || !plain(p.address) || !plain(p.destination) ||
      !["side","btc_sats","qbq_qubits"].every(k => t[k] === draft[k]) ||
      !units(t.btc_sats) || t.btc_sats < 2000 || !units(t.qbq_qubits) || t.qbq_qubits < 100000 ||
      ![t.created,t.expires,t.unlock].every(time) || !fresh(t) || t.expires - t.created !== draft.ttl ||
      draft.ttl < 600 || draft.ttl > 30 * DAY || t.unlock <= t.expires ||
      ![p.fee,p.refund_fee,p.refund_amount].every(units) ||
      p.refund_amount + p.refund_fee !== principal(t) || !units(principal(t) + p.fee) ||
      !["txid","vout","unlock","owner"].every(k => p[k] === undefined || p[k] === t[k])) return false;
  if (t.side === "buy") return /^0[23][0-9a-f]{64}$/.test(t.owner) && t.unlock === t.expires + DAY &&
    (p.sats === undefined || p.sats === t.btc_sats);
  return t.side === "sell" && idOK(t.owner) && t.unlock === t.created + 50 * DAY && plain(p.descriptor) &&
    (p.amount === undefined || p.amount === t.qbq_qubits);
}

function validJob(j) {
  return idOK(j?.txid) && idOK(j.refund) && ["buy","sell"].includes(j.side) && units(j.amount) &&
    units(j.net) && j.net < j.amount && time(j.unlock) && time(j.deadline) &&
    depth(j.confirmations) && depth(j.return_depth) && (j.quote === null || idOK(j.quote)) &&
    [j.auto_list,j.receipt,j.return_sent].every(x => typeof x === "boolean");
}

export function fundingPanel(c, wallet, alive, refresh) {
  const {h, api, button, field, notice, hashbox, icon, openModal, closeModal, confirmModal} = c;
  const note = text => h("p",{class:"muted",text});
  const group = (...kids) => h("div",{class:"cluster"},kids);
  const stack = (...kids) => h("div",{class:"stack-sm"},kids);
  const row = (label,value) => h("div",{class:"row"},h("span",null,label),h("b",null,value));
  const cancel = () => button("Cancel",{on:closeModal});
  const messages = h("div",{class:"stack-sm","aria-live":"polite"});
  const jobs = stack();
  let busy = false;
  const root = h("section",{class:"lq-personal","aria-label":"Locks and returns"},
    h("div",{class:"card-head"},h("h3",null,icon("lock"),"Locks and returns"),
      button("Restore return file",{small:true,on:restore})),messages,jobs);

  function check() {
    if (!alive() || c.paired) throw new Error("Unlock the selected desktop wallet again.");
  }
  async function call(body) {
    check();
    body.wallet = wallet;
    const result = await api("/api/market/funding",body);
    check();
    return result;
  }
  function discard(token) {
    if (alive() && idOK(token)) void call({op:"discard",token}).catch(()=>{});
  }
  function save(name, text) {
    check();
    const url = URL.createObjectURL(new Blob([text],{type:"text/plain;charset=utf-8"}));
    const link = h("a",{href:url,download:name});
    document.body.append(link);
    try { link.click(); }
    finally { link.remove(); setTimeout(()=>URL.revokeObjectURL(url),30000); }
  }
  function saveKit(txid, kit) {
    if (!idOK(txid) || !validKit(kit)) throw new Error("The encrypted return file is invalid.");
    save(fileName(txid),kit);
  }

  // No funding is sent in these phases. Dismissing a pending review or
  // signature must not open a second dialog after the response arrives.
  async function prepare(title, body) {
    let open = true;
    openModal({title,body:note("No funds have been sent."),onClose:()=>{open=false;}});
    try {
      const reply = await call(body);
      if (!open) { discard(reply?.token); return null; }
      return reply;
    } finally {
      if (open) closeModal();
    }
  }

  async function fund({side,qbq_qubits,btc_sats,ttl}) {
    if (busy || !alive()) return;
    busy = true;
    try {
      const draft = {side,qbq_qubits,btc_sats,ttl};
      const record = await prepare("Preparing your lock…",{op:"review",...draft});
      if (!record) return;
      if (!matches(record,draft)) {
        discard(record.token);
        throw new Error("The lock or fees changed. Review the amounts again.");
      }
      review(record);
    } catch (error) {
      if (alive()) c.fail(error);
    } finally { busy=false; }
  }

  function review({terms:t, plan:p, token}) {
    let submitted = false;
    const sale = t.side === "sell";
    const amount = money(t,principal(t));
    const password = h("input",{type:"password",maxlength:1024,autocomplete:"off",placeholder:"Wallet password"});
    const send = async () => {
      if (busy || submitted || !password.isConnected) return;
      check();
      if (!fresh(t)) throw new Error("Review expired. Start a new review.");
      if (!password.value) { password.focus(); throw new Error("Enter your wallet password."); }
      busy = submitted = true;
      const auth = {op:"lock",token,txid:t.txid,confirmed:true,password:password.value};
      password.value = "";
      closeModal();
      messages.replaceChildren(note("Signing and checking your recovery copy before submission. Do not pay again."));
      messages.scrollIntoView({block:"nearest"});
      let accepted = false, error = "";
      try {
        const reply = await call(auth);
        accepted = reply?.accepted === true && reply.txid === t.txid &&
          reply.backup_saved === true && idOK(reply.refund);
      } catch (e) {
        // A transport failure cannot establish that nothing was submitted.
        if (e?.status === 400 && typeof e.data?.error === "string") error = e.data.error;
      } finally {
        auth.password = "";
        busy = false;
      }
      if (!alive()) return;
      if (error) {
        messages.replaceChildren(notice("warn","Lock could not be completed",error,hashbox(t.txid,"Copy ID")));
      } else {
        messages.replaceChildren(notice(accepted?"ok":"warn",accepted?"Deposit submitted":"Deposit status unknown",
          accepted?"Encrypted return saved locally. Keep a separate copy. Listing is attempted after six confirmations.":
            "Do not pay again. Check this transaction in Locks and returns before retrying.",
          hashbox(t.txid,"Copy ID")));
      }
      await refresh();
    };
    const details = h("details",{class:"lock-details"},
      h("summary",null,"Addresses and recovery"),
      stack(field("Contract",hashbox(p.address,"Copy")),
        field("Return to this wallet",hashbox(p.destination,"Copy")),
        sale?field("QBQ descriptor",hashbox(p.descriptor,"Copy descriptor"),p.owner_path?"Owner key · "+p.owner_path:undefined):null,
        note("The wallet saves an encrypted return in quote-backups under its data directory. Use Save another copy to back it up off this computer."),
        note("The relay checks public outputs with Blockstream and mempool.space. Keep this wallet selected and unlocked for listing and return. Reopen it to resume.")));
    openModal({title:"Review "+(sale?"QBQ":"Bitcoin")+" lock",body:[
      h("div",{class:"lock-summary"},
        h("span",{class:"muted"},(sale?"Sell":"Buy")+" quote · "+decimal(t.qbq_qubits)+" QBQ for "+decimal(t.btc_sats)+" BTC · "+lifetime(t.expires-t.created)),
        h("strong",null,amount),
        row("Funding fee",money(t,p.fee)),row("Total debit",money(t,principal(t)+p.fee)),
        row("Return fee",money(t,p.refund_fee)),row("Back to you",money(t,p.refund_amount)),
        row("Earliest return",stamp(t.unlock))),
      notice("warn","Real deposit · No trade settlement",
        "Only you can spend this lock after maturity. Cancelling or failing to list cannot unlock it early."),
      note("The wallet saves your return before sending. Publishing your key and quote requires six confirmations within 24 hours."),
      details,field("Wallet password",password)
    ],actions:[cancel(),button("Lock "+amount,{kind:"btn-primary",icon:"lock",on:send})],
      onClose:()=>{password.value="";if(!submitted)discard(token);}});
  }

  function restore() {
    if (busy || !alive()) return;
    const file = h("input",{type:"file",accept:".qbqlock"});
    const submit = async () => {
      check();
      if (busy) return;
      const chosen = file.files[0];
      if (!chosen || !chosen.size || chosen.size > HEX_LIMIT || !/\.qbqlock$/i.test(chosen.name))
        throw new Error("Choose a QBQ return file ending in .qbqlock.");
      busy = true;
      try {
        const kit = await chosen.text();
        if (!file.isConnected) return;
        if (!validKit(kit)) throw new Error("Invalid return file.");
        const reply = await call({op:"restore",kit});
        if (reply?.ok !== true || !idOK(reply.txid)) throw new Error("Check the return file status before trying again.");
        if (file.isConnected) closeModal();
        messages.replaceChildren(notice("ok","Return restored",
          "Keep this wallet open and unlocked after maturity. No new deposit or quote was created."));
        await refresh();
      } finally { busy=false; }
    };
    openModal({title:"Restore return file",body:[
      note("Use the original wallet or restore its recovery words first. A saved file does not prove the deposit was sent. Importing restores only its signed return."),
      note("The wallet checks Bitcoin transactions with Blockstream. The provider can see the transaction IDs."),
      field("Encrypted return file",file)
    ],actions:[cancel(),button("Restore return",{kind:"btn-primary",on:submit})],onClose:()=>{file.value="";}});
  }

  function jobRow(j) {
    const txid = j.txid;
    const canStop = j.auto_list && !j.quote && now() < j.deadline;
    const status = j.return_depth > 0 ? "Return confirmed · "+j.return_depth+" blocks" :
      j.return_sent ? "Return submitted · Awaiting confirmation" :
      now() >= j.unlock ? "Checking chain maturity" :
      j.receipt ? "Listing receipt received" : j.quote ? "Listing unconfirmed" :
      canStop ? "Auto-list by "+stamp(j.deadline) : "Return only";
    const stop = async () => {
      if (busy || !alive() || !await confirmModal({title:"Stop automatic listing?",ok:"Stop listing",
        text:"The lock remains until "+stamp(j.unlock)+". The signed return is unchanged."})) return;
      const reply = await call({op:"stop",txid});
      if (reply?.ok !== true) throw new Error("Check whether automatic listing stopped.");
      await refresh();
    };
    const backup = async () => saveKit(txid,(await call({op:"export",txid})).kit);
    return h("div",{class:"lq-own"},
      h("div",null,h("strong",null,money(j,j.amount)+" · "+status),
        h("small",null,"Deposit "+txid.slice(0,8)+"…"+txid.slice(-8)+" · "+
          (j.confirmations===null?"Confirmations unknown":j.confirmations+" confirmations")),
        h("small",null,"Return "+money(j,j.net)+" · From "+stamp(j.unlock)),
        typeof j.warning === "string" && j.warning ? h("small",{role:"status"},icon("alert")," ",j.warning) : null),
      group(j.return_depth>=6?button("Recheck return",{small:true,on:async()=>{
          await call({op:"recheck",txid});await refresh();
        }}):null,canStop?button("Stop auto-list",{small:true,on:stop}):null,button("Save another copy",{small:true,on:backup}),
        button("Details",{small:true,on:()=>openModal({title:"Lock and return",body:[
          note(status),field("Deposit ID",hashbox(txid,"Copy")),
          j.side==="sell"&&plain(j.owner_path)?field("Owner key path",hashbox(j.owner_path,"Copy")):null,field("Return ID",hashbox(j.refund,"Copy")),
          j.quote?field("Quote ID",hashbox(j.quote,"Copy")):null,
          note("The network clock controls maturity. Reopen and unlock this wallet to resume checks after an outage.")
        ],actions:[button("Done",{on:closeModal})]})})));
  }
  function update(list) {
    if (!alive()) return;
    if (!Array.isArray(list) || !list.every(validJob)) {
      jobs.replaceChildren(note("Cannot verify lock status. Keep your return files."));
      return;
    }
    jobs.replaceChildren(...list.map(jobRow));
  }
  return {root,update,fund};
}
