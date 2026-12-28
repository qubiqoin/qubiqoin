// Recovery only. No action on this panel can create a deposit or a quote.
import {decimal, idOK, now} from "./market-model.mjs";

const HEX_LIMIT = 2000000;
const units = n => Number.isSafeInteger(n) && n > 0 && n <= 2100000000000000;
const time = n => Number.isSafeInteger(n) && n >= 500000000 && n <= 4102444800;
const depth = n => n === null || (Number.isSafeInteger(n) && n >= 0);
const stamp = t => new Date(t * 1000).toISOString().slice(0, 19).replace("T", " ") + " UTC";
const money = (t, n) => decimal(n) + (t.side === "buy" ? " BTC" : " QBQ");
const fileName = id => "QBQ-" + id + ".qbqlock";
const validKit = s => typeof s === "string" && s.length > 0 && s.length <= HEX_LIMIT &&
  s.length % 2 === 0 && /^[0-9a-f]+$/.test(s);
const plain = s => typeof s === "string" && s.length > 0 && s.length <= 4096 && /^[!-~]+$/.test(s);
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
  const cancel = () => button("Cancel",{on:closeModal});
  const messages = h("div",{class:"stack-sm","aria-live":"polite"});
  const vault = h("div",{class:"stack-sm","aria-live":"polite"});
  const jobs = h("div",{class:"lq-returns-list"});
  let busy = false;
  const find = button("Find my returns",{small:true,icon:"search",disabled:!!c.paired,on:findLocal});
  const advanced = h("details",{class:"lq-returns-import"},
    h("summary",null,"Advanced · Import a backup"),
    note("Use this only if a return is missing and you have a separate encrypted .qbqlock copy."),
    button("Restore return file",{small:true,disabled:!!c.paired,on:restore}));
  const root = h("section",{class:"lq-personal lq-returns","aria-label":"Locks and returns"},
    h("div",{class:"card-head"},h("h3",null,icon("lock"),"Locks and returns"),find),
    note("The wallet finds saved returns automatically. Tracked deposits need no file import. Find my returns also checks public quotes against your synced Full DNA for missing QBQ contracts."),
    note("Keep this wallet selected, unlocked and online. It tries to return funds when the network time lock opens. QBQ requires Full DNA in sync. Fees and network delays can affect timing."),
    messages,jobs,vault,advanced);

  function selected() {
    if (alive() && !c.paired) return true;
    messages.replaceChildren();
    vault.replaceChildren();
    jobs.replaceChildren();
    return false;
  }
  function check() {
    if (!selected()) throw new Error("Unlock the selected desktop wallet again.");
  }
  async function call(body) {
    check();
    body.wallet = wallet;
    const result = await api("/api/market/funding",body);
    check();
    return result;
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

  const openVault = () => button("Open Vault",{small:true,icon:"qvault",
    on:()=>{ if (selected()) c.go("vault"); }});

  async function vaultCall(body) {
    check();
    const reply = await api("/api/market/locked/submit",{...body,wallet});
    check();
    if (reply?.ok !== true) throw new Error("Check Full DNA and try again.");
    return reply;
  }

  function vaultRow({txid,vout,amount,unlock,known}) {
    const output = txid+":"+vout;
    const total = decimal(amount)+" QBQ";
    const when = stamp(unlock);
    const actions = group();
    const state = h("small",null,known?"Saved in Vault":"Missing from Vault");
    const recover = async () => {
      if (busy || !selected() || !actions.isConnected) return;
      busy = true;
      try {
        const approved = await confirmModal({
          title:"Restore this QBQ contract?",
          text:"This saves the contract in the selected wallet. No payment is made and no transaction is signed. The original time lock stays in effect.",
          body:[field("Amount",h("strong",null,total)),field("Locked output",hashbox(output,"Copy")),
            field("Unlock time",h("strong",null,when)),
            note("Use synced Full DNA. Review a withdrawal separately in Vault after the lock opens.")],
          ok:"Restore contract"
        });
        if (!selected() || !approved || !actions.isConnected) return;
        state.textContent="Checking the output with Full DNA…";
        await vaultCall({op:"recover_vault",txid,vout,unlock,amount});
        state.textContent="Contract restored. Check the output in Vault after sync.";
        actions.replaceChildren(openVault());
      } catch {
        if (selected()) state.textContent="Restore unconfirmed. Check Vault and synced Full DNA before trying again.";
      } finally { busy=false; }
    };
    actions.append(known?openVault():button("Restore to Vault",{small:true,on:recover}));
    return h("div",{class:"lq-own"},
      h("div",null,h("strong",null,total),state,
        h("small",null,"Output "+txid.slice(0,8)+"…"+txid.slice(-8)+":"+vout),
        h("small",null,"Unlock time "+when)),actions);
  }

  async function findVault() {
    vault.replaceChildren(note("Looking for other QBQ contracts with Full DNA…"));
    try {
      const {outputs} = await vaultCall({op:"find_vault"});
      const ids = new Set();
      if (!Array.isArray(outputs) || outputs.length > 128 || !outputs.every(o=>{
        if (!idOK(o?.txid) || /^0+$/.test(o.txid) || !Number.isSafeInteger(o.vout) ||
            o.vout < 0 || o.vout >= 0xffffffff || !units(o.amount) || o.amount < 100000 || !time(o.unlock) ||
            typeof o.known !== "boolean") return false;
        const id = o.txid+":"+o.vout;
        if (ids.has(id)) return false;
        ids.add(id);
        return true;
      })) throw new Error("Invalid output list.");
      if (!outputs.length) {
        vault.replaceChildren(group(note("No additional QBQ contracts found."),openVault()));
        return;
      }
      vault.replaceChildren(h("strong",null,"QBQ contracts found"),
        note("These outputs have no tracked automatic return. Check Vault after the lock opens."),
        h("div",{class:"lq-returns-list"},outputs.map(vaultRow)));
    } catch {
      if (selected()) vault.replaceChildren(notice("warn","Vault check unavailable",
        "Use synced Full DNA and try again. You can still check saved contracts in Vault.",openVault()));
    }
  }

  async function findLocal() {
    if (busy || !selected()) return;
    busy = true;
    vault.replaceChildren();
    messages.replaceChildren(note("Checking saved returns on this computer…"));
    try {
      const result = await call({op:"recover_local"});
      if (result?.ok !== true || !["restored","already_tracked","unavailable"].every(
        k => Number.isSafeInteger(result[k]) && result[k] >= 0)) throw new Error();
      const {restored,already_tracked:tracked,unavailable} = result;
      const counts = restored+" restored · "+tracked+" already tracked";
      const state = unavailable
        ? notice("warn","Some backups need attention",counts+" · "+unavailable+" unavailable. Keep your backups. Check the original wallet and deposit IDs.")
        : restored
        ? notice("ok","Return tracking restored",counts+". Check the deposit IDs below. Restoring a record does not confirm a payment.")
        : tracked
        ? notice("info","Already tracked","No import needed. Check the return status below.")
        : notice("info","No local backups found","Check the original wallet and its saved QBQ contracts in Vault. An off-device copy is optional if this wallet is already tracking the deposit.");
      messages.replaceChildren(state);
    } catch {
      if (selected()) messages.replaceChildren(notice("warn","Could not check local backups",
        "Keep your backups. Check the selected wallet and try again. Do not send another deposit."));
    }
    try {
      if (selected()) await findVault();
      if (selected()) await refresh();
    } catch {
      if (selected()) messages.append(note("Refresh the wallet to check the latest return status."));
    } finally { busy=false; }
  }

  function restore() {
    if (busy || !alive() || c.paired) return;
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
        advanced.open = false;
        vault.replaceChildren();
        messages.replaceChildren(notice("ok","Return tracking restored",
          "Check the deposit ID below. Restoring a record does not confirm a payment."));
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
    const status = j.return_depth > 0 ? "Return confirmed · "+j.return_depth+" block"+(j.return_depth===1?"":"s") :
      j.return_sent ? "Return submitted · Awaiting confirmation" :
      now() >= j.unlock ? "Checking chain maturity" : "Waiting for the time lock";
    const listing = j.receipt ? "Listing receipt received" : j.quote ? "Listing unconfirmed" :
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
        h("small",null,"Net return "+money(j,j.net)),
        h("small",null,"Earliest return ",h("time",{datetime:new Date(j.unlock*1000).toISOString()},stamp(j.unlock))),
        canStop ? h("small",null,listing) : null,
        typeof j.warning === "string" && j.warning ? h("small",{role:"status"},icon("alert")," ",j.warning) : null),
      group(j.return_depth>=6?button("Recheck return",{small:true,on:async()=>{
          await call({op:"recheck",txid});await refresh();
        }}):null,canStop?button("Stop auto-list",{small:true,on:stop}):null,button("Save another copy",{small:true,on:backup}),
        button("Details",{small:true,on:()=>openModal({title:"Lock and return",body:[
          note(status),note(listing),field("Deposit ID",hashbox(txid,"Copy")),
          j.side==="sell"&&plain(j.owner_path)?field("Owner key path",hashbox(j.owner_path,"Copy")):null,field("Return ID",hashbox(j.refund,"Copy")),
          j.quote?field("Quote ID",hashbox(j.quote,"Copy")):null,
          note("The network clock controls maturity. Reopen and unlock this wallet to resume checks after an outage.")
        ],actions:[button("Done",{on:closeModal})]})})));
  }
  function update(list) {
    if (!selected()) return;
    if (!Array.isArray(list) || !list.every(validJob)) {
      jobs.replaceChildren(note("Could not verify lock status. Check the original wallet before taking action."));
      return;
    }
    jobs.replaceChildren(...(list.length ? list.map(jobRow) : [note("No returns tracked in this wallet.")]));
  }
  return {root,update};
}
