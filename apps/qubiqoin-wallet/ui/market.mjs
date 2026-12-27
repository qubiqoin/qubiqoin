import { marketSnapshot, action, allowed, decimal, fresh, idOK, lookupId, mine, now, sameRow } from "./market-model.mjs";
import { readFx } from "./market-math.mjs";

const stamp = t => new Date(t * 1000).toLocaleString();
const brief = id => id.slice(0, 8) + "…" + id.slice(-8);
const terms = row => decimal(row.qbq_qubits) + " QBQ for " + decimal(row.btc_sats) + " BTC";
const closed = row => row.state === "cancelled" || row.state === "expired" || row.expires <= now();

// Mainnet v1 has no funded offer protocol. Legacy rows can be inspected
// or withdrawn by a participant. They never affect either account balance.
export function marketPanel(c, wallet, visible, onFx) {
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
  const root = h("div",{class:"stack public-market",id:"market-archive"},accounts,
    h("div",{class:"archive-layout"},
      h("section",{class:"card archive-card"},
        h("div",{class:"card-head"},h("h2",null,icon("history"),"Request archive"),
          group(status,button("Refresh",{small:true,icon:"refresh",on:()=>refresh(true)}))),
        h("div",{class:"archive-filters"},paired?null:h("div",{class:"seg",role:"group","aria-label":"Show requests"},tabs),search),
        receipt,rows),
      h("div",{class:"stack"},shortcuts,
        h("div",{class:"card archive-guide"},
          h("h3",null,icon("security"),"Cancellations only"),
          note("Mainnet trading is closed. Earlier requests never locked QBQ or Bitcoin."),
          note("Either participant can cancel before expiry. This publishes a signature and moves no funds."),
          paired?note("Use the desktop wallet to cancel."):null,
          button("Bitcoin account",{icon:"btc",on:()=>c.go("bitcoin")})))));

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
    if(snapshot&&!fresh(snapshot)){snapshot=null;paint();}
    if(pending&&!busy&&late(pending))retry();
    if(Date.now()>=next)void refresh();
  }
  return {root,accounts,shortcuts,tick,quoteNow,dispose(){
    disposed=true;owner=null;snapshot=null;pending=null;fx=null;root.replaceChildren();
  }};
}
