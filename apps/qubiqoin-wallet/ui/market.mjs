import { fundingPanel } from "./funding.mjs";
import { createExchangeTerminal } from "./exchange-terminal.js";
import { marketSnapshot, action, allowed, decimal, fresh, idOK, lookupId, mine, now, parseUnits, sameRow } from "./market-model.mjs";
import { readFx, btc, usdLimit } from "./market-math.mjs";

const stamp = t => new Date(t * 1000).toLocaleString();
const brief = id => id.slice(0, 8) + "…" + id.slice(-8);
const terms = row => decimal(row.qbq_qubits) + " QBQ for " + decimal(row.btc_sats) + " BTC";
const closed = row => row.state === "cancelled" || row.state === "expired" || row.expires <= now();

// Mainnet v1 has no funded offer protocol. Legacy rows can be inspected
// or withdrawn by a participant. They never affect either account balance.
export function marketPanel(c, wallet, visible, onFx, bitcoinBalance, invalidateBitcoin) {
  const {h, api, button, field, hashbox, notice, icon, paired, state, openModal, closeModal} = c;
  const note = text => h("p",{class:"muted",text});
  const group = (...kids) => h("div",{class:"cluster"},kids);
  const ui = cls => h("div",{class:cls});
  let disposed=false, busy=false, fetching=false, next=0, retryRefresh=false;
  let snapshot=null, owner=null, pending=null, fx=null, mineOnly=!paired, limit=20;
  const alive = () => !disposed && state()?.unlocked && state().active===wallet && !state().app.devnet;
  const quoteNow = () => readFx(fx);
  const call = async (op,data={}) => {
    if(!alive()) throw new Error("Unlock the selected wallet.");
    const result = await api("/api/market/"+op,{...data,wallet});
    if(!alive()) throw new Error("The active wallet changed.");
    return result;
  };
  const canCancel = row => alive() && !paired && fresh(snapshot) &&
    sameRow(row,snapshot.all.get(row.id)) && allowed("cancel",row,owner);
  const status = h("small",{role:"status",text:"Checking the archive…"});
  const accounts=ui("exchange-accounts"), shortcuts=ui("swap-shortcuts"), rows=ui("archive-rows");
  const receipt = h("div",{class:"stack-sm","aria-live":"polite"});
  const search = h("input",{type:"search",placeholder:"Request ID or link",maxlength:144,
    "aria-label":"Search request archive",autocomplete:"off",spellcheck:"false",
    on:{input:()=>{limit=20;paint();}}});
  const tabs = paired ? [] : ["Mine","All"].map((label,index)=>h("button",{type:"button",text:label,
    on:{click:()=>{mineOnly=index===0;limit=20;paint();}}}));
  const locked=paired?null:lockedBook(c,wallet,alive,quoteNow,bitcoinBalance,invalidateBitcoin);
  const root = h("div",{class:"stack public-market",id:"market-archive"},accounts,locked?.root,
    h("details",{class:"xt-legacy",open:paired},h("summary",null,icon("history"),"Request archive",h("small",null,"Earlier requests · Cancellations only")),
    h("div",{class:"archive-layout"},
      h("section",{class:"card archive-card"},
        h("div",{class:"card-head"},h("h2",null,icon("history"),"Request archive"),
          group(status,button("Refresh",{small:true,icon:"refresh",on:()=>refresh(true)}))),
        h("div",{class:"archive-filters"},paired?null:h("div",{class:"seg",role:"group","aria-label":"Show requests"},tabs),search),
        receipt,rows),
      h("div",{class:"stack"},shortcuts,
        h("div",{class:"card archive-guide"},
          h("h3",null,icon("security"),"Cancellations only"),
          note("These archived requests never locked QBQ or Bitcoin."),
          note("Either participant can cancel before expiry. This publishes a signature and moves no funds."),
          paired?note("Use the desktop wallet to cancel."):null,
          button("Bitcoin account",{icon:"btc",on:()=>c.go("bitcoin")}))))));

  function details(row) {
    if(!alive())return;
    const proof = ui("stack-sm");
    const verify = button("Check signatures",{small:true,icon:"security",on:async()=>{
      proof.replaceChildren(note("Checking the signed record…"));
      try {
        const result = await call("verify",{id:row.id});
        if(!result.verified_signatures || result.settlement!==false ||
            !sameRow(row,{...result,updated:row.updated}))throw new Error();
        proof.replaceChildren(notice("ok","Signatures verified","The signed record matches these archived terms."));
      } catch {
        if(alive())proof.replaceChildren(notice("warn","Could not verify this record","Refresh the archive and try again."));
      }
    }});
    openModal({title:"Archived request",body:[
      h("strong",null,terms(row)),
      note("Created "+stamp(row.created)+" · Expiry "+stamp(row.expires)),
      field("Request ID",hashbox(row.id,"Copy ID")),
      field("Maker",hashbox(row.maker,"Copy maker")),
      row.taker?field("Participant",hashbox(row.taker,"Copy participant")):null,
      note("These historical terms never held funds. Do not pay anyone to release or refund a request."),
      paired?null:verify,proof
    ],actions:[button("Done",{on:closeModal})]});
  }

  function paint() {
    if(!alive())return;
    tabs.forEach((tab,i)=>tab.setAttribute("aria-pressed",String(mineOnly===(i===0))));
    if(!fresh(snapshot)){
      status.textContent=fetching?"Checking the archive…":"Archive unavailable";
      rows.replaceChildren(note(fetching?"Loading records…":"A current archive is required to cancel. Account tools remain available."));
      return;
    }
    status.textContent="Updated "+new Date(snapshot.time*1000).toLocaleTimeString();
    const query=lookupId(search.value)||search.value.trim().toLowerCase();
    const records=[...snapshot.all.values()].filter(r=>(!mineOnly||mine(r,owner))&&r.id.includes(query))
      .sort((a,b)=>Number(closed(a))-Number(closed(b))||b.updated-a.updated);
    const children=records.slice(0,limit).map(row=>{
      const label=row.state==="cancelled"?"Cancelled":closed(row)?"Expired":row.state==="matched"?"Previously matched":"Archived";
      return h("div",{class:"archive-row",data:{request:row.id}},
        h("div",null,h("b",null,brief(row.id)),h("small",null,
          (mine(row,owner)?"Your record · ":"")+"Created "+stamp(row.created))),
        h("span",{class:"archive-label"},label),
        group(button("Details",{small:true,on:()=>details(row)}),
          canCancel(row)?button("Cancel request",{small:true,disabled:busy||!!pending,on:()=>review(row)}):null));
    });
    if(!records.length)children.push(h("div",{class:"empty archive-empty"},icon("history"),
      h("b",null,query?"No matching records":mineOnly?"No requests for this wallet":"No archived requests"),
      note(query?"Check the ID or clear the search.":"The relay retains records for up to 24 hours after expiry.")));
    if(records.length>limit)children.push(button("Show more",{small:true,on:()=>{limit+=20;paint();}}));
    rows.replaceChildren(...children);
  }

  // Retain only the opaque native ticket. A lost receipt must never cause
  // another signing request or retry of a different cancellation.
  const late = event => now()-event.action.created>90 || event.action.expires<=now();
  function retry() {
    if(!pending||!alive())return;
    const event=pending, expired=late(event);
    receipt.replaceChildren(notice("warn","Receipt not confirmed",
      expired?"The signature expired. Refresh the archive to check the result.":"Retry this signed cancellation or check its status in the archive.",
      group(expired?null:button("Retry cancellation",{small:true,on:async()=>{
        if(busy||pending!==event||!alive())return;
        if(late(event)){retry();return;}
        busy=true;
        try{await post(event);}
        finally{busy=false;paint();}
      }}),button("Dismiss",{small:true,on:()=>{
        if(!busy && pending===event){pending=null;receipt.replaceChildren();paint();}
      }}))));
  }
  async function post(event) {
    pending=event;
    receipt.replaceChildren(note("Submitting cancellation…"));
    try {
      const response=await call("post",{event});
      if(!response.ok||response.request_id!==event.action.id)throw new Error("Check the cancellation receipt.");
    } catch(error) {
      retry();
      throw error;
    }
    pending=null;
    receipt.replaceChildren(notice("ok","Request cancelled","No funds moved.",hashbox(event.action.id,"Copy ID")));
    snapshot=null;
    await refresh(true);
  }
  async function review(row) {
    if(busy||pending)return;
    if(!canCancel(row))throw new Error("Refresh the archive and check the expiry.");
    busy=true;
    try {
      const intent=action("cancel",row);
      const record=await call("review",{action:intent});
      if(!canCancel(row)||record.owner!==owner||record.maker!==row.maker||
          !Object.keys(intent).every(k=>k==="nonce"||intent[k]===record.action[k])){
        await call("discard",{token:record.token});
        throw new Error("The record changed. Refresh the archive.");
      }
      let approved=false;
      const pass=h("input",{type:"password",autocomplete:"off",maxlength:1024});
      openModal({title:"Cancel request",body:[
        h("strong",null,terms(row)),field("Request ID",hashbox(row.id,"Copy ID")),
        notice("info","Public cancellation","Your signature will be public. This request held no funds. Cancelling sends no payment."),
        field("Wallet password",pass)
      ],actions:[button("Back",{on:closeModal}),button("Sign cancellation",{kind:"btn-primary",on:async()=>{
        if(approved||busy||pending)return;
        if(!pass.value)throw new Error("Enter your wallet password.");
        if(!canCancel(row))throw new Error("The record changed or expired.");
        approved=true;
        busy=true;
        const credentials={token:record.token,confirmed:true,password:pass.value};
        pass.value="";
        closeModal();
        receipt.replaceChildren(note("Signing cancellation…"));
        try {
          const result=await call("sign",credentials);
          credentials.password="";
          if(!Object.keys(record.action).every(k=>record.action[k]===result.event?.action?.[k]))
            throw new Error("The cancellation changed. Review it again.");
          await post(result.event);
        }catch(error){
          if(!pending&&alive())receipt.replaceChildren();
          throw error;
        }finally{credentials.password="";busy=false;paint();}
      }})],onClose:()=>{
        pass.value="";
        if(!approved&&alive())call("discard",{token:record.token}).catch(()=>{});
      }});
    }finally{busy=false;}
  }
  async function refresh(immediate=false) {
    if(!alive())return;
    if(fetching){retryRefresh ||= immediate;return;}
    if(!visible()||document.hidden){if(immediate)next=0;return;}
    fetching=true;
    try {
      const data=marketSnapshot(await call("feed"));
      if(!fresh(data))throw new Error("Stale archive.");
      if(!owner&&!paired){
        const who=await call("identity");
        if(!idOK(who.owner))throw new Error("Invalid market ID.");
        owner=who.owner;
      }
      snapshot=data;
      fx=readFx(data.fx);
    }catch{snapshot=null;fx=null;}
    finally{
      fetching=false;
      if(alive()){
        next=Date.now()+15000;
        onFx(fx);
        paint();
        if(retryRefresh){retryRefresh=false;void refresh();}
      }
    }
  }
  function tick(){
    if(!alive()||!visible()||document.hidden)return;
    if(fx&&!quoteNow()){fx=null;onFx(null);}
    locked?.tick();
    if(snapshot&&!fresh(snapshot)){snapshot=null;paint();}
    if(pending&&!busy&&late(pending))retry();
    if(Date.now()>=next)void refresh();
  }
  return {root,accounts,shortcuts,tick,quoteNow,dispose(){
    disposed=true;locked?.dispose();owner=null;snapshot=null;pending=null;fx=null;root.replaceChildren();
  }};
}

// A V2 quote names one already locked output. Both the review and the
// signature stay bound to the selected wallet's unlock session.
const quoteFields=["side","owner","txid","vout","qbq_qubits","btc_sats","created","expires","unlock"];
const sameQuote=(a,b)=>!!a&&!!b&&quoteFields.every(k=>a[k]===b[k]);
const outpoint=o=>o.txid+":"+o.vout;
const validTerms=o=>idOK(o?.id)&&idOK(o.txid)&&Number.isSafeInteger(o.vout)&&o.vout>=0&&o.vout<4294967295&&
  (o.side==="sell"?idOK(o.owner)&&o.unlock-o.created>=49*86400:o.side==="buy"&&/^0[23][0-9a-f]{64}$/.test(o.owner))&&
  [o.qbq_qubits,o.btc_sats,o.created,o.expires,o.unlock].every(n=>Number.isSafeInteger(n)&&n<=2100000000000000)&&
  o.qbq_qubits>=100000&&o.btc_sats>=2000&&o.created>=500000000&&o.expires-o.created>=600&&
  o.expires-o.created<=2592000&&o.unlock>o.expires&&o.unlock<=4102444800;
function lockedData(raw){
  const ids=new Set(),points=new Set();
  const check=ok=>{if(!ok)throw new Error("Invalid quote data.");};
  check(raw?.version===2 && raw.pair==="QBQ/BTC" && raw.mode==="locked_quotes" && raw.network==="mainnet" &&
    raw.settlement===false && typeof raw.btc_ready==="boolean" && typeof raw.qbq_ready==="boolean" &&
    Number.isSafeInteger(raw.time) && fresh(raw) && Array.isArray(raw.quotes) && raw.quotes.length<=1024 &&
    Array.isArray(raw.deposits) && Array.isArray(raw.owned));
  for(const q of raw.quotes){
    check(raw.qbq_ready&&raw.btc_ready&&validTerms(q)&&q.created<=raw.time&&q.expires>raw.time&&
      Number.isSafeInteger(q.checked_at)&&q.checked_at<=raw.time&&raw.time-q.checked_at<=25&&
      Number.isSafeInteger(q.confirmations)&&q.confirmations>=6&&!ids.has(q.id)&&!points.has(q.side+outpoint(q)));
    ids.add(q.id);points.add(q.side+outpoint(q));
  }
  check(raw.owned.every(q=>validTerms(q)&&(!ids.has(q.id)||sameQuote(q,raw.quotes.find(r=>r.id===q.id)))));
  check(raw.deposits.every(d=>idOK(d?.txid)&&idOK(d.owner)&&Number.isSafeInteger(d.vout)&&d.vout>=0&&
    Number.isSafeInteger(d.qbq_qubits)&&d.qbq_qubits>0&&Number.isSafeInteger(d.unlock)&&d.confirmations>=6));
  return raw;
}

function lockedBook(c,wallet,alive,quoteNow,bitcoinBalance,invalidateBitcoin){
  const {h,api,button,field,hashbox,notice,icon,openModal,closeModal}=c;
  const note=text=>h("p",{class:"muted",text});
  const personal=h("div",{class:"lq-personal"});
  const receipt=h("div",{"aria-live":"polite"});
  const terminal=createExchangeTerminal({onInspect:inspect,onRefresh:reload});
  const recovery=h("div",{"aria-live":"polite"});
  let balanceMaxQBQ=null,fundingSeq=0;
  const funding=fundingPanel(c,wallet,alive,()=>{
    if(!alive())return;
    invalidateBitcoin?.();
    balanceMaxQBQ=null;
    void updateLocks();
    void reload();
  });
  async function updateLocks(){
    const seq=++fundingSeq;
    try{
      const result=await api("/api/market/funding",{op:"status",wallet});
      if(!alive()||seq!==fundingSeq)return;
      balanceMaxQBQ=Number.isSafeInteger(result.max_qbq)&&result.max_qbq>=0?result.max_qbq:null;
      funding.update(result.jobs);
      recovery.replaceChildren();
      if(result.unreadable)recovery.append(notice("warn","Recovery file unavailable","Keep your original backup. A saved return could not be read."));
    }catch{
      if(!alive()||seq!==fundingSeq)return;
      balanceMaxQBQ=null;
      recovery.replaceChildren(note("Could not refresh deposit status. Check your recovery files before retrying."));
    }
    paint(true);
  }
  const showReturns=()=>{
    closeModal();
    funding.root.scrollIntoView({block:"center"});
    funding.root.focus({preventScroll:true});
  };
  funding.root.tabIndex=-1;
  const manage=button("List existing lock",{small:true,disabled:true,on:()=>list({side:eligible().length?"sell":"buy",ttl:86400})});
  const header=h("div",{class:"lq-banner"},icon("lock"),
    h("div",null,h("strong",null,"Quotes only · Trading unavailable"),
      h("small",null,"These deposits can only return to their owners. Do not send payment for a quote.")),
    button("Locks and returns",{small:true,on:showReturns}));
  const tools=h("details",{class:"lq-existing"},h("summary",null,"Existing deposits"),
    h("div",{class:"lq-own"},note("Only list a deposit you already control. This publishes a quote without trading."),manage));
  const root=h("section",{class:"locked-book","aria-label":"Locked quotes"},header,terminal.root,funding.root,recovery,personal,tools,receipt);
  let data=null,own=[],received=0,next=0,busy=false,loading=false,epoch=0,started=false,rendered="";
  const boardTime=()=>data?data.time+Math.floor((performance.now()-received)/1000):0;
  const ready=()=>data?.qbq_ready&&data.btc_ready&&fresh(data)&&boardTime()-data.time<=25;
  const active=()=>ready()?data.quotes.filter(o=>boardTime()-o.checked_at<=25&&o.expires>Math.max(now(),boardTime())):[];
  const mineId=id=>own.some(q=>q.id===id);
  const eligible=()=>ready()?data.deposits.filter(d=>d.unlock-now()>=49*86400&&d.qbq_qubits>=100000&&d.qbq_qubits<=2100000000000000):[];
  const route=async body=>{
    if(!alive())throw new Error("Unlock the selected wallet.");
    const reply=await api("/api/market/locked/submit",{...body,wallet});
    if(!alive())throw new Error("The active wallet changed.");
    return reply;
  };
  function paint(force=false){
    if(!alive())return;
    const rows=active(),fx=quoteNow();
    own=own.filter(q=>q.expires>now());
    const balance=c.state()?.wallet?.balance;
    const bitcoin=bitcoinBalance?.();
    const balanceQBQ=balance?.spendable??balance?.available??null, balanceBTC=bitcoin?.sats??null;
    const balanceMaxBTC=bitcoin?.maxLock??null;
    const key=[ready(),data?.time,rows.map(o=>o.id),own.map(o=>o.id),busy,loading,fx?.at,eligible().length,balanceQBQ,balanceBTC,balanceMaxBTC,balanceMaxQBQ].join("|");
    if(rendered===key&&!force)return;
    rendered=key;
    const online=ready();
    const live=data&&fresh(data)&&boardTime()-data.time<=25;
    terminal.update({rows,ready:online,time:data?.time??0,fxCents:fx?.cents??null,
      qbqReady:live&&data.qbq_ready,btcReady:live&&data.btc_ready,
      busy:busy||loading,owned:own,balanceQBQ,balanceBTC,balanceMaxQBQ,balanceMaxBTC});
    manage.disabled=!online||busy||loading;
    personal.replaceChildren();
    if(own.length)personal.append(h("h3",null,"Your quotes"),...own.map(o=>h("div",{class:"lq-own"},
      h("div",null,h("strong",null,(o.side==="sell"?"Sell · ":"Buy · ")+terms(o)),h("small",null,brief(o.id)+" · "+
        (rows.some(r=>r.id===o.id)?"Listed":"Status unconfirmed")+" · Expires "+stamp(o.expires))),
      button("Cancel quote",{small:true,disabled:busy,on:()=>review({kind:"cancel",id:o.id},o)}))));
  }
  async function reload(){
    if(!alive()||loading||busy)return;
    const seq=epoch;
    void updateLocks();
    loading=true;
    try{
      const result=lockedData(await api("/api/market/locked?wallet="+encodeURIComponent(wallet)));
      if(!alive()||epoch!==seq)return;
      data=result;received=performance.now();own=result.owned;
    }catch{if(epoch===seq)data=null;}
    finally{
      loading=false;next=epoch===seq?Date.now()+12000:0;
      if(alive())paint(true);
    }
  }
  function describe(q){
    return [h("strong",null,(q.side==="sell"?"Sell ":"Buy ")+terms(q)),
      note("Expires "+stamp(q.expires)+" · Time lock opens "+stamp(q.unlock)),
      field("Quote ID",hashbox(q.id,"Copy quote ID")),field("Locked output",hashbox(outpoint(q),"Copy output")),
      field(q.side==="buy"?"Bitcoin public key":"QBQ key ID",hashbox(q.owner,"Copy owner"))];
  }
  function inspect(q){
    const row=alive()&&active().find(item=>item.id===q.id&&sameQuote(item,q));
    if(!row)return;
    const ownSide=mineId(row.id),ask=row.side==="sell";
    const label=ask?"Seller":"Buyer",asset=ask?"QBQ":"BTC";
    const line=(k,v)=>h("div",{class:"row"},h("span",null,k),h("b",null,v));
    const at=t=>new Date(t*1000).toISOString().slice(0,19).replace("T"," ")+" UTC";
    const detail=h("details",{class:"lock-details"},h("summary",null,"Transaction and ownership"),
      h("div",{class:"stack-sm"},...describe(row).slice(2),note("Last checked "+at(row.checked_at))));
    openModal({title:ownSide?"Your deposit":ask?"Ask · View only":"Bid · View only",body:[
      h("div",{class:"lock-summary"},
        h("span",{class:"muted"},label+"’s deposit · "+row.confirmations+" confirmations"),
        h("strong",null,decimal(ask?row.qbq_qubits:row.btc_sats)+" "+asset),
        line("Requested",decimal(ask?row.btc_sats:row.qbq_qubits)+(ask?" BTC":" QBQ")),
        line("Listing ends",at(row.expires)),line("Earliest owner return",at(row.unlock))),
      ownSide?notice("info","Your lock stays in place","Cancellation removes the listing only. Check Locks and returns for your saved return. An external deposit requires its original recovery method."):
        notice("warn","This quote cannot be traded","Only the "+label.toLowerCase()+" can spend the "+asset+" after the lock expires. Do not send "+(ask?"BTC":"QBQ")+" for this quote. Viewing it leaves your balance unchanged."),
      detail],
      actions:[ownSide?button("Review cancellation",{on:()=>review({kind:"cancel",id:row.id},row)}):null,
        ownSide?button("Locks and returns",{kind:"btn-primary",on:showReturns}):button("Done",{kind:"btn-primary",on:closeModal})].filter(Boolean)});
  }

  function list(draft){
    if(!alive()||!ready()||busy)return;
    const choices=eligible(),fx=quoteNow();
    const saleDraft=draft.side==="sell";
    const matching=choices.findIndex(d=>d.qbq_qubits===draft.qbq_qubits);
    if(saleDraft&&(!choices.length||(draft.qbq_qubits&&matching<0))){
      openModal({title:"No matching QBQ lock",body:[
        note("Selling requires an existing, backed-up timestamp lock for the entire amount, six confirmations and at least 49 days remaining. A normal balance or a height-based Vault cannot be listed."),
        note("New deposits and trading are unavailable.")],
        actions:[button("Back",{on:closeModal})]});
      return;
    }
    const select=pairs=>h("select",null,pairs.map(([v,t])=>h("option",{value:v,text:t})));
    const side=select([...(choices.length?[["sell","Sell · QBQ contract"]]:[]),["buy","Buy · Bitcoin time lock"]]);
    const deposit=select(choices.map((d,i)=>[String(i),decimal(d.qbq_qubits)+" QBQ · "+brief(d.txid)+":"+d.vout]));
    const input=mode=>h("input",{type:"text",inputmode:mode,autocomplete:"off",spellcheck:"false",maxlength:mode==="text"?64:20});
    const tx=input("text"),index=input("numeric"),lockTime=input("numeric"),quantity=input("decimal"),amount=input("decimal");
    const currency=select(fx?[["btc","BTC"],["usd","USD equivalent"]]:[["btc","BTC"]]);
    const ttl=select([[3600,"1 hour"],[86400,"24 hours"],[604800,"7 days"],[2592000,"30 days"]]);
    const constraints=h("div",{class:"stack-sm"});
    const update=()=>{
      amount.value="";currency.value="btc";quantity.value="";
      if(side.value==="sell"){
        const d=choices[Number(deposit.value)];
        constraints.replaceChildren(field("Confirmed QBQ output",deposit),
          note("Full output · "+d.confirmations+" confirmations · Locked until "+stamp(d.unlock)),field("Quote currency",currency));
      }else{
        constraints.replaceChildren(note("Only an existing Bitcoin P2WSH time lock with six confirmations and this wallet’s key qualifies. Keep the original script and recovery software for externally created locks. Do not create a new deposit."),
          field("Bitcoin transaction ID",tx),field("Output index",index),field("Lock time (Unix seconds)",lockTime),
          field("Requested QBQ",quantity));
      }
    };
    side.addEventListener("change",update);deposit.addEventListener("change",update);update();
    side.value=draft.side;
    if(saleDraft&&matching>=0)deposit.value=String(matching);
    update();
    ttl.value=String(draft.ttl);
    if(draft.btc_sats)amount.value=btc(draft.btc_sats);
    if(!saleDraft&&draft.qbq_qubits)quantity.value=btc(draft.qbq_qubits);
    const cost=field("Total BTC",amount);
    const label=()=>{cost.querySelector("label").textContent=side.value==="buy"?"Exact locked BTC":currency.value==="usd"?"Requested USD equivalent":"Requested BTC";};
    currency.addEventListener("change",()=>{amount.value="";label();});side.addEventListener("change",label);deposit.addEventListener("change",label);label();
    const parseIntField=node=>/^\d{1,10}$/.test(node.value.trim())?Number(node.value.trim()):null;
    const prepare=async()=>{
      if(!ready())throw new Error("Refresh the deposit checks before listing.");
      const sale=side.value==="sell",d=choices[Number(deposit.value)];
      const point=sale?d:{txid:tx.value.trim().toLowerCase(),vout:parseIntField(index),unlock:parseIntField(lockTime),qbq_qubits:parseUnits(quantity.value,100000)};
      if(!idOK(point.txid)||point.vout===null||point.vout>=4294967295||!point.unlock||point.unlock<=now()+Number(ttl.value))
        throw new Error("Check the output and choose an expiry before the lock opens.");
      if(sale&&!eligible().some(x=>outpoint(x)===outpoint(point)&&x.owner===point.owner))throw new Error("The output is no longer eligible.");
      const total=sale&&currency.value==="usd"?usdLimit(amount.value,readFx(fx)):parseUnits(amount.value,2000);
      if(!point.qbq_qubits||!total||total<2000)throw new Error("Minimum 0.001 QBQ and 0.00002000 BTC. Use up to eight decimal places and a current conversion rate.");
      const {txid,vout,unlock,qbq_qubits}=point;
      await review({kind:"list",side:side.value,txid,vout,unlock,qbq_qubits,btc_sats:total,ttl:Number(ttl.value)});
    };
    openModal({title:"List an existing lock",body:[
      choices.length?null:note("No eligible QBQ output found. Sale quotes require a backed-up, single-owner time lock with six confirmations and at least 49 days left."),
      field("Quote type",side),constraints,cost,field("Expires in",ttl),
      note("The relay checks the exact output before listing. No new lock or payment is created.")],
      actions:[button("Back",{on:closeModal}),button("Review quote",{kind:"btn-primary",on:prepare})]});
  }
  async function review(form,expected){
    if(!alive()||busy)return;
    if(!["cancel","list"].includes(form.kind))throw new Error("This quote cannot be traded.");
    if(form.kind!=="cancel"&&!ready())throw new Error("Refresh the deposit checks.");
    busy=true;paint();
    try{
      const record=await route({op:"review",...form});
      const {intent,token,id}=record,o=intent?.terms;
      const discard=()=>route({op:"discard",token}).catch(()=>{});
      if(!idOK(token)||!validTerms({...o,id})||intent?.version!==2||intent.kind!==form.kind||
        intent.counter!==""||(expected?(!sameQuote(o,expected)||id!==expected.id):
        (!["txid","vout","side","unlock","qbq_qubits","btc_sats"].every(k=>o[k]===form[k])||o.expires-o.created!==form.ttl))){
        await discard();throw new Error("The quote changed. Review again.");
      }
      const {kind}=intent,cancel=kind==="cancel";
      let approved=false;
      const pass=h("input",{type:"password",autocomplete:"off",maxlength:1024});
      const submit=async()=>{
        if(approved||busy||!alive())return;
        if(!pass.value)throw new Error("Enter your wallet password.");
        if(o.expires<=now()||(!cancel&&!ready()))throw new Error("The quote or deposit checks have expired.");
        approved=true;busy=true;epoch++;
        const auth={op:"confirm",token,confirmed:true,password:pass.value};
        pass.value="";closeModal();paint();
        receipt.replaceChildren(note("Signing and checking the relay receipt…"));
        try{
          const result=await route(auth);
          if(result.ok!==true||result.id!==id||result.kind!==kind||result.settlement!==false)
            throw new Error("Check the quote status before retrying.");
          data=null;
          if(cancel)own=own.filter(q=>q.id!==id);
          receipt.replaceChildren(notice("ok",cancel?"Quote cancelled":"Quote listed",
            "No payment was sent. Time locks remain unchanged.",hashbox(id,"Copy quote ID")));
        }catch(error){
          if(alive())receipt.replaceChildren(notice("warn","No confirmed update",error.message));
        }finally{
          auth.password="";busy=false;
          if(alive()){paint(true);await reload();}
        }
      };
      openModal({title:cancel?"Cancel locked quote":"Review locked quote",
        body:[...describe({...o,id}),
          notice("info",cancel?"Remove this listing":"Public ownership proof",
            "Signing reveals your public key and output. "+(o.side==="buy"&&!cancel?"Bitcoin output checks use mempool.space and Blockstream. ":"")+
            "No funds move. Only the original time lock controls release."),field("Wallet password",pass)],
        actions:[button("Back",{on:closeModal}),button(cancel?"Sign and cancel":"Sign and list",{kind:"btn-primary",on:submit})],
        onClose:()=>{pass.value="";if(!approved&&alive())void discard();}});
    }finally{busy=false;paint();}
  }
  return {root,tick(){
    if(!started){started=true;paint(true);}
    if(Date.now()>=next&&!loading&&!busy)void reload();
    paint();
  },dispose(){epoch++;data=null;own=[];terminal.dispose();root.replaceChildren();}};
}
