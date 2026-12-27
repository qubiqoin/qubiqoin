import { REQUEST_HOURS, requestLifetime, marketSnapshot, action, allowed, book, decimal, fresh, idOK, link, lookupId, mine, now, parseUnits, sameRow } from "./market-model.mjs";
import { plan, atRequestRate, btc as coins, usd, unitUsd, readFx, usdLimit, usdBudget } from "./market-math.mjs";
import { createMarketChart } from "./exchange-chart.js";

import { bitcoinRate, percentOf, bitcoinToUsd, usdToBitcoin, splitLots, availability } from "./order-tools.js";
const rate = r => bitcoinRate(r.btc_sats,r.qbq_qubits);
const stamp = t => new Date(t * 1000).toLocaleString();
const brief = id => id.slice(0, 7) + "…" + id.slice(-6);
const labels = { publish:"Publish request", match:"Match request", cancel:"Cancel request" };
const amount = r => decimal(r.qbq_qubits) + " QBQ for " + decimal(r.btc_sats) + " BTC";
const opposite = side => side === "buy" ? "sell" : "buy";

export function marketPanel(c, wallet, visible, onFx, btcBalance=()=>null) {
  const {h, api, button, field, hashbox, notice, icon, paired, state, openModal, closeModal} = c;
  const group = (...kids) => h("div",{class:"cluster"},kids);
  const note = text => h("p",{class:"muted",text});
  const block = (title, ic, ...kids) => h("div",{class:"card public-card"},h("h3",null,icon(ic),title),kids);
  const metric = (name,value,caption) => h("div",{class:"market-metric"},h("small",null,name),h("strong",null,value),h("small",null,caption));
  const input = (placeholder,type="text") => h("input",{placeholder,type,spellcheck:"false",autocomplete:"off"});
  const primary = (title, on, ic, disabled=false) => button(title,{on,icon:ic,kind:"btn-primary",disabled});
  const ui = cls => h("div",{class:cls});
  const status = ui("cluster"), nav = ui("cluster public-nav"), summary = ui("public-tape");
  const body = ui("stack"), receipt = ui("stack-sm");
  const accounts=ui("exchange-accounts"),quickAccounts=ui("exchange-accounts"),shortcuts=ui("swap-shortcuts");
  const root = h("div",{class:"stack public-market"},accounts,summary,
    h("div",{class:"public-heading"},nav,status),receipt,body);
  let page="Requests",disposed=false,owner=null,busy=false,snapshot=null,offline=false,next=0,fetching=false;
  let pending=null, filter="All", limit=20, onlineOnly=true;
  let sharing=false, pulseDue=0, pulseBusy=false, expiresOnline=Infinity;
  let sharingRevision=0, pulseFailed=false, pulseTimer=null;
  const presence=r=>availability(r,snapshot?.time);
  const available=r=>presence(r)!=="Offline"&&(!onlineOnly||presence(r)==="Online");
  const actionable=()=>live()?snapshot.requests.filter(available):[];
  const matchable=r=>allowed("match",r,owner)&&available(snapshot?.all.get(r.id)??r);
  const alive = () => !disposed && state()?.unlocked && state().active===wallet && !state().app.devnet;
  const live = () => !offline && fresh(snapshot);
  const authorized = () => alive() && live() && idOK(owner) && !paired && !busy && !pending;
  const call = async (op,data={}) => {
    if(!alive()) throw new Error("Unlock the selected wallet.");
    const result=await api("/api/market/"+op,{...data,wallet});
    if(!alive()) throw new Error("The active wallet changed.");
    return result;
  };
  let fx=null;
  const quoteNow=()=>readFx(fx);
  function estimates(row){
    const x=quoteNow();
    return !x?"":" · ≈ "+unitUsd(row,x)+" / QBQ · ≈ "+usd(row.btc_sats,x)+" total at "+new Date(x.at*1000).toLocaleTimeString();
  }
  const fullSummary=ui("public-tape"),fullStatus=ui("cluster");
  function ticker(target,actions,good,asks,bids){
    const x=quoteNow();
    const top=(label,list)=>metric(label,list.length?(x?unitUsd(list[0],x):rate(list[0])+" BTC"):"—",
      list.length?(x?rate(list[0])+" BTC / QBQ":"per QBQ"):good?"No open requests":"Awaiting data");
    const stamp=x?new Date(x.at*1000).toLocaleTimeString():"";
    const bitcoin=metric("Bitcoin / USD",x?usd(100000000,x):"—",
      x?x.sources.length+" sources · "+stamp:"Awaiting fresh rates");
    bitcoin.title=x?"Estimate via the market relay · "+x.sources.join(" · ")+" · "+stamp:
      "The relay needs two current BTC/USD prices within 2%. Signed amounts always use QBQ and BTC.";
    target.replaceChildren(metric("QBQ / BTC","—",good?"No verified trades":"Awaiting data"),
      top("Best sell request",asks),top("Best buy request",bids),bitcoin);
    actions.replaceChildren(c.pill(good?"ok":offline?"warn":"",good?"Live · "+new Date(snapshot.time*1000).toLocaleTimeString():offline?"Reconnecting":"Connecting"));
  }
  const tabs = ["Requests","Activity","Settlement & refunds"];
  function show(name) {
    page=name;
    limit=20;
    nav.replaceChildren(...tabs.map(tab=> {
      const btn=button(tab,{small:true,kind:tab===page?"btn-primary":"",on:()=>show(tab)});
      btn.setAttribute("aria-pressed",String(tab===page));
      return btn;
    }));
    paint();
  }
  const look=input("Request ID, link or draft");
  look.title="Find a public request or paste a QBQ/BTC draft from Exchanger.";
  look.maxLength=180;
  look.setAttribute("aria-label","Request ID or public link");
  const find=button("Find",{on:async()=>{
    // Plain text only. Import amounts into an unsigned form, never a URL,
    // recipient, signature or command. Review remains a separate user action.
    const draft=/^QBQ\/BTC (buy|sell) ([0-9.]{1,17}) QBQ for ([0-9.]{1,17}) BTC ([1-9][0-9]{0,2})h(?: x([234]))?$/.exec(look.value.trim());
    if(draft&&!paired){
      const qty=parseUnits(draft[2],100000), sats=parseUnits(draft[3],2000);
      if(!requestLifetime(draft[4]))throw new Error("Choose a supported expiry between 1 hour and 30 days.");
      if(!qty||!sats||draft[5]&&(draft[1]!=="sell"||!splitLots(qty,sats,Number(draft[5]))))throw new Error("Check the two totals in your draft.");
      if(q.value||btc.value){
        if(!await c.confirmModal({title:"Replace this draft?",text:"The current QBQ and BTC amounts will be replaced.",ok:"Replace"}))return;
      }
      if(!alive())return;
      q.value=coins(qty); btc.value=coins(sats); ttl.value=draft[4]; lots.value=draft[5]||"1";
      resetEntry();setSide(draft[1]); look.value=""; ticketMode="Trade"; show("Requests"); q.focus();
      c.toast("Draft loaded. Check the side, amounts and expiry before signing.");
      return;
    }
    const row=snapshot?.all.get(lookupId(look.value));
    if(!row || !live())throw new Error("No current record. Check the request ID or wait for the next update.");
    details(row);
  }});
  const search=h("div",{class:"public-search"},look,find);
  // A range and presets share the same integer sizing path. A moving
  // balance can update the meter but never changes a draft in the background.
  function sizing(label,apply){
    const range=h("input",{type:"range",min:0,max:100,step:1,value:0,"aria-label":label});
    const readout=h("output",null,"0%");
    const max=h("button",{type:"button",class:"qt-max",title:label+" · 100%",on:{click:()=>apply(100)}},"Max");
    const steps=[10,30,50,75,100];
    const presets=steps.map(p=>h("button",{type:"button",on:{click:()=>apply(p)}},p+"%"));
    range.addEventListener("input",()=>apply(Number(range.value)));
    const root=h("div",{class:"qt-scale"},h("div",null,range,readout),h("div",{class:"qt-steps"},presets));
    function update(cap,value){
      const enabled=!!percentOf(cap,100);
      const percent=!enabled||!value?0:Math.min(100,Number((BigInt(value)*100n+BigInt(cap)/2n)/BigInt(cap)));
      range.disabled=max.disabled=!enabled;
      range.value=String(percent);
      readout.textContent=enabled&&value>cap?">100%":percent+"%";
      range.setAttribute("aria-valuetext",readout.textContent);
      range.parentElement.style.setProperty("--share",String(percent/100));
      presets.forEach((b,i)=>{
        const n=steps[i];
        b.disabled=!percentOf(cap,n);
        b.setAttribute("aria-pressed",String(enabled&&value===percentOf(cap,n)));
      });
    }
    return {root,max,update};
  }
  const q=input("0.00000000"), btc=input("0.00000000"), dollars=input("0.00");
  for(const node of [q,btc,dollars])node.inputMode="decimal";
  let direction="buy", ticketMode=paired?"Quick Swap":"Trade";
  let inDollars=false, conversion=null, sizeBasis=null;
  // BTC is always the source of truth. Switching display units must keep all
  // eight BTC decimals, including Max values worth fractional US cents.
  const priceLabel=h("label",{for:"qt-btc"},"Total BTC");
  const totalNote=h("small",{class:"qt-counter"});
  const refreshDollars=button("Use current rate",{small:true,on:()=>convertEntry()});
  const currencyKeys=["BTC","USD"].map(unit=>h("button",{type:"button",on:{click:()=>{
    const want=unit==="USD";
    if(want===inDollars || (want&&!quoteNow()))return;
    inDollars=want;
    syncUnits();recalc();
    (want?dollars:btc).focus({preventScroll:true});
  }}},unit));
  function syncUnits(){
    const fx=quoteNow();
    if(inDollars&&!fx)inDollars=false;
    btc.hidden=inDollars;
    dollars.hidden=!inDollars;
    priceLabel.htmlFor=inDollars?"qt-usd":"qt-btc";
    priceLabel.textContent=inDollars?"Total USD":"Total BTC";
    const n=parseUnits(btc.value,1);
    dollars.value=n&&fx?bitcoinToUsd(n,fx.cents):"";
    conversion=inDollars&&n?{fx,typed:false}:null;
    currencyKeys.forEach((b,i)=>b.setAttribute("aria-pressed",String((i===1)===inDollars)));
  }
  function convertEntry(){
    const x=quoteNow();
    if(!x)return recalc();
    const n=usdToBitcoin(dollars.value,x.cents);
    btc.value=n?coins(n):"";
    conversion=n?{fx:x,typed:true}:null;
    sizeBasis=null;recalc();
  }
  function resetEntry(){
    inDollars=false;sizeBasis=null;syncUnits();
  }
  function staleEntry(){
    return inDollars && (!quoteNow() || (conversion?.typed && !readFx(conversion.fx)));
  }
  const sides=["buy","sell"].map(dir=>h("button",{type:"button",on:{click:()=>setSide(dir)}},dir==="buy"?"Buy QBQ":"Sell QBQ"));
  const duration=n=>n<=24?n+" hour"+(n===1?"":"s"):n/24+" days";
  const ttl=h("select",null,REQUEST_HOURS.map(n=>h("option",{value:n},duration(n))));
  ttl.value="24";
  const expiresAt=h("small",{class:"qx-until"});
  const quote=note(""), basis=h("strong"), shortcut=button("Use best ask",{small:true,on:()=>{
    const row=bestRate();
    if(!row)return;
    const quantity=parseUnits(q.value,100000);
    if(!quantity && q.value.trim())throw new Error("Check the QBQ amount first.");
    const budget=parseUnits(btc.value,2000);
    if(!quantity&&budget){
      const numerator=BigInt(budget)*BigInt(row.qbq_qubits);
      const d=BigInt(row.btc_sats);
      const value=(numerator+(direction==="buy"?d-1n:0n))/d;
      if(value<100000n||value>2100000000000000n)throw new Error("This rate gives a quantity outside the allowed QBQ range.");
      q.value=coins(Number(value));sizeBasis=row;recalc();
      return;
    }
    const sats=atRequestRate(direction,quantity||row.qbq_qubits,row);
    if(!sats||sats<2000)throw new Error("This rate gives a total outside the allowed BTC range.");
    if(!quantity)q.value=coins(row.qbq_qubits);
    btc.value=coins(sats);
    sizeBasis=null;syncUnits();recalc();
  }});
  const bestRate=()=>live()?book(actionable(),direction).find(r=>!mine(r,owner)):null;
  const lots=h("select",null,[1,2,3,4].map(n=>h("option",{value:n},n===1?"Whole request":n+" separate lots")));
  const lotsField=field("Allow partial matches",lots), lotsNote=note("");
  lots.addEventListener("change",recalc);
  const shareInput=h("input",{type:"checkbox"});
  const sharingCaption=h("span",null,"Show me online when I publish");
  const sharingField=h("label",{class:"qx-check"},shareInput,sharingCaption);
  const sizeHelp=h("div",{class:"qt-balance"});
  function spendable(){
    const b=state()?.wallet?.balance;
    const n=direction==="buy"?btcBalance():b?.spendable??b?.available;
    return Number.isSafeInteger(n)&&n>=0?n:null;
  }
  function applySize(percent){
    const n=percentOf(spendable(),percent);
    if(percent && !n){balances();return;}
    // Preserve the original ratio while dragging instead of compounding
    // rounding error at every slider step.
    if(!sizeBasis){
      const old=terms();
      sizeBasis=old.qbq_qubits&&old.btc_sats?old:bestRate();
    }
    const buy=direction==="buy", row=sizeBasis;
    (buy?btc:q).value=n?coins(n):"";
    const other=buy?q:btc;
    other.value="";
    if(n&&row){
      const den=BigInt(buy?row.btc_sats:row.qbq_qubits);
      const total=(BigInt(n)*BigInt(buy?row.qbq_qubits:row.btc_sats)+den-1n)/den;
      if(total<=2100000000000000n)other.value=coins(Number(total));
    }
    syncUnits();recalc();
  }
  const size=sizing("Percentage of available balance",applySize);
  q.id="qt-qbq";btc.id="qt-btc";dollars.id="qt-usd";
  const qBox=h("div",{class:"qt-amount"},
    h("div",{class:"qt-cap"},h("label",{for:q.id},"Total QBQ"),h("strong",null,"QBQ")),
    h("div",{class:"qt-entry"},q));
  const priceBox=h("div",{class:"qt-amount"},
    h("div",{class:"qt-cap"},priceLabel,h("div",{class:"seg qt-units",role:"group","aria-label":"Trade currency"},currencyKeys)),
    h("div",{class:"qt-entry"},btc,dollars),totalNote,refreshDollars);
  const inputs=ui("qt-inputs");
  function balances(){
    const n=spendable(),buy=direction==="buy",x=quoteNow();
    sizeHelp.textContent=n===null?(buy?"Check Bitcoin balance for Max and percentages.":"Balance unavailable"):
      "Available · "+coins(n)+(buy?" BTC":" QBQ")+(buy&&x?"  ≈ "+usd(n,x):"");
    size.update(n,parseUnits((buy?btc:q).value,1));
  }
  const publish=primary("Review request",()=>review("publish",terms()),"plus");
  const stopSharing=button("Stop sharing",{small:true,on:stop});
  stopSharing.hidden=true;
  const posting=block("Publish request","plus",
    h("div",{class:"seg public-direction",role:"group","aria-label":"Request side"},sides),
    sizeHelp,inputs,
    h("div",{class:"qx-ticket-rate"},h("div",null,h("small",null,"Price per QBQ"),basis),shortcut),
    quote,lotsField,lotsNote,field("Expires in",ttl),expiresAt,sharingField,stopSharing,publish,
    note("Public, unfunded request. Review the exact amounts before signing."));
  posting.classList.add("qx-post");
  function terms(){
    return {side:direction,maker:owner,qbq_qubits:parseUnits(q.value,100000),btc_sats:parseUnits(btc.value,2000),expires:now()+(requestLifetime(ttl.value)||0)};
  }
  function setSide(dir){
    direction=dir;sizeBasis=null;
    const pay=dir==="buy"?priceBox:qBox, receive=dir==="buy"?qBox:priceBox;
    pay.querySelector(".qt-entry").append(size.max);
    inputs.replaceChildren(pay,size.root,receive);
    sides.forEach((b,i)=>b.setAttribute("aria-pressed",String((i===0)===(dir==="buy"))));
    recalc();
  }
  function recalc(){
    const r=terms(), valid=r.qbq_qubits && r.btc_sats, x=quoteNow(), best=bestRate();
    balances();
    const n=parseUnits(btc.value,1);
    const stale=staleEntry();
    currencyKeys[1].disabled=!x;
    currencyKeys[1].title=x?"Enter a dollar amount":"Waiting for a current BTC/USD quote";
    dollars.disabled=!x;
    refreshDollars.hidden=!(inDollars&&x&&dollars.value&&conversion?.typed&&(stale||conversion.fx.cents!==x.cents));
    dollars.setAttribute("aria-invalid",String(!!dollars.value&&!n));
    totalNote.textContent=inDollars?(
      !x?(n?coins(n)+" BTC · ":"")+"USD quote expired. Switch to BTC.":
      n?coins(n)+" BTC"+(stale?" · Quote expired":conversion?.typed?" at "+usd(100000000,conversion.fx)+" / BTC":" · Exact total"):
      dollars.value?"Enter a positive USD amount with up to two decimals.":"At "+usd(100000000,x)+" / BTC"
    ):n&&x?"≈ "+usd(n,x)+" USD":x?"1 BTC ≈ "+usd(100000000,x):"";
    totalNote.hidden=!totalNote.textContent;
    lotsField.hidden=direction!=="sell";
    if(lotsField.hidden)lots.value="1";
    const count=Number(lots.value),parts=splitLots(r.qbq_qubits,r.btc_sats,count);
    lotsNote.hidden=count===1;
    lotsNote.textContent=!parts?"Each lot needs at least 0.001 QBQ and 0.00002000 BTC.":count+" independent requests · about "+coins(parts[0].qbq_qubits)+" QBQ each";
    basis.textContent=valid?(x?unitUsd(r,x):rate(r)+" BTC"):"—";
    quote.textContent=valid?(x?rate(r)+" BTC / QBQ · ≈ "+usd(r.btc_sats,x)+" total":"Exact terms in QBQ and BTC"):
      "Minimum 0.001 QBQ and 0.00002000 BTC.";
    shortcut.lastElementChild.textContent=direction==="buy"?"Use best ask":"Use best bid";
    shortcut.disabled=!best;
    shortcut.title=best?"Copy "+rate(best)+" BTC / QBQ from an unfunded request. No automatic repricing.":"No opposite requests from other wallets.";
    expiresAt.textContent=requestLifetime(ttl.value)?"If reviewed now · "+new Date(r.expires*1000).toISOString().slice(0,16).replace("T"," ")+" UTC":"Choose an expiry.";
    publish.disabled=!authorized() || stale || !valid || !parts || !requestLifetime(ttl.value);
  }
  for(const node of [q,btc]){
    node.maxLength=17;
    node.addEventListener("input",()=>{sizeBasis=null;recalc();});
  }
  dollars.maxLength=19;
  dollars.addEventListener("input",convertEntry);
  syncUnits();
  ttl.addEventListener("change",recalc);
  setSide(direction);
  function matchOrDetails(row){
    if(busy)return;
    if(!authorized()||!matchable(row)){details(row);return;}
    review("match",row).catch(c.fail);
  }
  function details(row){
    const actions=[button("Close",{on:closeModal})];
    if(authorized()&&owner===row.maker&&row.state==="open"){
      actions.push(button(sharing?"Stop sharing":"Show online",{on:sharing?stop:()=>enable(row)}));
    }
    const proof=ui("stack-sm");
    if(!paired)actions.push(button("Verify signatures",{on:async()=>{
      const verified=await call("verify",{id:row.id});
      if(!verified.verified_signatures || !sameRow({...verified,updated:row.updated},row)){
        proof.replaceChildren(notice("warn","Record changed","Wait for the next update before continuing."));
        return;
      }
      proof.replaceChildren(notice("ok","Signatures verified","The supplied events match these terms. This does not prove balances or settlement."));
    }}));
    for(const kind of ["match","cancel"])if(authorized()&&allowed(kind,row,owner)&&(kind!=="match"||matchable(row))){
      actions.push(primary(labels[kind],()=>review(kind,row),kind==="cancel"?"refund":"swap"));
    }
    openModal({title:(row.side==="sell"?"Sell":"Buy")+" request · "+row.state,body:[
      h("strong",null,amount(row)),note(rate(row)+" BTC / QBQ"+estimates(row)+" · Expires "+stamp(row.expires)),
      row.state==="open"?note("Maker availability · "+presence(row)+". This reflects a public check-in, independent of the wallet balance."):
        row.state==="matched"?note("Matched · No deposit taken. Either participant can cancel before expiry."):null,
      hashbox(link(row.id),"Copy link"),hashbox(row.id,"Copy ID"),
      note("Maker"),hashbox(row.maker),row.taker?note("Matched by"):null,row.taker?hashbox(row.taker):null,
      proof,note("The wallet checks signatures and terms again before matching or cancelling. Never send coins directly in response to a request.")],actions});
  }
  function syncSharing(enabled){
    ++sharingRevision;
    sharing=enabled===true;
    pulseFailed=false;
    shareInput.checked=sharing;
    shareInput.disabled=sharing;
    sharingCaption.textContent=sharing?"Show me online while unlocked":"Show me online when I publish";
    stopSharing.hidden=!sharing;
    // Native check-ins continue while the WebView sleeps. The fallback runs
    // independently of the selected tab. Native throttling applies to both.
    if(sharing && pulseTimer===null)pulseTimer=setInterval(checkPulse,10000);
    if(!sharing){clearInterval(pulseTimer);pulseTimer=null;}
  }
  function ownAvailability(){
    if(paired||!owner)return null;
    // A public signal covers all of this maker's requests. Verify the
    // longest-lived open one on opt-in so another lot expiring cannot end it.
    const row=snapshot.requests.filter(r=>r.maker===owner&&r.state==="open"&&r.expires>now())
      .sort((a,b)=>b.expires-a.expires)[0];
    if(!row)return null;
    const signal=presence(row), online=signal==="Online";
    const title=sharing?(online?"Online":pulseFailed?"Retrying check-in":"Awaiting check-in"):"Sharing off";
    const info=sharing
      ? online?"Public check-ins are on for this unlocked wallet."
        :"No current signal. This wallet retries automatically. Check your connection and clock."
      : online?"A recent check-in is still visible. This wallet is no longer sending updates."
        :(signal==="Offline"?"Your last check-in expired. ":"No recent check-in. ")+
          "Online only hides these requests regardless of balance.";
    const action=!sharing?button("Show online",{small:true,kind:"btn-primary",disabled:!authorized(),on:()=>enable(row)})
      :page==="Activity"?button("Stop sharing",{small:true,on:stop}):null;
    return h("div",{class:"qx-my-signal","data-online":String(online&&sharing)},
      h("div",null,h("strong",null,title),note(info)),action);
  }
  async function stop(){
    await call("presence",{stop:true});
    syncSharing(false);
    pendingShare=false;
    closeModal();
    receipt.replaceChildren(note("Check-ins stopped. The last status expires within 90 seconds."));
    paint();
  }
  function enable(row){
    if(sharing||!authorized()||row.maker!==owner||row.state!=="open"||row.expires<=now())return;
    const password=input("Wallet password","password");
    openModal({title:"Show online",body:[
      note("Sign public check-ins for all open requests on this market ID. A check-in excludes your balance. No coins move."),
      note("Check-ins continue when minimized. Locking, switching wallets or restarting stops them. Choose Show online again to resume."),
      field("Wallet password",password)],actions:[button("Back",{on:closeModal}),primary("Show online",async()=>{
        if(!password.value)throw new Error("Enter your password.");
        if(!authorized()||sharing||!sameRow(row,snapshot.all.get(row.id))||row.expires<=now())
          throw new Error("Check the latest request and try again.");
        const data={id:row.id,confirmed:true,password:password.value};
        password.value="";
        const revision=sharingRevision;
        try{
          const result=await call("presence",data).finally(()=>{data.password="";});
          if(revision!==sharingRevision)return;
          syncSharing(result.enabled);
          if(!sharing)throw new Error("Check-ins are off. Check your active requests.");
          pulseDue=Date.now()+40000;
          if(password.isConnected)closeModal();
          paint();await refresh();
        }catch(error){
          // A missing relay receipt can follow successful local consent.
          // Read the local session before offering another password prompt.
          if(revision===sharingRevision)await reconcileSharing(revision);
          if(sharing&&password.isConnected)closeModal();
          throw error;
        }
      },"security")],onClose:()=>{password.value="";}});
  }
  let progress="", pendingShare=false;
  function retry(){
    if(!pending || !alive())return;
    const late=now()-pending.action.created>90 || pending.action.expires<=now();
    receipt.replaceChildren(notice("warn","Receipt not confirmed",progress+(late?"The signature expired. Check Activity before posting again.":"Check Activity or retry only this signed event. No payment was sent."),
      group(late?null:button("Retry",{on:()=>submit(pending)}),button("Dismiss",{on:()=>{pending=null;receipt.replaceChildren();paint();}}))));
  }
  async function submit(event){
    if(busy || !alive() || !event || pending!==event)return;
    busy=true;
    try{await post(event);if(pendingShare)syncSharing(true);await recorded(progress+"Retry confirmed. ");}
    catch(error){retry();throw error;}
    finally{busy=false;if(alive())paint();}
  }
  let receiptId="";
  async function post(event){
    pending=event;
    const response=await call("post",{event});
    receiptId=response.request_id;
    pending=null;
    if(event.action.kind==="publish"){q.value=btc.value="";lots.value="1";resetEntry();recalc();}
  }
  async function recorded(msg){
    receipt.replaceChildren(notice("ok","Request recorded",msg+"No funds moved.",hashbox(link(receiptId),"Copy link")));
    filter="Mine";
    if(full.isConnected && !full.closest("[hidden]"))c.go("echange");
    show("Activity");
    if(sharing&&!pulseBusy)await pulse();
    await refresh();
  }
  async function review(kind,row){
    if(kind==="publish"&&staleEntry())throw new Error("Review the BTC total or use the current dollar rate.");
    if(!authorized())throw new Error("Wait for the live order book and unlock your wallet before reviewing.");
    if(!allowed(kind,row,owner))throw new Error("Check the totals, wallet and expiry.");
    if(kind!=="publish"&&!sameRow(row,snapshot.all.get(row.id)))throw new Error("The request changed. Check the latest terms and try again.");
    const count=kind==="publish"&&row.side==="sell"?Number(lots.value):1;
    const parts=count===1?[row]:splitLots(row.qbq_qubits,row.btc_sats,count)?.map(p=>({...row,...p}));
    if(!parts || (kind==="match"&&!matchable(row)))throw new Error("Check the amounts and maker availability.");
    const share=kind==="publish"&&shareInput.checked;
    async function check(part){
      const a=action(kind,part);
      const r=await call("review",{action:a});
      if(r.owner!==owner || r.maker!==row.maker || !Object.keys(a).every(k=>k==="nonce" || a[k]===r.action[k])){
        await call("discard",{token:r.token});
        throw new Error("The request changed. Review it again.");
      }
      return r;
    }
    busy=true;
    try{
      const r=await check(parts[0]),a=row;
      let approved=false;
      const password=input("Wallet password","password");
      const role=kind==="match"?opposite(a.side):a.side;
      const sign=primary("Sign and submit",async()=>{
        if(!password.value)throw new Error("Enter your wallet password.");
        if(!alive() || !live() || (share && !shareInput.checked) || !allowed(kind,row,owner) || (kind!=="publish" && !sameRow(row,snapshot.all.get(row.id))))throw new Error("The request expired or the board went offline.");
        if(kind==="match"&&!matchable(row))throw new Error("Maker is offline.");
        if(approved||busy||pending)return;
        approved=true;
        const credentials={password:password.value,confirmed:true,token:r.token,presence:share};
        password.value="";
        closeModal();
        if(full.isConnected && !full.closest("[hidden]"))c.go("echange");
        busy=true;
        let sent=0;
        try{
          for(const part of parts){
            if(!alive()||!live()||!allowed(kind,part,owner))throw new Error("The request expired or the board went offline.");
            receipt.replaceChildren(note(count>1?"Signing lot "+(sent+1)+" of "+count+"…":"Signing locally…"));
            if(sent)credentials.token=(await check(part)).token;
            // Stopping check-ins during a split also applies to later lots.
            if(!shareInput.checked)credentials.presence=false;
            const revision=sharingRevision;
            const result=await call("sign",credentials);
            progress=count>1?sent+" of "+count+" confirmed. Later lots were not sent. ":"";
            pendingShare=!!result.enabled && revision===sharingRevision;
            await post(result.event);
            sent++;
            if(pendingShare && revision===sharingRevision)syncSharing(true);
          }
          credentials.password="";
          await recorded(count>1?sent+" independent lots listed. See Activity for all IDs. ":"");
        }catch(error){
          if(pending)retry();
          else receipt.replaceChildren(note(sent+" of "+count+" recorded. Check Activity before trying again."));
          throw error;
        }finally{credentials.password="";busy=false;if(alive())paint();}
      },"security");
      openModal({title:labels[kind],body:[
        h("strong",null,(kind==="cancel"?"Withdraw request · ":role==="buy"?"Buy ":"Sell ")+amount(a)),
        note(rate(a)+" BTC / QBQ"+estimates(a)+" · Expires "+stamp(a.expires)),
        count>1?h("div",{class:"stack-sm"},note("Each lot is signed and posted separately. Earlier lots stay open if a later one fails."),parts.map((p,i)=>note("Lot "+(i+1)+" · "+amount(p)))):null,
        share?note("Your wallet will sign public availability check-ins while unlocked, even when minimized. Stop in Trade. Locking, switching wallets or restarting stops sharing."):null,
        h("details",{class:"qx-identities"},h("summary",null,"Your market ID · "+brief(owner)),
          hashbox(owner),a.id?hashbox(a.id,"Copy request ID"):null,a.id?hashbox(row.maker,"Copy maker ID"):null),
        notice("info","Public signature only","Your ID, terms and signature are public. No funds are locked or transferred."),
        field("Confirm with your wallet password",password)],actions:[button("Back",{on:closeModal}),sign],
        onClose:()=>{password.value="";if(!approved && alive())call("discard",{token:r.token}).catch(()=>{});}});
    }finally{busy=false;}
  }

  const formatted=(n,u)=>coins(n)+" "+u;
  function list(rows,empty,select=null,shown=limit,more=null){
    const table=ui("public-rows"),x=quoteNow(),direct=select===matchOrDetails;
    if(!rows.length){
      table.append(h("div",{class:"public-blank"},icon("swap"),note(empty)));
      return table;
    }
    table.append(h("div",{class:"public-line public-legend"},["Per QBQ","QBQ","Total BTC"].map(t=>h("span",null,t))));
    const largest=direct?rows.reduce((m,r)=>Math.max(m,r.qbq_qubits),1):1;
    for(const r of rows.slice(0,shown)){
      const price=x?unitUsd(r,x):rate(r)+" BTC";
      const remaining=Math.max(0,r.expires-now());
      const left=remaining>=86400?Math.floor(remaining/86400)+"d":remaining>=3600?Math.floor(remaining/3600)+"h":remaining>=60?Math.floor(remaining/60)+"m":"<1m";
      const actionLabel=direct&&authorized()&&matchable(r)?(r.side==="sell"?"Buy":"Sell"):null;
      table.append(h("button",{type:"button",class:"public-line "+r.side,
        title:brief(r.id)+" · "+(mine(r,owner)?"Yours · ":"")+amount(r)+" · Expires "+stamp(r.expires),on:{click:()=>select?select(r):details(r)}},
        h("b",null,price),h("span",null,coins(r.qbq_qubits)),h("span",null,coins(r.btc_sats)),
        h("small",{class:actionLabel?"qx-open":""},h("span",null,x?rate(r)+" BTC":""),
          h("span",null,mine(r,owner)?"Yours":actionLabel?actionLabel+" · "+left:r.state==="open"&&presence(r)==="Offline"?"Details":r.state),h("span",null,x?"≈ "+usd(r.btc_sats,x):"")),
        r.state==="open"?h("small",{class:"qx-presence "+presence(r).toLowerCase(),title:"A recent signed check-in. Unknown means no availability signal."},presence(r)==="Unknown"?"Availability unknown":presence(r)):null,
        h("small",{class:"public-id"},brief(r.id),h("span",null,select&&!direct?"Use amount ↗":mine(r,owner)?"Manage  ›":r.state==="open"&&available(r)?(r.side==="buy"?"Sell QBQ  ›":"Buy QBQ  ›"):"Details  ›"))));
      if(direct)table.lastElementChild.style.setProperty("--level",(100*r.qbq_qubits/largest).toFixed(2)+"%");
    }
    if(rows.length>shown)table.append(button("Show more",{small:true,on:more||(()=>{limit+=20;paint();})}));
    return table;
  }
  function onlineFilter(){
    const input=h("input",{type:"checkbox",checked:onlineOnly,on:{change:e=>{
      onlineOnly=e.target.checked;limit=20;paint();
      (body.contains(board)&&body.getClientRects().length?bookRail:standalone.feed)
        .querySelector(".qx-check input")?.focus({preventScroll:true});
    }}});
    return h("label",{class:"qx-check",title:"Show makers with a signed check-in in the last 90 seconds."},input,"Online only");
  }
  function planner(compact){
    let side="buy",depth=10,currency="QBQ";
    const qty=input("0.00");
    qty.setAttribute("aria-label","Quick Swap amount");
    qty.inputMode="decimal";
    qty.maxLength=24;
    function choose(value){
      if(currency!==value){currency=value;qty.value="";}
      calculate();qty.focus({preventScroll:true});
    }
    const unitKeys=["USD","BTC","QBQ"].map(key=>h("button",{type:"button",
      on:{click:()=>choose(key)}},key));
    const units=h("div",{class:"seg swap-currency",role:"group","aria-label":"Quick Swap currency"},unitKeys);
    const tag=h("strong",{class:"swap-tag"});
    const direction=ui("seg public-direction"), feed=ui("stack");
    const output=ui("public-output"), matches=ui("stack-sm"), approx=ui("swap-conversion");
    output.setAttribute("aria-live","polite");
    const hint=note(""), availability=note("");
    let max=0;
    const picks=sizing("Percentage of up to three requests",p=>{
      const n=percentOf(max,p);
      qty.value=n?(currency==="USD"?usdBudget(n,quoteNow()):coins(n)):"";
      calculate();
    });
    function change(dir){
      side=dir;depth=10;calculate(true);
    }
    const options=["buy","sell"].map(dir=>h("button",{type:"button",on:{click:()=>change(dir)}},dir==="buy"?"Buy QBQ":"Sell QBQ"));
    direction.replaceChildren(...options);
    const flip=h("button",{class:"swap-reverse",type:"button",title:"Reverse direction","aria-label":"Reverse direction",on:{click:()=>change(opposite(side))}},icon("swap"));
    const root=block("Quick Swap","bolt",direction,
      h("div",{class:"swap-fields"},
        h("div",{class:"public-value"},h("div",{class:"public-caption"},hint,units),h("div",{class:"swap-entry"},tag,qty,picks.max),picks.root,approx,flip),output),
      availability,matches,
      note("Up to three whole requests. Review and sign each match separately. Matching transfers no coins."));
    root.classList.add("public-planner");
    function fill(row){
      if(currency==="USD"&&!quoteNow())currency="BTC";
      qty.value=currency==="USD"?usdBudget(row.btc_sats,quoteNow()):coins(currency==="QBQ"?row.qbq_qubits:row.btc_sats);
      calculate();qty.focus();
    }
    function calculate(rebuild=false){
      if(currency==="USD"&&!quoteNow()){currency="BTC";qty.value="";}
      const good=live(), inUsd=currency==="USD", unit=inUsd?"BTC":currency, other=unit==="QBQ"?"BTC":"QBQ", x=quoteNow();
      const entered=!!qty.value.trim(), target=entered?(inUsd?usdLimit(qty.value,x):parseUnits(qty.value,1)):null;
      tag.textContent=currency==="USD"?"$":currency;
      unitKeys.forEach(b=>{
        b.disabled=b.textContent==="USD"&&!x;
        b.setAttribute("aria-pressed",String(b.textContent===currency));
      });
      const paying=unit===(side==="buy"?"BTC":"QBQ");
      options.forEach((b,i)=>b.setAttribute("aria-pressed",String((i===0)===(side==="buy"))));
      hint.textContent=paying?"You pay":"You receive";
      const rows=actionable();
      const result=plan(rows,owner,side,unit,target||null), {available,items,closest,exact,total}=result;
      max=result.maxAvailable;
      picks.update(good&&(!inUsd||x)?max:null,target);
      availability.textContent=good?(side==="buy"?"For sale · ":"Wanted · ")+(available===null?"Above display limit":formatted(available,unit))+"  ·  Funded · 0 "+unit:"Waiting for fresh market data";
      if(rebuild&&!compact){
        const eligible=book(rows,side).filter(r=>!mine(r,owner));
        const offers=list(eligible,good?"No other wallets are offering to "+opposite(side)+" QBQ.":"Waiting for current requests.",fill,depth,()=>{depth+=10;calculate(true);});
        const alt=good&&!eligible.length&&book(rows,opposite(side)).some(r=>!mine(r,owner));
        feed.replaceChildren(block((side==="buy"?"Sellers":"Buyers")+" · "+eligible.length,side==="buy"?"receive":"send",
          onlineFilter(),eligible.length?note("Select an amount to compare combinations at the best available rate."):null,offers,
          alt?button("Switch to "+opposite(side)+" QBQ",{on:()=>change(opposite(side))}):null),
          note("Only open requests from other wallets appear here. No funds are locked. Mainnet settlement is unavailable."));
      }
      output.replaceChildren();matches.replaceChildren();
      const invalid=entered&&!target;
      const ready=good&&entered&&!invalid&&items.length>0;
      const sat=ready?(unit==="BTC"?total:result.other):null;
      const avg=ready?{qbq_qubits:unit==="QBQ"?total:result.other,btc_sats:sat}:null;
      approx.textContent=inUsd?(target?"≈ "+formatted(target,"BTC"):x?"At "+usd(100000000,x)+" / BTC":"Waiting for a current USD price"):x&&unit==="BTC"&&target?"≈ "+usd(target,x)+" USD":max?"Max · "+formatted(max,unit):"";
      output.append(metric(paying?"You would receive":"You would pay",ready?formatted(result.other,other):"— "+other,
        ready?(exact?"Exact amount":"Closest within amount")+" · "+formatted(total,unit)+" in "+items.length+" request"+(items.length>1?"s":""):""));
      if(!good)return;
      if(inUsd&&!x){matches.append(note("Choose BTC or QBQ while USD is unavailable."));return;}
      if(invalid){
        matches.append(note(inUsd?"Enter a dollar amount worth at least 0.00000001 BTC, with up to eight decimals.":"Use a positive decimal with up to eight decimal places."));
        return;
      }
      if(!entered){
        matches.append(note(available===0?"No open requests on the other side.":"Enter an amount or use Max to compare requests."));
        if(compact&&!max&&book(rows,opposite(side)).some(r=>!mine(r,owner)))
          matches.append(button("Switch to "+opposite(side)+" QBQ",{on:()=>change(opposite(side))}));
        return;
      }
      if(ready)matches.append(h("div",{class:"swap-avg"},h("b",null,rate(avg,true)+" BTC / QBQ"), x?note("≈ "+unitUsd(avg,x,true)+" per QBQ · "+usd(sat,x)+" total"):null));
      if(total<target)matches.append(note((total?"Remaining · ":"Unmatched · ")+formatted(target-total,unit)));
      for(const r of items){
        matches.append(h("button",{type:"button",class:"public-choice"+(items.length===1?" single-match":""),on:{click:()=>matchOrDetails(r)}},
          h("b",null,formatted(r.qbq_qubits,"QBQ")+" · "+formatted(r.btc_sats,"BTC")),
          h("small",null,"Review match · "+rate(r,true)+" BTC / QBQ"+(x?" · "+usd(r.btc_sats,x):"")),icon("swap")));
      }
      if(!exact&&closest){
        matches.append(note("Next larger request · outside your amount"),
          button(amount(closest),{small:true,on:()=>matchOrDetails(closest)}));
      }
      if(!exact&&!paired){
        const leftover=target-total;
        const propose=button("Request "+formatted(leftover,unit),{small:true,icon:"plus",on:()=>{
          if(!compact)c.go("echange");
          setSide(side);
          q.value=unit==="QBQ"?decimal(leftover):"";
          btc.value=unit==="BTC"?decimal(leftover):"";
          resetEntry();recalc();
          ticketMode="Trade";show("Requests");
          (unit==="QBQ"?btc:q).focus();
        }});
        if(leftover>=(unit==="QBQ"?100000:2000))matches.append(propose);
      }
    }
    qty.addEventListener("input",()=>calculate());
    calculate(true);
    return {root,feed,calculate,focus(){qty.focus({preventScroll:true});}};
  }
  const quick=planner(true), standalone=planner(false);
  const full=ui("stack public-market");
  full.append(quickAccounts,h("div",{class:"public-heading swap-heading"},h("h2",null,"QBQ / BTC"),fullStatus),fullSummary,
    h("div",{class:"swap-desk"},standalone.root,h("div",{class:"stack"},shortcuts,standalone.feed)));
  const chart = createMarketChart();
  const historyRail=ui("stack qx-recent"), bookRail=ui("stack qx-ladder"), ticket=ui("qx-ticket");
  const modes=["Trade","Quick Swap"].map(mode=>h("button",{type:"button",on:{click:()=>{
    ticketMode=mode;displayTicket();if(mode==="Quick Swap")quick.focus();
  }}},mode));
  const modeBar=h("div",{class:"seg qx-modes",role:"group","aria-label":"Order entry"},modes);
  function displayTicket(){
    const active=ticketMode==="Trade"?posting:quick.root;
    if(ticket.contains(active))return;
    modes.forEach(b=>b.setAttribute("aria-pressed",String(b.textContent===ticketMode)));
    ticket.replaceChildren(...(paired?[]:[modeBar]),active);
  }
  const workspace=h("div",{class:"public-workspace qx-desk"},
    h("div",{class:"stack qx-chart-col"},chart.root,historyRail),bookRail,ticket);
  const disclaimer=h("div",{class:"qx-notice"},icon("security"),
    "Signed requests only. No funds are locked. Mainnet settlement is unavailable.");
  const board=h("div",{class:"stack qx-board"},disclaimer,workspace);
  let ladderSide="All";
  function orderBook(a,b){
    const tab=label=>h("button",{type:"button","aria-pressed":String(ladderSide===label),on:{click:()=>{
      if(ladderSide===label)return;
      ladderSide=label;limit=20;paint();
    }}},label);
    const top=h("h3",null,"Order book",onlineFilter());
    const hidden=onlineOnly?snapshot.requests.filter(r=>presence(r)!=="Online").length:0;
    const filters=h("div",{class:"seg qx-filters",role:"group","aria-label":"Filter requests by maker side"},
      ["All","Buy","Sell"].map(tab));
    const heading=(side,entries)=>{
      const qty=entries.reduce((n,row)=>n+BigInt(row.qbq_qubits),0n);
      const total=(qty/100000000n).toLocaleString("en-US");
      const tail=(qty%100000000n).toString().padStart(8,"0").replace(/0+$/,"");
      return h("div",{class:side==="Sell"?"qx-ask":"qx-bid"},side+(entries.length===1?" request · ":" requests · ")+entries.length,
        h("span",null,total+(tail?"."+tail:"")+" QBQ"));
    };
    return h("div",{class:"card public-card qx-book"+(ladderSide==="All"?"":" qx-filtered")},
      top,filters,search,
      hidden?note(hidden+(hidden===1?" request hidden":" requests hidden")+" · Turn off Online only to see all."):null,
      ladderSide==="Buy"?null:[heading("Sell",a),list(a,"No requests to sell QBQ.",matchOrDetails)],
      ladderSide==="Sell"?null:[heading("Buy",b),list(b,"No requests to buy QBQ.",matchOrDetails)]);
  }
  function recent(rows) {
    return h("div",{class:"card public-card qx-records"},
      h("h3",null,"Latest requests",button("See all",{small:true,on:()=>{filter="All";show("Activity");}})),
      rows.length?rows.slice(0,5).map(r=>h("button",{class:"qx-record",type:"button",on:{click:()=>matchOrDetails(r)}},
        h("time",{title:stamp(r.updated)},Math.floor(r.updated/86400)===Math.floor(now()/86400)?
          new Date(r.updated*1000).toISOString().slice(11,16)+" UTC":new Date(r.updated*1000).toISOString().slice(5,10)),
        h("b",{class:r.side==="buy"?"qx-bid":"qx-ask"},r.side==="buy"?"Buy":"Sell"),
        h("span",null,coins(r.qbq_qubits)+" QBQ"),h("span",null,r.state))):note("Request activity will appear here."));
  }
  function paint(){
    if(!alive())return;
    const good=live(), rows=good?snapshot.requests.filter(r=>!onlineOnly||presence(r)==="Online"):[],a=book(rows,"buy"),b=book(rows,"sell");
    ticker(summary,status,good,a,b);
    ticker(fullSummary,fullStatus,good,a,b);
    quick.calculate();standalone.calculate(true);recalc();
    if(page==="Settlement & refunds"){
      // Read the journal after reconnect and include both participants.
      // Availability filters never apply to cancellation or recovery.
      const active=good?snapshot.activity.filter(r=>allowed("cancel",r,owner)):[];
      const manage=paired?note("Open the desktop wallet to review your own requests."):
        !good?note("Waiting for the relay. Check your requests here after reconnecting."):
        block("Your active requests · "+active.length,"history",
          note("After an interruption, check this list before submitting again. Select a request to review or cancel it. Either participant can cancel a match before expiry."),
          list(active,"No open or matched requests for this wallet."));
      body.replaceChildren(block("Settlement & refunds","refund",
        note("No deposit was taken. A signed request or match moves no coins. Cancelling is free and needs no refund."),
        notice("warn","Mainnet settlement unavailable","A match is never an instruction to pay. Cancelling a request cannot reverse a separate Bitcoin or QBQ payment.")),manage);
      return;
    }
    if(!good){
      body.replaceChildren(offline?notice("warn","No fresh market data","Check your connection and clock. Retrying automatically."):note("Reading public requests…"));
      if(sharing)body.append(group(note("Public check-ins are enabled. The relay status is unavailable."),
        button("Stop sharing",{small:true,on:stop})));
      return;
    }
    if(page==="Activity"){
      const history=snapshot.activity.filter(r=>filter==="All"||mine(r,owner));
      body.replaceChildren(block("Activity","history",group((paired?["All"]:["All","Mine"]).map(s=>button(s,{small:true,kind:s===filter?"btn-primary":"",on:()=>{filter=s;limit=20;paint();}}))),
        ownAvailability(),search,list(history,"No matching records."),note("The relay keeps public records for 24 hours after the original expiry, including cancelled requests.")));
      return;
    }
    const owned=snapshot.activity.filter(r=>mine(r,owner)&&r.expires>now()&&["matched","open"].includes(r.state));
    const yours=owned.length?block("Your requests · "+owned.length,"history",ownAvailability(),list(owned.slice(0,3),""),
      button("View all activity",{small:true,on:()=>{filter="Mine";show("Activity");}})):null;
    if(!body.contains(board))body.replaceChildren(board);
    chart.update([...a,...b].map(r=>({side:r.side,amount:BigInt(r.qbq_qubits),sats:BigInt(r.btc_sats)})),[],snapshot.time,snapshot.history,quoteNow()?.cents);
    displayTicket();
    const activity=[...snapshot.activity].sort((a,b)=>b.updated-a.updated);
    historyRail.replaceChildren(...(yours?[yours]:[]),recent(activity));
    const previous=[...bookRail.querySelectorAll(".public-rows")].map(el=>el.scrollTop);
    bookRail.replaceChildren(orderBook(a,b));
    bookRail.querySelectorAll(".public-rows").forEach((el,i)=>{el.scrollTop=previous[i]||0;});
  }
  async function refresh(){
    if(fetching || !alive() || !visible() || document.hidden)return;
    fetching=true;
    try{
      const raw=await call("feed");
      const current=marketSnapshot(raw);
      if(!fresh(current) || current.orders.length || current.trades.length || current.price!==null)throw new Error("Unknown market version.");
      if(!owner&&!paired){
        const who=await call("identity");
        if(!idOK(who.owner))throw new Error("Invalid market ID.");
        owner=who.owner;syncSharing(who.enabled===true);
      }
      offline=false;snapshot=current;fx=readFx(current.fx);
      expiresOnline=Math.min(Infinity,...current.requests.filter(r=>presence(r)==="Online").map(r=>r.maker_online_until));
    }catch{offline=true;snapshot=null;fx=null;}
    finally{
      next=Date.now()+15000;
      fetching=false;
      if(alive())onFx(fx);
      if(alive() && visible()){
        if(look!==document.activeElement || offline)paint();
        else {
          const focus=look.selectionStart, end=look.selectionEnd;
          paint();look.focus({preventScroll:true});look.setSelectionRange(focus,end);
        }
      }
    }
  }
  async function reconcileSharing(revision){
    try{
      const who=await call("identity");
      if(revision!==sharingRevision || who.owner!==owner)return;
      syncSharing(who.enabled);
    }catch{
      if(!alive()||revision!==sharingRevision)return;
    }
    pulseFailed=sharing;
    pulseDue=Date.now()+30000;
    paint();
  }
  async function pulse(){
    const revision=sharingRevision;
    pulseBusy=true;pulseDue=Date.now()+40000;
    try{
      const result=await call("presence");
      if(revision!==sharingRevision)return;
      if(result.enabled!==true){syncSharing(false);paint();}
      next=0;
    }catch{if(alive()&&revision===sharingRevision)await reconcileSharing(revision);}
    finally{pulseBusy=false;}
  }
  function checkPulse(){
    if(sharing && alive() && Date.now()>=pulseDue && !pulseBusy && !busy)void pulse();
  }
  function tick(){
    if(!alive())return;
    checkPulse();
    if(!visible()||document.hidden)return;
    if(now()>=expiresOnline){expiresOnline=Infinity;next=0;paint();}
    balances();
    if(staleEntry()&&!publish.disabled)recalc();
    if(fx&&!quoteNow()){fx=null;onFx(null);paint();}
    if(Date.now()>next)refresh();
    if(snapshot&&!live()){snapshot=null;offline=true;paint();}
    if(pending&&!busy&&now()-pending.action.created>90)retry();
  }
  document.addEventListener("visibilitychange",tick);
  show(page);
  return {root,full,tick,accounts,quickAccounts,shortcuts,quoteNow,balances,focus:standalone.focus,dispose(){document.removeEventListener("visibilitychange",tick);clearInterval(pulseTimer);chart.dispose();disposed=true;fx=null;pending=null;snapshot=null;owner=null;root.replaceChildren();full.replaceChildren();}};
}
