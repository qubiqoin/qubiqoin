import { marketSnapshot, action, allowed, book, decimal, fresh, idOK, link, lookupId, mine, now, parseUnits, sameRow } from "./market-model.mjs";
import { plan, unitSats as rate, btc as coins, usd, unitUsd, readFx, usdLimit, usdBudget } from "./market-math.mjs";
import { createMarketChart } from "./exchange-chart.js";

const stamp = t => new Date(t * 1000).toLocaleString();
const brief = id => id.slice(0, 7) + "…" + id.slice(-6);
const labels = { publish:"Publish request", match:"Match request", cancel:"Cancel request" };
const amount = r => decimal(r.qbq_qubits) + " QBQ for " + decimal(r.btc_sats) + " BTC";
const opposite = side => side === "buy" ? "sell" : "buy";

export function marketPanel(c, wallet, visible, onFx) {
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
  let pending=null, filter="All", limit=20;
  const alive = () => !disposed && state()?.unlocked && state().active===wallet && !state().app.devnet;
  const live = () => !offline && fresh(snapshot);
  const authorized = () => alive() && live() && idOK(owner) && !paired && !busy && !pending;
  const call = async (op,data={}) => {
    if(!alive()) throw new Error("Unlock the selected wallet.");
    const result=await api("/api/market/"+op,{...data,wallet});
    if(!alive()) throw new Error("The active wallet changed.");
    return result;
  };
  let fx=null, enabled=false, fxNext=0, fxBusy=false, fxGeneration=0;
  const quoteNow=()=>readFx(fx);
  function estimates(row){
    const x=quoteNow();
    return !x?"":" · ≈ "+unitUsd(row,x)+" / QBQ · ≈ "+usd(row.btc_sats,x)+" total at "+new Date(x.at*1000).toLocaleTimeString();
  }
  const fullSummary=ui("public-tape"),fullStatus=ui("cluster");
  function toggleFx(afterEnable){
    if(!alive()||paired)return;
    if(enabled){
      ++fxGeneration; enabled=false; fx=null; fxBusy=false; fxNext=0; onFx(null); paint();return;
    }
    openModal({title:"Enable USD estimates?",body:[
      note("The wallet asks Bitstamp, Gemini and Kraken for public BTC/USD prices every 30 seconds while Exchanger or Quick Swap is visible. They see your IP address. No wallet ID, address or balance is sent to them."),
      note("At least two recent prices must agree within 2%. Dollar amounts are estimates only. Signatures always use the exact QBQ and BTC amounts."),
      note("Enabled until you turn it off, lock or switch wallets.")
    ],actions:[button("Cancel",{on:closeModal}),primary("Enable estimates",()=>{
      closeModal();if(!alive())return;enabled=true;if(typeof afterEnable==="function")afterEnable();updateFx();
    },"btc")]});
  }
  async function updateFx(){
    if(!enabled||fxBusy||!alive()||paired||!visible()||document.hidden)return;
    const gen=++fxGeneration;
    fxBusy=true;
    if(!fx)paint();
    let value=null;
    try{value=readFx(await call("fx"));}catch{ /* An unavailable source is never represented as zero. */ }
    if(!alive()||gen!==fxGeneration)return;
    fxBusy=false;fxNext=Date.now()+30000;fx=value;onFx(fx);paint();
  }
  function ticker(target,actions,good,asks,bids){
    const x=quoteNow();
    const top=(label,list)=>metric(label,list.length?(x?unitUsd(list[0],x,true):rate(list[0],true)+" sat"):"—",
      list.length?(x?rate(list[0],true)+" sat / QBQ":"per QBQ"):good?"No open requests":"Awaiting data");
    const stamp=x?new Date(x.at*1000).toLocaleTimeString():"";
    const bitcoin=metric("Bitcoin / USD",x?usd(100000000,x):!enabled?"—":fxBusy?"Checking…":"Unavailable",
      x?x.sources.length+" sources · "+stamp:paired?"Desktop only":enabled?"Fresh prices required":"Optional estimate");
    if(x)bitcoin.title=x.sources.join(" · ")+" · "+stamp;
    target.replaceChildren(metric("QBQ / BTC","—",good?"No verified trades":"Awaiting data"),
      top("Best sell request",asks),top("Best buy request",bids),bitcoin);
    actions.replaceChildren(c.pill(good?"ok":offline?"warn":"",good?"Updated "+new Date(snapshot.time*1000).toLocaleTimeString():offline?"Unavailable":"Connecting"),
      ...(!paired?[button(enabled?"Turn off USD":"Enable USD",{small:true,kind:enabled?"":"btn-primary",on:toggleFx})]:[]),
      button("Refresh",{small:true,icon:"refresh",on:refresh}));
  }
  const tabs = paired ? ["Requests","Activity","Settlement & refunds"] :
    ["Requests","Publish request","Activity","Settlement & refunds"];
  function show(name) {
    page=name;
    limit=20;
    nav.replaceChildren(...tabs.map(tab=> {
      const btn=button(tab,{small:true,kind:tab===page?"btn-primary":"",on:()=>show(tab)});
      btn.setAttribute("aria-pressed",String(tab===page));
      return btn;
    }));
    paint(true);
  }
  const look=input("Request ID or public link");
  look.setAttribute("aria-label","Request ID or public link");
  const find=button("Find",{on:()=>{
    const row=snapshot?.all.get(lookupId(look.value));
    if(!row || !live())throw new Error("No current record. Refresh and check the request ID.");
    details(row);
  }});
  const search=h("div",{class:"public-search"},look,find);
  const q=input("0.00000000"), btc=input("0.00000000");
  for(const node of [q,btc])node.inputMode="decimal";
  const side=h("select",null,h("option",{value:"sell"},"Sell QBQ"),h("option",{value:"buy"},"Buy QBQ"));
  const ttl=h("select",null,[1,6,12,24].map(n=>h("option",{value:n},n+" hour"+(n===1?"":"s"))));
  const quote=note("Enter both totals to see your requested rate.");
  function terms(){
    return {side:side.value,maker:owner,qbq_qubits:parseUnits(q.value,100000),btc_sats:parseUnits(btc.value,2000),expires:now()+Number(ttl.value)*3600};
  }
  function recalc(){
    const r=terms();
    quote.textContent=r.qbq_qubits && r.btc_sats ? "Requested rate · "+rate(r)+" sat / QBQ"+estimates(r) : "Minimum 0.001 QBQ and 0.00002000 BTC. Up to eight decimals.";
  }
  for(const node of [q,btc])node.addEventListener("input",recalc);
  const publish=primary("Review request",()=>review("publish",terms()),"plus");
  const posting=block("Publish request","plus",h("div",{class:"grid-2"},field("I want to",side),field("Expires in",ttl),
    field("Total QBQ",q),field("Total BTC",btc)),quote,
    note("Your terms, persistent market ID and signatures will be public. Anyone can save them. This request cannot transfer coins or reserve a balance."),group(publish));
  recalc();
  function details(row){
    const actions=[button("Close",{on:closeModal})];
    const proof=ui("stack-sm");
    if(!paired)actions.push(button("Verify signatures",{on:async()=>{
      const verified=await call("verify",{id:row.id});
      if(!verified.verified_signatures || !sameRow({...verified,updated:row.updated},row)){
        proof.replaceChildren(notice("warn","Record changed","Refresh the board before continuing."));
        return;
      }
      proof.replaceChildren(notice("ok","Signatures verified","The supplied events match these terms. This does not prove balances or settlement."));
    }}));
    for(const kind of ["match","cancel"])if(authorized()&&allowed(kind,row,owner)){
      actions.push(primary(labels[kind],()=>review(kind,row),kind==="cancel"?"refund":"swap"));
    }
    openModal({title:(row.side==="sell"?"Sell":"Buy")+" request · "+row.state,body:[
      h("strong",null,amount(row)),note(rate(row)+" sat / QBQ"+estimates(row)+" · Expires "+stamp(row.expires)),
      note("Public request"),hashbox(link(row.id),"Copy link"),hashbox(row.id,"Copy ID"),
      note("Maker"),hashbox(row.maker),row.taker?note("Matched by"):null,row.taker?hashbox(row.taker):null,
      proof,note("The wallet checks signatures and terms again before matching or cancelling. Never send coins directly in response to a request.")],actions});
  }
  function retry(){
    if(!pending || !alive())return;
    const late=now()-pending.action.created>90 || pending.action.expires<=now();
    receipt.replaceChildren(notice("warn","Receipt not confirmed",late?"The signature expired. Refresh Activity before posting again.":"Check Activity or retry the same signed event. No payment was sent.",
      group(late?null:button("Retry",{on:()=>submit(pending)}),button("Dismiss",{on:()=>{pending=null;receipt.replaceChildren();paint();}}))));
  }
  async function submit(event){
    if(busy || !alive() || !event)return;
    busy=true;
    pending=event;
    receipt.replaceChildren(note("Sending signed request…"));
    try{
      const response=await call("post",{event});
      pending=null;
      if(event.action.kind==="publish"){q.value=btc.value="";recalc();}
      receipt.replaceChildren(notice("ok","Request recorded","No funds moved.",hashbox(link(response.request_id),"Copy link")));
      filter="Mine";
      if(full.isConnected && !full.closest("[hidden]"))c.go("echange");
      show("Activity");
      await refresh();
    }catch(error){retry();throw error;}
    finally{busy=false;if(alive())paint();}
  }
  async function review(kind,row){
    if(!authorized())throw new Error("Refresh the board and unlock your wallet before reviewing.");
    if(!allowed(kind,row,owner))throw new Error("Check the totals, wallet and expiry.");
    if(kind!=="publish"&&!sameRow(row,snapshot.all.get(row.id)))throw new Error("The request changed. Refresh and try again.");
    const a=action(kind,row);
    busy=true;
    try{
      const r=await call("review",{action:a});
      if(r.owner!==owner || r.maker!==row.maker || !Object.keys(a).every(k=>k==="nonce" || a[k]===r.action[k])){
        await call("discard",{token:r.token});
        throw new Error("The request changed. Review it again.");
      }
      let approved=false;
      const password=input("Wallet password","password");
      const role=kind==="match"?opposite(a.side):a.side;
      const sign=primary("Sign and submit",async()=>{
        if(!password.value)throw new Error("Enter your wallet password.");
        if(!alive() || !live() || !allowed(kind,row,owner) || (kind!=="publish" && !sameRow(row,snapshot.all.get(row.id))))throw new Error("The request expired or the board went offline.");
        approved=true;
        const credentials={password:password.value,confirmed:true,token:r.token};
        password.value="";
        closeModal();
        if(full.isConnected && !full.closest("[hidden]"))c.go("echange");
        busy=true;
        receipt.replaceChildren(note("Signing locally…"));
        let result;
        try{result=await call("sign",credentials);}
        finally{credentials.password="";busy=false;receipt.replaceChildren();}
        if(alive())await submit(result.event);
      },"security");
      openModal({title:labels[kind],body:[
        h("strong",null,(kind==="cancel"?"Withdraw request · ":role==="buy"?"Buy ":"Sell ")+amount(a)),
        note(rate(a)+" sat / QBQ"+estimates(a)+" · Expires "+stamp(a.expires)),a.id?hashbox(a.id,"Copy ID"):null,
        note("Your public market ID"),hashbox(owner),
        notice("info","Public signature only","No funds are locked or transferred. Your ID, the terms and signatures can be copied by anyone."),
        field("Confirm with your wallet password",password)],actions:[button("Back",{on:closeModal}),sign],
        onClose:()=>{password.value="";if(!approved && alive())call("discard",{token:r.token}).catch(()=>{});}});
    }finally{busy=false;}
  }

  const formatted=(n,u)=>coins(n)+" "+u;
  function list(rows,empty,select=null,shown=limit,more=null){
    const table=ui("public-rows"),x=quoteNow();
    if(!rows.length){
      table.append(h("div",{class:"public-blank"},icon("swap"),note(empty)));
      return table;
    }
    table.append(h("div",{class:"public-line public-legend"},["Per QBQ","QBQ","Total BTC"].map(t=>h("span",null,t))));
    for(const r of rows.slice(0,shown)){
      const price=x?unitUsd(r,x,true):rate(r,true)+" sat";
      table.append(h("button",{type:"button",class:"public-line "+r.side,
        title:brief(r.id)+" · "+(mine(r,owner)?"Yours · ":"")+amount(r),on:{click:()=>select?select(r):details(r)}},
        h("b",null,price),h("span",null,coins(r.qbq_qubits)),h("span",null,coins(r.btc_sats)),
        h("small",{class:!x&&!mine(r,owner)&&r.state==="open"?"qx-open":""},h("span",null,x?rate(r,true)+" sat":""),h("span",null,mine(r,owner)?"Yours":r.state),h("span",null,x?"≈ "+usd(r.btc_sats,x):"")),
        h("small",{class:"public-id"},brief(r.id),h("span",null,select?"Use amount ↗":mine(r,owner)?"Manage  ›":r.state==="open"?(r.side==="buy"?"Sell QBQ  ›":"Buy QBQ  ›"):"Details  ›"))));
    }
    if(rows.length>shown)table.append(button("Show more",{small:true,on:more||(()=>{limit+=20;paint();})}));
    return table;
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
    const unitKeys=(paired?["BTC","QBQ"]:["USD","BTC","QBQ"]).map(key=>h("button",{type:"button",
      on:{click:()=>key==="USD"&&!enabled?toggleFx(()=>choose(key)):choose(key)}},key));
    const units=h("div",{class:"seg swap-currency",role:"group","aria-label":"Quick Swap currency"},unitKeys);
    const tag=h("strong",{class:"swap-tag"});
    const direction=ui("seg public-direction"), feed=ui("stack");
    const output=ui("public-output"), matches=ui("stack-sm"), approx=ui("swap-conversion");
    output.setAttribute("aria-live","polite");
    const hint=note(""), availability=note("");
    let max=0;
    const use=button("Max",{title:"Largest combination of up to three whole requests",small:true,on:()=>{
      if(max){qty.value=currency==="USD"?usdBudget(max,quoteNow()):coins(max);calculate();}
    }});
    function change(dir){
      side=dir;depth=10;calculate(true);
    }
    const options=["buy","sell"].map(dir=>h("button",{type:"button",on:{click:()=>change(dir)}},dir==="buy"?"Buy QBQ":"Sell QBQ"));
    direction.replaceChildren(...options);
    const flip=h("button",{class:"swap-reverse",type:"button",title:"Reverse direction","aria-label":"Reverse direction",on:{click:()=>change(opposite(side))}},icon("swap"));
    const root=block("Quick Swap","bolt",direction,
      h("div",{class:"swap-fields"},
        h("div",{class:"public-value"},h("div",{class:"public-caption"},hint,units),h("div",{class:"swap-entry"},tag,qty,use),approx,flip),output),
      availability,matches,
      note("Up to three whole requests. Review and sign each match separately. Matching transfers no coins."));
    root.classList.add("public-planner");
    function fill(row){
      if(currency==="USD"&&!quoteNow())currency="BTC";
      qty.value=currency==="USD"?usdBudget(row.btc_sats,quoteNow()):coins(currency==="QBQ"?row.qbq_qubits:row.btc_sats);
      calculate();qty.focus();
    }
    function calculate(rebuild=false){
      if(currency==="USD"&&!enabled){currency="BTC";qty.value="";}
      const good=live(), inUsd=currency==="USD", unit=inUsd?"BTC":currency, other=unit==="QBQ"?"BTC":"QBQ", x=quoteNow();
      const entered=!!qty.value.trim(), target=entered?(inUsd?usdLimit(qty.value,x):parseUnits(qty.value,1)):null;
      tag.textContent=currency==="USD"?"$":currency;
      unitKeys.forEach(b=>b.setAttribute("aria-pressed",String(b.textContent===currency)));
      const paying=unit===(side==="buy"?"BTC":"QBQ");
      options.forEach((b,i)=>b.setAttribute("aria-pressed",String((i===0)===(side==="buy"))));
      hint.textContent=paying?"You pay":"You receive";
      const rows=good?snapshot.requests:[];
      const result=plan(rows,owner,side,unit,target||null), {available,items,closest,exact,total}=result;
      max=result.maxAvailable;
      use.disabled=!good || !max || (inUsd&&!x);
      availability.textContent=good?(side==="buy"?"For sale · ":"Wanted · ")+(available===null?"Above display limit":formatted(available,unit))+"  ·  Funded · 0 "+unit:"Waiting for fresh market data";
      if(rebuild&&!compact){
        const eligible=book(rows,side).filter(r=>!mine(r,owner));
        const offers=list(eligible,good?"No other wallets are offering to "+opposite(side)+" QBQ.":"Waiting for current requests.",fill,depth,()=>{depth+=10;calculate(true);});
        const alt=good&&!eligible.length&&book(rows,opposite(side)).some(r=>!mine(r,owner));
        feed.replaceChildren(block((side==="buy"?"Sellers":"Buyers")+" · "+eligible.length,side==="buy"?"receive":"send",
          eligible.length?note("Select an amount to compare combinations at the best available rate."):null,offers,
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
        matches.append(note(inUsd?"Enter a dollar amount worth at least one satoshi, with up to eight decimals.":"Use a positive decimal with up to eight decimal places."));
        return;
      }
      if(!entered){
        matches.append(note(available===0?"No open requests on the other side.":"Enter an amount or use Max to compare requests."));
        if(compact&&!max&&book(rows,opposite(side)).some(r=>!mine(r,owner)))
          matches.append(button("Switch to "+opposite(side)+" QBQ",{on:()=>change(opposite(side))}));
        return;
      }
      if(ready)matches.append(h("div",{class:"swap-avg"},h("b",null,rate(avg,true)+" sat / QBQ"), x?note("≈ "+unitUsd(avg,x,true)+" per QBQ · "+usd(sat,x)+" total"):null));
      if(total<target)matches.append(note((total?"Remaining · ":"Unmatched · ")+formatted(target-total,unit)));
      for(const r of items){
        matches.append(h("button",{type:"button",class:"public-choice"+(items.length===1?" single-match":""),on:{click:()=>details(r)}},
          h("b",null,formatted(r.qbq_qubits,"QBQ")+" · "+formatted(r.btc_sats,"BTC")),
          h("small",null,"Review match · "+rate(r,true)+" sat / QBQ"+(x?" · "+usd(r.btc_sats,x):"")),icon("swap")));
      }
      if(!exact&&closest){
        matches.append(note("Next larger request · outside your amount"),
          button(amount(closest),{small:true,on:()=>details(closest)}));
      }
      if(!exact&&!paired){
        const leftover=target-total;
        const propose=button("Request "+formatted(leftover,unit),{small:true,icon:"plus",on:()=>{
          if(!compact)c.go("echange");
          posting.querySelector("select").value=side;
          q.value=unit==="QBQ"?decimal(leftover):"";
          btc.value=unit==="BTC"?decimal(leftover):"";
          recalc();
          show("Publish request");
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
  const workspace=h("div",{class:"public-workspace qx-desk"},
    h("div",{class:"stack qx-chart-col"},chart.root,historyRail),bookRail,ticket);
  const disclaimer=h("div",{class:"qx-notice"},icon("security"),
    "Signed requests only. No funds are locked. Mainnet settlement is unavailable.");
  const board=h("div",{class:"stack qx-board"},disclaimer,workspace);
  function orderBook(a,b){
    return h("div",{class:"card public-card qx-book"},
      h("h3",null,"Order book",h("small",null,"Unfunded")),search,
      h("div",{class:"qx-ask"},"Sell requests · "+a.length),list(a,"No requests to sell QBQ."),
      h("div",{class:"qx-bid"},"Buy requests · "+b.length),list(b,"No requests to buy QBQ."));
  }
  function recent(rows) {
    return h("div",{class:"card public-card qx-records"},
      h("h3",null,"Latest requests",button("See all",{small:true,on:()=>{filter="All";show("Activity");}})),
      rows.length?rows.slice(0,5).map(r=>h("button",{class:"qx-record",type:"button",on:{click:()=>details(r)}},
        h("time",{title:stamp(r.updated)},new Date(r.updated*1000).toISOString().slice(11,16)+" UTC"),
        h("b",{class:r.side==="buy"?"qx-bid":"qx-ask"},r.side==="buy"?"Buy":"Sell"),
        h("span",null,coins(r.qbq_qubits)+" QBQ"),h("span",null,r.state))):note("Request activity will appear here."));
  }
  function paint(force=false){
    if(!alive())return;
    const good=live(), rows=good?snapshot.requests:[],a=book(rows,"buy"),b=book(rows,"sell");
    ticker(summary,status,good,a,b);
    ticker(fullSummary,fullStatus,good,a,b);
    quick.calculate();standalone.calculate(true);recalc();
    publish.disabled=!authorized();
    if(page==="Settlement & refunds"){
      if(force)body.replaceChildren(block("Settlement & refunds","refund",
        note("Requests are free to cancel before expiry. No deposit is taken, so there is nothing to refund. Open Activity, select your request and choose Cancel request."),
        notice("warn","Mainnet settlement unavailable","The earlier swap design can release Bitcoin before the buyer can recover QBQ. A matched request is never an instruction to pay."),
        note("Bitcoin and QBQ transfers remain separate. Never pay a counterparty or a recovery service to unlock a request.")));
      return;
    }
    if(!good){
      body.replaceChildren(offline?notice("warn","No fresh market data","Check your connection and clock, then refresh."):note("Reading public requests…"));
      return;
    }
    if(page==="Activity"){
      const history=snapshot.activity.filter(r=>filter==="All"||mine(r,owner));
      body.replaceChildren(block("Activity","history",group((paired?["All"]:["All","Mine"]).map(s=>button(s,{small:true,kind:s===filter?"btn-primary":"",on:()=>{filter=s;limit=20;paint();}}))),
        search,list(history,"No matching records."),note("Public records remain available for 24 hours after expiry.")));
      return;
    }
    const owned=snapshot.activity.filter(r=>mine(r,owner)&&r.expires>now()&&["matched","open"].includes(r.state));
    const yours=owned.length?block("Your requests · "+owned.length,"history",list(owned.slice(0,3),""),
      button("View all activity",{small:true,on:()=>{filter="Mine";show("Activity");}})):null;
    if(!body.contains(board))body.replaceChildren(board);
    chart.update([...a,...b].map(r=>({side:r.side,amount:BigInt(r.qbq_qubits),sats:BigInt(r.btc_sats)})),[],snapshot.time);
    const activePanel = page==="Publish request" ? posting : quick.root;
    if(!ticket.contains(activePanel))ticket.replaceChildren(activePanel);
    const activity=[...snapshot.activity].sort((a,b)=>b.updated-a.updated);
    historyRail.replaceChildren(...(yours?[yours]:[]),recent(activity));
    bookRail.replaceChildren(orderBook(a,b));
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
        owner=who.owner;
      }
      offline=false;snapshot=current;
    }catch{offline=true;snapshot=null;}
    finally{
      next=Date.now()+15000;
      fetching=false;
      if(alive() && visible() && (look!==document.activeElement || offline))paint();
    }
  }
  function tick(){
    if(!alive()||!visible()||document.hidden)return;
    if(fx&&!quoteNow()){fx=null;onFx(null);paint();}
    if(enabled && Date.now()>=fxNext)updateFx();
    if(Date.now()>next)refresh();
    if(snapshot&&!live()){snapshot=null;offline=true;paint();}
    if(pending&&!busy&&now()-pending.action.created>90)retry();
  }
  document.addEventListener("visibilitychange",tick);
  show(page);
  return {root,full,tick,accounts,quickAccounts,shortcuts,quoteNow,focus:standalone.focus,dispose(){document.removeEventListener("visibilitychange",tick);chart.dispose();disposed=true;fx=null;enabled=false;fxGeneration++;pending=null;snapshot=null;owner=null;root.replaceChildren();full.replaceChildren();}};
}
