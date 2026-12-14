import { marketSnapshot, action, allowed, book, decimal, fresh, idOK, link, lookupId, mine, now, parseUnits, rate, sameRow, suggest } from "./market-model.mjs";

const stamp = t => new Date(t * 1000).toLocaleString();
const brief = id => id.slice(0, 7) + "…" + id.slice(-6);
const labels = { publish:"Publish request", match:"Match request", cancel:"Cancel request" };
const amount = r => decimal(r.qbq_qubits) + " QBQ for " + decimal(r.btc_sats) + " BTC";
const opposite = side => side === "buy" ? "sell" : "buy";

export function marketPanel(c, wallet, visible) {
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
  const root = h("div",{class:"stack public-market"},h("div",{class:"public-heading"},
    h("h2",null,"QBQ / BTC"),status),summary,nav,receipt,body);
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
    quote.textContent=r.qbq_qubits && r.btc_sats ? "Requested rate · "+rate(r)+" sat / QBQ" : "Minimum 0.001 QBQ and 0.00002000 BTC. Up to eight decimals.";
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
      h("strong",null,amount(row)),note(rate(row)+" sat / QBQ · Expires "+stamp(row.expires)),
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
        note(rate(a)+" sat / QBQ · Expires "+stamp(a.expires)),a.id?hashbox(a.id,"Copy ID"):null,
        note("Your public market ID"),hashbox(owner),
        notice("info","Public signature only","No funds are locked or transferred. Your ID, the terms and signatures can be copied by anyone."),
        field("Confirm with your wallet password",password)],actions:[button("Back",{on:closeModal}),sign],
        onClose:()=>{password.value="";if(!approved && alive())call("discard",{token:r.token}).catch(()=>{});}});
    }finally{busy=false;}
  }

  function list(rows,empty){
    const table=ui("public-rows");
    table.append(h("div",{class:"public-line public-legend"},["sat / QBQ","QBQ","BTC","State"].map(t=>h("span",null,t))));
    if(!rows.length)table.append(h("div",{class:"public-blank"},icon("swap"),note(empty)));
    for(const r of rows.slice(0,limit)){
      table.append(h("button",{type:"button",class:"public-line "+r.side,on:{click:()=>details(r)}},
        h("b",null,rate(r)),h("span",null,decimal(r.qbq_qubits)),h("span",null,decimal(r.btc_sats)),
        h("span",null,r.state),h("small",null,(mine(r,owner)?"Yours · ":"")+(r.side==="buy"?"Buy":"Sell")+" · "+brief(r.id)+" · "+stamp(r.updated))));
    }
    if(rows.length>limit)table.append(button("Show more",{small:true,on:()=>{limit+=20;paint();}}));
    return table;
  }
  function planner(compact){
    let side="buy";
    const qty=input("0.00");
    qty.setAttribute("aria-label","Quick Swap amount");
    qty.inputMode="decimal";
    const units=h("select",{"aria-label":"Quick Swap currency"},["QBQ","BTC"].map(x=>h("option",{value:x},x)));
    const direction=ui("seg public-direction");
    const output=ui("public-output"), matches=ui("stack-sm");
    output.setAttribute("aria-live","polite");
    const hint=note(""), availability=note("");
    const use=button("Max",{small:true,on:()=>{
      const available=quote().available;
      if(available && available<=2100000000000000){qty.value=decimal(available);calculate();}
    }});
    const options=["buy","sell"].map(dir=>{
      const b=h("button",{type:"button",on:{click:()=>{side=dir;calculate();}}},dir==="buy"?"Buy QBQ":"Sell QBQ");
      return b;
    });
    direction.replaceChildren(...options);
    const root=block("Quick Swap","bolt",direction,availability,
      h("div",{class:"public-value"},h("div",{class:"public-caption"},hint,units,use),qty),
      output,matches,
      note("Up to three whole requests. Each match needs a separate signature. No coins move."));
    root.classList.add("public-planner");
    function quote(){
      const target=qty.value.trim()?parseUnits(qty.value,1):null;
      return suggest(live()?snapshot.requests:[],owner,side,units.value,target);
    }
    function calculate(){
      const good=live(), unit=units.value, other=unit==="QBQ"?"BTC":"QBQ";
      const entered=!!qty.value.trim(), target=entered?parseUnits(qty.value,1):null;
      const paying=unit===(side==="buy"?"BTC":"QBQ");
      options.forEach((b,i)=>b.setAttribute("aria-pressed",String((i===0)===(side==="buy"))));
      hint.textContent=paying?"You pay":"You receive";
      const result=quote(), {available,items,closest,exact,total}=result;
      const formatted=(n,u)=>decimal(n).replace(/(\.\d*?[1-9])0+$|\.0+$/,"$1")+" "+u;
      use.disabled=!good || !available || available>2100000000000000;
      availability.textContent=good?"Open interest · "+(available===null?"Above display limit":formatted(available,unit))+"  ·  Funded · 0 "+unit:"Waiting for fresh market data";
      output.replaceChildren();matches.replaceChildren();
      const invalid=entered&&!target;
      const ready=good&&entered&&!invalid&&items.length>0;
      output.append(metric(paying?"You would receive":"You would pay",ready?formatted(result.other,other):"—",
        ready?(exact?"Exact amount":"Closest within amount")+" · "+formatted(total,unit)+" in "+items.length+" request"+(items.length>1?"s":""):""));
      if(!good)return;
      if(invalid){
        matches.append(note("Use a positive decimal with up to eight decimal places."));
        return;
      }
      if(!entered){
        matches.append(note(available===0?"No open requests on the other side.":"Enter an amount to compare the best available combinations."));
        return;
      }
      if(total<target)matches.append(note((total?"Remaining · ":"Unmatched · ")+formatted(target-total,unit)));
      for(const r of items){
        matches.append(h("button",{type:"button",class:"public-choice",on:{click:()=>details(r)}},
          h("b",null,formatted(r.qbq_qubits,"QBQ")+" · "+formatted(r.btc_sats,"BTC")),
          h("small",null,rate(r)+" sat / QBQ · "+brief(r.id)),icon("chevron")));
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
    qty.addEventListener("input",calculate);
    units.addEventListener("change",calculate);
    calculate();
    return {root,calculate,focus(){qty.focus();}};
  }
  const quick=planner(true), standalone=planner(false);
  const full=ui("stack public-market");
  const fullRows=ui("stack");
  full.append(h("div",{class:"public-workspace"},fullRows,standalone.root));
  const rails=ui("stack"), workspace=h("div",{class:"public-workspace"},rails,quick.root);
  const disclaimer=()=>note("Requests show interest only. No funds are locked. Mainnet settlement is unavailable.");
  function orderBook(a,b){
    return h("div",{class:"public-books"},
      block("Sell requests · "+a.length,"send",list(a,"No requests to sell QBQ.")),
      block("Buy requests · "+b.length,"receive",list(b,"No requests to buy QBQ.")));
  }
  function paint(force=false){
    if(!alive())return;
    const good=live(), rows=good?snapshot.requests:[],a=book(rows,"buy"),b=book(rows,"sell");
    status.replaceChildren(c.pill(good?"ok":offline?"warn":"",good?"Updated "+new Date(snapshot.time*1000).toLocaleTimeString():offline?"Unavailable":"Connecting"),
      button("Refresh",{small:true,on:refresh}));
    summary.replaceChildren(metric("Best sell request",a.length?rate(a[0]):"—","sat / QBQ"),
      metric("Best buy request",b.length?rate(b[0]):"—","sat / QBQ"),
      metric("Verified price","—","No settled trades"),
      metric("Open requests",good?String(a.length+b.length):"—","Public · Mainnet"));
    quick.calculate();standalone.calculate();
    fullRows.replaceChildren(...(good?[orderBook(a,b),disclaimer()]:[note(offline?"No fresh market data.":"Reading public requests…")]),button("Refresh",{on:refresh}));
    publish.disabled=!authorized();
    if(page==="Publish request"){
      if(force || !body.contains(posting))body.replaceChildren(posting);
      return;
    }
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
    rails.replaceChildren(orderBook(a,b),search,disclaimer());
    if(!body.contains(workspace))body.replaceChildren(workspace);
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
    if(Date.now()>next)refresh();
    if(snapshot&&!live()){snapshot=null;offline=true;paint();}
    if(pending&&!busy&&now()-pending.action.created>90)retry();
  }
  show(page);
  return {root,full,tick,focus:standalone.focus,dispose(){disposed=true;pending=null;snapshot=null;owner=null;root.replaceChildren();full.replaceChildren();}};
}
