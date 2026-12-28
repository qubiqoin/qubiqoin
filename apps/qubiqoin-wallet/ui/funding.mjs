// Only the native wallet can prepare, sign or submit these transactions.
// Keep the unbroadcast review separate from a possibly broadcast deposit.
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
  const ack = (input,text) => h("label",{class:"switch"},input,h("span",null,text));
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
      if (body.op === "sign") body.password = "";
      if (open) closeModal();
    }
  }

  async function fund({side,qbq_qubits,btc_sats,ttl}) {
    if (busy || !alive()) return;
    busy = true;
    try {
      if (side === "buy" && !await confirmModal({
        title:"Check Bitcoin funds?",ok:"Check Bitcoin balance",
        text:"Blockstream can see your Bitcoin address and transaction lookups. The relay checks published outputs with Blockstream and mempool.space. No payment is sent during review."
      })) return;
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

  function costs(t,p) {
    return h("div",{class:"grid-2"},
      h("div",null,row("Lock",money(t,principal(t))),row("Funding fee",money(t,p.fee)),
        row("Total debit",money(t,principal(t)+p.fee))),
      h("div",null,row("Return fee",money(t,p.refund_fee)),row("Back to you",money(t,p.refund_amount)),
        row("Earliest return",stamp(t.unlock))));
  }
  function review({terms:t, plan:p, token}) {
    let signing = false;
    const sale = t.side === "sell";
    const password = h("input",{type:"password",maxlength:1024,autocomplete:"off"});
    const backup = h("input",{type:"checkbox"});
    const sign = async () => {
      check();
      if (busy || signing) return;
      if (!fresh(t)) throw new Error("Review expired. Cancel and check the amounts again.");
      if (!backup.checked) throw new Error("Confirm your backup first.");
      if (!password.value) throw new Error("Enter your wallet password.");
      busy = signing = true;
      const auth = {op:"sign",token,confirmed:true,backup:true,password:password.value};
      password.value = "";
      closeModal();
      try {
        const result = await prepare("Signing the lock and return…",auth);
        if (!result) return;
        if (!idOK(result.token) || result.token === token || result.txid !== t.txid ||
            !idOK(result.refund) || !validKit(result.kit) || !fresh(t)) {
          discard(result.token);
          throw new Error("The signed lock changed or expired. No deposit was submitted.");
        }
        authorize(t,p,result);
      } finally { auth.password=""; busy=false; }
    };
    openModal({title:"Review "+(sale?"QBQ":"Bitcoin")+" lock",wide:true,body:[
      h("strong",null,(sale?"Sell ":"Buy ")+decimal(t.qbq_qubits)+" QBQ for "+decimal(t.btc_sats)+" BTC"),
      costs(t,p),
      notice("warn","Only you can spend this lock",
        "There is no trade settlement. Cancellation or a failed listing cannot release the deposit early. Both network fees apply when funds return."),
      note("After six confirmations within 24 hours, the wallet tries to publish your public key, deposit and terms for "+
        lifetime(t.expires-t.created)+". Select and unlock this wallet for listing and return. A refund resumes when you come back."),
      field("Contract address",hashbox(p.address,"Copy")),
      field("Return to this wallet",hashbox(p.destination,"Copy")),
      sale?field("Save this descriptor separately",hashbox(p.descriptor,"Copy descriptor"),
        p.owner_path ? "Owner key · "+p.owner_path : undefined):null,
      ack(backup,sale?"I saved the descriptor and backed up my recovery words.":"I backed up my wallet recovery words."),
      field("Wallet password",password,"Signing prepares both transactions. You approve the deposit separately.")
    ],actions:[cancel(),button("Sign and prepare return",{kind:"btn-primary",on:sign})],
      onClose:()=>{password.value="";if(!signing)discard(token);}});
  }
  function authorize(t,p,signed) {
    let submitted = false;
    const saved = h("input",{type:"checkbox",disabled:true});
    const lock = button("Lock "+money(t,principal(t)),{kind:"btn-primary",disabled:true,on:async()=>{
      check();
      if (busy || submitted || saved.disabled || !saved.checked) return;
      if (!fresh(t)) throw new Error("Review expired. Cancel and start a new review.");
      busy = submitted = true;
      closeModal();
      messages.replaceChildren(note("Submitting your deposit. The wallet may resend the same signed transaction. Do not pay again."));
      messages.scrollIntoView({block:"nearest"});
      let accepted = false;
      try {
        const reply = await call({op:"fund",token:signed.token,backup:true,confirmed:true});
        accepted = reply?.accepted === true && reply.txid === t.txid;
      } catch {
        // The deposit may already be on chain. Neither retry nor discard it.
      } finally { busy=false; }
      if (!alive()) return;
      messages.replaceChildren(notice(accepted?"ok":"warn",accepted?"Deposit submitted":"Deposit status unknown",
        accepted?"Wait for six confirmations. The wallet will check eligibility before listing.":
          "Do not repeat this payment. Check the transaction and keep the return file.",
        hashbox(t.txid,"Copy ID")));
      await refresh();
    }});
    saved.addEventListener("change",()=>{lock.disabled = !saved.checked;});
    const download = button("Save return file",{icon:"download",on:()=>{
      saveKit(t.txid,signed.kit);
      saved.disabled = false;
    }});
    openModal({title:"Back up before locking",wide:true,body:[
      notice("info","Signed locally · No deposit sent",
        "Save the encrypted .qbqlock file separately. You need this wallet or its recovery words to restore it."),
      costs(t,p),
      field("Deposit ID",hashbox(t.txid,"Copy")),
      field("Return ID",hashbox(signed.refund,"Copy")),
      group(download,h("small",{class:"muted",text:"Verify the download before continuing."})),
      ack(saved,"I saved the return file. I understand that this lock cannot settle a trade or be released early.")
    ],actions:[cancel(),lock],onClose:()=>{signed.kit="";if(!submitted)discard(signed.token);}});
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
      note("Use the original wallet or restore its recovery words first. This restores the signed return only. It cannot fund a deposit or publish a quote."),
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
          note(status),field("Deposit ID",hashbox(txid,"Copy")),field("Return ID",hashbox(j.refund,"Copy")),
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
