import {referencePrice} from "/ui/price.mjs";

const stamp = t => new Date(t*1000).toLocaleString();
const sats = n => (n/100000000).toFixed(8);
const rate = t => t.btc_sats*1e8/t.qbq_qubits;
const number = n => n.toLocaleString("en-US",{maximumFractionDigits:8});
const short = id => id.slice(0,6)+"…"+id.slice(-6);
const units = n => {
  if(!/^\d{1,8}(?:\.\d{1,8})?$/.test(n))throw new Error("Enter a positive amount with up to eight decimals.");
  const [whole,fraction=""]=n.split(".");
  const amount=Number(whole)*1e8+Number(fraction.padEnd(8,"0"));
  if(!Number.isSafeInteger(amount)||amount<=0||amount>21000000*1e8)throw new Error("Enter an amount between one base unit and 21 million coins.");
  return amount;
};
function point(input,prefix){
  const match=/^([a-f0-9]{64}):(\d{1,10})$/.exec(input.value.trim());
  if(!match||/^0+$/.test(match[1])||Number(match[2])>0xffffffff)throw new Error("Enter the "+prefix.toUpperCase()+" funding txid and output index separated by a colon.");
  return {[prefix+"_txid"]:match[1],[prefix+"_index"]:Number(match[2])};
}
function reference(orders,time){
  const trades=[],quotes=[];
  for (const o of orders) {
    if(o.checked>time||time-o.checked>300)continue;
    const {terms:t,side}=o.ticket;
    const maker=side==="sell"?t.seller_qbq:t.buyer_qbq,taker=side==="sell"?t.buyer_qbq:t.seller_qbq;
    const row={...t,id:t.hashlock,maker,taker,side};
    if(o.progress.settled)trades.push({...row,at:o.settled_at});
    else if(!o.cancelled&&!o.selected&&o.progress.qbq==="locked"&&o.progress.btc==="locked"&&t.listed_at<=time)
      quotes.push({...row,expires:t.listed_at+64800});
  }
  return referencePrice(trades,quotes,time);
}

export function buildEchange(c,openReview){
  const {h,api,button,icon,notice,field,hashbox,go,openModal,confirmModal,toast,state,qbq,drawQr,paired}=c;
  const desk=(op,data={})=>api("/api/echange/"+op,data);
  const bitcoin=(op,data={})=>api("/api/bitcoin/"+op,data);
  const view=(id,...kids)=>({id,root:h("section",{id:"view-"+id,class:"view",hidden:true},kids),update:()=>{}});
  const group=(...kids)=>h("div",{class:"cluster"},kids);
  const text=s=>h("p",{class:"muted",text:s});
  const input=(placeholder,attrs={})=>h("input",{type:"text",autocomplete:"off",spellcheck:"false",placeholder,...attrs});
  const panel=(title,ic,...kids)=>h("div",{class:"card"},h("h3",null,icon(ic),title),kids);
  const action=(label,on,ic,primary=true)=>button(label,{icon:ic,on,kind:primary?"btn-primary":""});
  const metric=(label,value,desc)=>h("div",{class:"market-metric"},h("small",null,label),h("strong",null,value),h("small",null,desc));
  const empty=(label,desc,ic="swap")=>h("div",{class:"empty market-empty"},icon(ic),h("b",null,label),text(desc));
  const hold=()=>notice("warn","49-day QBQ lock","Cancellation keeps the deposit locked. After paying BTC, the buyer must claim QBQ on day 49. From day 50 a competing seller refund can take the same coins. Missing the deadline can cost the buyer the entire payment.");
  const locked=()=>notice("info","Mainnet swaps unavailable","Swap tickets work only on private test networks.");
  const preview=()=>h("div",{class:"market-notice"},icon("security"),"Private test networks · No real funds",h("span",{class:"spacer"}),button("How it works",{small:true,on:()=>go("developers")}));
  const actions=()=>group(paired||!state().app.devnet?null:action("Publish an offer",()=>go("publish"),"plus"),button("Refunds",{icon:"refund",on:()=>go("refunds")}));
  let data={orders:[],time:0},side="sell",owner=null,balance=null,busy=false,deadline=0,selected=null;
  const quote=()=>reference(data.orders,data.time);
  const current=()=>data.orders.filter(o=>o.role&&o.checked<=data.time&&data.time-o.checked<=300&&!o.cancelled&&!o.selected&&o.progress.qbq==="locked"&&o.progress.btc==="locked"&&o.ticket.terms.listed_at+64800>data.time);
  // The order book describes makers. Quick Swap describes the local wallet,
  // including when this wallet posted the offer in the first place.
  const direction=o=>o.role==="seller"?"buy":"sell";
  const orders=(dir,personal=false)=>current().filter(o=>(personal?direction(o):o.ticket.side)===dir).sort((a,b)=>(rate(a.ticket.terms)-rate(b.ticket.terms))*(dir==="sell"?1:-1));
  let external=false;
  const coreMode=()=>external||!!state()?.app.devnet||paired;
  const balanceText=()=>balance?sats(balance.sats):"Check balance";
  const book=h("div",{class:"stack"}), quick=h("div",{class:"stack"}), header=h("div",{class:"stack"});
  const echange=view("echange",header,h("div",{class:"desk-layout"},book,quick));
  const standalone=h("div",{class:"stack"}),swap=view("swap",standalone);
  const trades=view("trades"),swaps=view("swaps"),refunds=view("refunds");
  const btcPanel=h("div",{class:"stack"}),btcView=view("bitcoin",btcPanel);
  const warn=()=>state().app.devnet?preview():locked();
  function offerList(dir,personal=false){
    const rows=orders(dir,personal);
    const title=personal?(dir==="sell"?"Buy QBQ":"Sell QBQ"):(dir==="sell"?"Sell offers":"Buy offers");
    return panel(title+"  ·  "+rows.length,dir==="sell"?"send":"receive",
      h("div",{class:"offer-head"},h("span",null,"sat / QBQ"),h("span",null,"QBQ"),h("span",null,"BTC")),
      rows.length?rows.map(o=>{
        const t=o.ticket.terms;
        return h("button",{class:"offer-line "+dir,on:{click:()=>{side=direction(o);selected=t.hashlock;render();}}},
          h("b",null,number(rate(t))),h("span",null,qbq(t.qbq_qubits)),h("span",null,sats(t.btc_sats)));
      }):empty("No current offers","Verify both deposits in Your swaps. Checks expire after five minutes.",dir==="sell"?"send":"receive"));
  }
  const selectOffer=async o=>{
    const t=o.ticket.terms;
    if(!(await confirmModal({title:"Select this contract?",text:qbq(t.qbq_qubits)+" QBQ for "+sats(t.btc_sats)+" BTC. This reserves the choice locally. Settlement requires separate approval.",body:[hold()],ok:"Check both deposits"})))return;
    await desk("take",{id:t.hashlock});await load();go("swaps");
  };
  function quickPanel(){
    const options=orders(side,true);
    const o=options.find(x=>x.ticket.terms.hashlock===selected)||options[0],t=o?.ticket.terms;
    const combo=h("select",{"aria-label":"Funded offer",on:{change:e=>{selected=e.target.value;render();}}},options.length?options.map(x=>h("option",{value:x.ticket.terms.hashlock},short(x.ticket.terms.hashlock)+" · "+number(rate(x.ticket.terms))+" sat")):h("option",null,"No funded offers"));
    if(t)combo.value=t.hashlock;else combo.disabled=true;
    return panel("Quick Swap","bolt",
      h("div",{class:"seg market-side"},["sell","buy"].map(dir=>h("button",{"aria-pressed":String(side===dir),on:{click:()=>{side=dir;selected=null;render();}}},dir==="sell"?"Buy QBQ":"Sell QBQ"))),
      field("Select offer",combo),
      h("div",{class:"swap-leg"},metric("You pay",!t?"—":side==="sell"?sats(t.btc_sats):qbq(t.qbq_qubits),side==="sell"?"BTC":"QBQ"),icon("swap")),
      h("div",{class:"swap-leg"},metric("You receive",!t?"—":side==="sell"?qbq(t.qbq_qubits):sats(t.btc_sats),side==="sell"?"QBQ · Day 49":"BTC")),
      t&&t.listed_at>data.time?text("Opens "+stamp(t.listed_at)):null,
      button(paired?"Review on desktop":"Review swap",{kind:"btn-primary",icon:"bolt",disabled:paired||!o||t.listed_at>data.time,on:()=>selectOffer(o)}),
      text("Whole offers only. Verify both outpoints before releasing the secret."));
  }
  function render(){
    const price=quote(),b=state()?.wallet?.balance;
    if(!b)return;
    if(!state().app.devnet){
      document.getElementById("ovPrice").textContent="QBQ and Bitcoin accounts";
      header.replaceChildren(
        h("div",{class:"grid-2"},
          panel("QUBIQOIN","wallet",metric("Available",qbq(b.available)+" QBQ","Mainnet"),
            group(button("Receive QBQ",{icon:"receive",on:()=>go("receive")}),
              paired?null:button("Send QBQ",{icon:"send",on:()=>go("send")}))),
          panel("Bitcoin","btc",metric("Bitcoin balance",balanceText(),coreMode()?"Bitcoin Core":"Built-in wallet"),
            button("Bitcoin wallet",{icon:"btc",on:()=>go("bitcoin")}))),
        panel("Cross-chain swaps","security",
          text("QBQ and Bitcoin transfers are available separately. Trading is disabled on Mainnet because the current swap can leave the buyer without either asset."),
          h("details",null,h("summary",null,"Why swaps are restricted"),hold(),
            text("This timing applies only to swap tickets. Ordinary transfers and QBQ contracts have their own spending conditions."))));
      book.replaceChildren();quick.replaceChildren();
      return;
    }
    const bids=orders("buy"),asks=orders("sell");
    const value=price.satsPerQbq;
    const display=value===null?"No verified price":number(value)+" sat";
    document.getElementById("ovPrice").textContent="QBQ / BTC   ·   "+display+(value===null?"":"   ·   ≈ "+sats(Math.floor(value*b.available/1e8))+" BTC");
    header.replaceChildren(warn(),
      h("div",{class:"card assets-strip"},
        h("div",{class:"asset-unit"},h("img",{src:"/assets/brand/qubiqoin-tile-dark.svg",alt:"",width:40,height:40}),metric("Available QBQ",qbq(b.available),"QUBIQOIN")),
        h("div",{class:"asset-unit"},h("span",{class:"btc-coin"},icon("btc")),metric("Bitcoin balance",balanceText(),state().app.devnet?"BTC · Regtest":coreMode()?"BTC · Bitcoin Core":"BTC · Built-in")),
        button("Bitcoin wallet",{icon:"btc",on:()=>go("bitcoin")})),
      h("div",{class:"card ticker"},
        metric("QBQ price",display,price.count+" eligible settlements"),
        metric("Confidence",price.confidence+" / 100","Market coverage"),
        metric("Best bid",bids.length?number(rate(bids[0].ticket.terms))+" sat":"—",bids.length===1?"1 bid":bids.length+" bids"),
        metric("Best ask",asks.length?number(rate(asks[0].ticket.terms))+" sat":"—",asks.length===1?"1 ask":asks.length+" asks")));
    book.replaceChildren(h("div",{class:"card-head"},h("h2",null,"Order book"),actions()),
      h("div",{class:"grid-2"},offerList("sell"),offerList("buy")),
      panel("Price protection","security",text(price.reason),text("A listing alone cannot set the price. Settled trades must meet size, diversity and timing thresholds. Funded quotes can move the estimate by at most 1%.")));
    quick.replaceChildren(quickPanel());
    standalone.replaceChildren(warn(),h("div",{class:"grid-side"},h("div",{class:"stack"},offerList(side,true),orders(side,true).length?hold():null),quickPanel()));
    function list(target,match,explanation){
      const rows=data.orders.filter(match);
      target.root.replaceChildren(warn(),...(rows.length?rows.map(orderCard):[empty("No matching contracts",explanation,"history")]),actions());
    }
    list(trades,o=>o.progress.settled,"Both claims must be confirmed before a swap appears here.");
    list(swaps,o=>!o.progress.settled,"Build a contract or add a ticket from your trading partner.");
    list(refunds,o=>!o.progress.settled&&(o.cancelled||data.time>=o.ticket.terms.listed_at+64800||o.progress.can_refund_btc||o.progress.btc==="refunded"||o.progress.qbq==="refunded"),"Cancelled or expired tickets will appear with their original refund times.");
    if(data.orders.some(o=>!o.progress.settled)) refunds.root.append(hold());
    if (!paired) refunds.root.append(button("Recover an unfilled deposit",{icon:"refund",on:()=>go("publish")}));
  }
  function orderCard(o){
    const {terms:t,deposits:d}=o.ticket,p=o.progress,id=t.hashlock;
    const run=async(op,options={})=>{
      let r;
      try{r=await desk(op,{id,...options});}
      catch(error){if(op.endsWith("btc"))await load();throw error;}
      if(r.kind){openReview(r);return;}
      await load();
      toast(op.endsWith("btc")?"Bitcoin transaction sent. Verify spends after six confirmations.":"Contract updated.");
    };
    const buttons=[button("Verify spends",{icon:"refresh",on:()=>{
      const q=input("Confirmed QBQ spend txid",{value:o.qbq_spend||""}),b=input("Confirmed BTC spend txid",{value:o.btc_spend||""});
      openModal({title:"Recheck both chains",body:[text("Leave an input empty only if the deposit is still unspent."),field("QBQ spend",q),field("BTC spend",b)],actions:[action("Verify",async()=>{await run("refresh",{qbq_spend:q.value.trim(),btc_spend:b.value.trim()});c.closeModal();})]});
    }})];
    if(!o.cancelled&&!p.settled)buttons.push(button("Cancel listing",{on:async()=>{
      if(await confirmModal({title:"Cancel this local listing?",text:"The two on-chain locks remain. Notify your partner separately. Keep the ticket for recovery.",ok:"Cancel listing",danger:true}))await run("cancel");
    }}));
    const seller=o.role==="seller",buyer=o.role==="buyer";
    const checkRefund=p.can_refund_btc||(["locked","confirming"].includes(p.btc)&&data.time>t.listed_at+86400);
    for(const [op,label,valid] of [
      ["claim-btc","Claim Bitcoin",seller&&p.can_claim_btc&&o.selected&&!o.cancelled&&data.time<t.listed_at+64800],
      ["refund-btc","Check and refund Bitcoin",buyer&&checkRefund],
      ["claim-qbq","Claim QBQ",buyer&&p.can_claim_qbq],
      ["refund-qbq","Refund QBQ",seller&&p.can_refund_qbq]
    ]){
      if(valid)buttons.push(action(label,async()=>{
        const detail=op==="refund-btc"?"Bitcoin Core must confirm the deposit is unspent and its median time has passed the deadline.":"A claim reveals the secret and enables the QBQ buyer to redeem from day 49.";
        if(op.endsWith("btc") && !(await confirmModal({title:label+" on regtest?",text:"Pay your connected Bitcoin Core wallet from "+sats(t.btc_sats)+" BTC at 2 sat/vB. "+detail,ok:"Sign and broadcast"})))return;
        await run(op,{confirmed:true});
        if(op.endsWith("btc"))c.tone("sent");
      }));
    }
    return panel(short(id)+(seller?" · You sell QBQ":buyer?" · You buy QBQ":" · Check keys")+(o.cancelled?" · Cancelled":o.selected?" · Selected":""),"swap",
      h("div",{class:"grid-2"},metric("QBQ · "+p.qbq,qbq(t.qbq_qubits),"Buyer from "+stamp(t.listed_at+49*86400)+" · Seller refund "+stamp(t.listed_at+50*86400)),metric("BTC · "+p.btc,sats(t.btc_sats),"Refund after "+stamp(t.listed_at+86400))),
      text("Last checked "+stamp(o.checked)+". Recheck after confirmations or a reorganization."),
      p.btc==="spending"?text("Bitcoin spend pending. Check the saved transaction ID in Bitcoin Core. Clear it in Verify spends only if the deposit is unspent."):null,
      h("details",null,h("summary",null,"Public ticket and transaction IDs"),hashbox(JSON.stringify(o.ticket),"Copy ticket"),hashbox(d.qbq_txid+":"+d.qbq_index,"QBQ"),hashbox(d.btc_txid+":"+d.btc_index,"BTC"),o.btc_spend?hashbox(o.btc_spend,"BTC spend"):null,o.qbq_spend?hashbox(o.qbq_spend,"QBQ spend"):null),
      paired?null:group(buttons));
  }
  async function load(){
    const active=state()?.active;
    if(!state()?.app?.devnet || !active || busy)return;
    busy=true;
    try{const r=await api("/api/echange");if(state()?.unlocked&&active===state().active){
      const hadOffers=current().length>0;
      data=r;
      if(!hadOffers&&current().length)side=direction(current()[0]);
      render();deadline=Date.now()+15000;
    }}
    finally{busy=false;}
  }
  function psbt(r){
    openModal({title:"Unsigned Bitcoin payment",body:[text(sats(r.sats)+" BTC · fee "+r.fee+" sat"),hashbox(r.address,"Address"),text("Verify outputs and fees independently, then sign and broadcast in Bitcoin Core. This unsigned file can reveal account information."),hashbox(r.psbt,"Copy PSBT")],actions:[button("Done",{on:c.closeModal})]});
  }
  function showBitcoinReview(plan,wallet){
    const pass=input("Wallet password",{type:"password",maxlength:1024});
    let submitted=false;
    const request={wallet,review:plan.review};
    openModal({title:"Review Bitcoin payment",body:[
      notice("warn","Bitcoin mainnet","Check the full address and total. You have two minutes to confirm. Bitcoin payments are irreversible."),
      field("Recipient",hashbox(plan.address,"Copy")),
      metric("Send",sats(plan.sats)+" BTC",plan.inputs+" input(s) · "+plan.rate+" sat/vB requested"),
      metric("Network fee",sats(plan.fee)+" BTC",sats(plan.change)+" BTC returns to your account"),
      metric("Total",sats(plan.sats+plan.fee)+" BTC","Exact debit including the fee"),
      field("Wallet password",pass)
    ],actions:[button("Cancel",{on:c.closeModal}),action("Sign and send Bitcoin",async()=>{
      if(!pass.value)throw new Error("Enter your wallet password.");
      if(submitted||wallet!==owner)throw new Error("Review the payment again.");
      submitted=true;
      const job=bitcoin("account-send",{...request,confirmed:true,password:pass.value});
      pass.value="";
      openModal({title:"Sending Bitcoin",locked:true,body:[text("Checking the payment and broadcasting. Keep this window open."),hashbox(plan.txid,"Copy ID")]});
      let result;
      try{result=await job;}
      catch(e){
        if(e.status===400){if(wallet===owner)c.closeModal();throw e;}
      }
      if(wallet!==owner)return;
      balance=null;
      renderBitcoin();render();
      const accepted=result?.accepted===true&&result.txid===plan.txid;
      if(accepted)c.tone("sent");
      openModal({title:accepted?"Broadcast accepted":"Broadcast unconfirmed",body:[
        notice(accepted?"ok":"warn",accepted?"Waiting for confirmations":"Check this transaction before sending again",
          accepted?"The provider accepted your signed transaction. Refresh your balance to check for change.":"The network may have received your payment. Save this ID and verify its status independently before retrying."),
        hashbox(plan.txid,"Copy ID")
      ],actions:[button("Done",{on:c.closeModal})]});
    },"send")],onClose:()=>{
      pass.value="";
      if(!submitted)bitcoin("account-discard",request).catch(()=>{});
    }});
  }
  function renderBitcoin(){
    const core=coreMode(),wallet=owner;
    const current=()=>owner===wallet&&coreMode()===core;
    const call=op=>core?bitcoin(op):bitcoin("account-"+op,{wallet});
    const to=input("Bitcoin address"),amount=input("0.00000000",{inputmode:"decimal"});
    const fee=input("2",{type:"number",min:1,max:100,step:1,inputmode:"numeric"});
    fee.value="2";
    const toggle=()=>{external=!external;balance=null;renderBitcoin();render();};
    const add=async()=>{
      const r=await call("receive"),matrix=await api("/api/qr?d="+encodeURIComponent(r.address));
      if(!current())return;
      openModal({title:core?"Receive BTC · Bitcoin Core · "+r.network:"Receive Bitcoin · Mainnet",body:[
        core?notice("warn","Separate backup","Funds go to your Bitcoin Core wallet. Keep its own backup."):
          notice("warn","Bitcoin mainnet only","Send BTC over the Bitcoin network. This fixed address belongs to the selected wallet. Its QUBIQOIN recovery phrase restores this account. Reuse links your payments."),
        h("div",{class:"btc-qr"},drawQr(matrix)),hashbox(r.address,"Copy address"),
        core?null:text("This address works offline. Refresh the balance after a confirmation.")
      ],actions:[button("Close",{on:c.closeModal})]});
    };
    const update=async()=>{
      const result=await call("status");
      if(!current())return;
      balance=result;renderBitcoin();render();
    };
    const review=async()=>{
      const rate=Number(fee.value);
      if(!Number.isInteger(rate)||rate<1||rate>100)throw new Error("Use a whole fee rate from 1 to 100 sat/vB.");
      const result=await bitcoin("account-review",{wallet,address:to.value.trim(),amount:amount.value.trim(),rate});
      if(current())showBitcoinReview(result,wallet);
    };
    btcPanel.replaceChildren(panel(core?"Bitcoin Core":"Bitcoin · Built-in account","btc",
      metric(state().app.devnet?"Regtest":"Mainnet",balanceText(),balance?"BTC · "+sats(balance.pending)+" pending":core?"Local node":"BTC · Local keys"),
      core?null:text("Your receiving address is available offline. Refreshing or sending shares your Bitcoin address and IP with Blockstream. It reports confirmations and relays signed transactions."),
      group(paired?null:action("Add Bitcoin",add,"plus"),action("Refresh balance",update,"refresh",paired))),
      paired?text("Use the desktop window for addresses and payments."):panel("Send Bitcoin","send",
        field("Recipient",to),field("BTC amount",amount),
        core?text("Prepare an unsigned PSBT at 2 sat/vB. Review and sign separately in Bitcoin Core."):field("Fee rate · sat/vB",fee,"1–100 sat/vB. Only confirmed funds are available."),
        core?action("Prepare PSBT",async()=>psbt(await bitcoin("psbt",{address:to.value.trim(),amount:amount.value.trim()})),"send"):action("Review payment",review,"send")),
      panel(core?"Local connection":"Account and backup","node",
        text(core?"Connect a synchronized local Bitcoin Core wallet named qubiqoin. Keep its backup separately. The built-in account has a different address and balance.":"One native SegWit address per wallet. Keep your recovery words safe. If you previously used Bitcoin Core, your funds remain in that separate wallet."),
        paired||state().app.devnet?null:button(core?"Use built-in Bitcoin":"Use Bitcoin Core",{on:toggle})));
  }
  btcView.shown=renderBitcoin;
  const pub=view("publish");
  function publishing(){
    if(!state().app.devnet||paired){pub.root.replaceChildren(paired?text("Create contracts in the desktop window."):locked());return;}
    const sell=h("select",null,h("option",{value:"sell"},"Sell QBQ"),h("option",{value:"buy"},"Buy QBQ"));
    const q=input("QBQ"),b=input("BTC"),key=input("Partner QBQ key ID"),pk=input("Partner Bitcoin public key"),hash=input("Seller hashlock");
    const raw=h("textarea",{rows:5,placeholder:"Paste public terms or a public ticket",spellcheck:"false","aria-label":"Public contract terms"});
    const qp=input("QBQ txid:index"),bp=input("Bitcoin txid:index"),own=h("div",{class:"stack-sm"}),review=h("div",{class:"stack"});
    const qSpend=input("Confirmed QBQ spend txid"),bSpend=input("Confirmed BTC spend txid");
    let keys=null;
    const read=()=>{try{const r=JSON.parse(raw.value);return r.terms||r;}catch{throw new Error("Paste a valid JSON ticket or build terms first.");}};
    const importTicket=()=>{try{const r=JSON.parse(raw.value);if(r.deposits){const d=r.deposits;qp.value=d.qbq_txid+":"+d.qbq_index;bp.value=d.btc_txid+":"+d.btc_index;}}catch{/* allow typing */}review.replaceChildren();};
    raw.addEventListener("input",importTicket);
    sell.addEventListener("change",()=>review.replaceChildren());
    const build=async()=>{
      if(!keys)throw new Error("Generate your public keys first.");
      const seller=sell.value==="sell";
      const terms={qbq_qubits:units(q.value),btc_sats:units(b.value),listed_at:Math.floor(Date.now()/1000)+5400,
        hashlock:seller?keys.hashlock:hash.value.trim(),seller_qbq:seller?keys.qbq:key.value.trim(),buyer_qbq:seller?key.value.trim():keys.qbq,
        seller_btc:seller?keys.btc:pk.value.trim(),buyer_btc:seller?pk.value.trim():keys.btc};
      raw.value=JSON.stringify(terms);qp.value="";bp.value="";await inspect();
    };
    const inspect=async()=>{
      const source=raw.value,role=sell.value,seller=role==="sell",terms=read(),p=await desk("preview",{terms});
      if(raw.value!==source||role!==sell.value)return;
      const saved=h("input",{type:"checkbox"});
      const run=async(op,replace=false)=>{
        if(raw.value!==source||role!==sell.value)throw new Error("Inspect these terms again.");
        if(!saved.checked&&op!=="import")throw new Error("Keep an offline copy of the public ticket, descriptor and wallet backup.");
        if(replace&&!(await confirmModal({title:"Replace an unsigned Bitcoin PSBT?",text:"The original file can still be signed. Confirm in Bitcoin Core that no payment was sent and discard all earlier copies. Signing twice could fund the contract twice.",ok:"Create replacement",danger:true})))return;
        if(op==="recover-qbq"&&!(await confirmModal({title:"Unfilled contract only",text:"Confirm that no Bitcoin was ever received. A paid seller must allow the buyer to claim.",ok:"Review refund"})))return;
        const result=await desk(op,{terms,seller,backed_up:saved.checked,qbq_point:qp.value.trim(),unpaid:op==="recover-qbq",replace_psbt:replace});
        if(op==="import")toast("Descriptor imported. Allow your wallet to rescan.");
        else if(op==="bitcoin")psbt(result);else openReview(result);
      };
      review.replaceChildren(panel("Verify contract","security",
        text(qbq(terms.qbq_qubits)+" QBQ for "+sats(terms.btc_sats)+" BTC · Starts "+stamp(terms.listed_at)),hashbox(JSON.stringify(terms),"Copy terms"),
        hashbox(p.qbq_address,"QBQ lock"),hashbox(p.btc_address,"BTC lock"),
        h("details",null,h("summary",null,"Descriptor and refund times"),hashbox(p.qbq_descriptor,"Copy descriptor"),
          text("BTC claim cutoff "+stamp(p.btc_claim_before)+" · refund "+stamp(p.btc_refund_at)),text("QBQ claim "+stamp(p.qbq_claim_at)+" · refund "+stamp(p.qbq_refund_at))),
        button("Import descriptor",{on:()=>run("import")}),
        h("label",{class:"switch"},saved,"I backed up the descriptor, public terms and encrypted wallet."),
        seller?group(action("Review QBQ funding",()=>run("fund")),button("Unfilled QBQ refund",{on:()=>run("recover-qbq")})):
          group(action("Prepare BTC PSBT",()=>run("bitcoin")),button("Replace unsigned PSBT",{on:()=>run("bitcoin",true)}))));
    };
    const add=async recovery=>{
      const obj=JSON.parse(raw.value);
      const ticket={terms:read(),side:obj.side||sell.value,deposits:{...point(qp,"qbq"),...point(bp,"btc")}};
      await desk("publish",{ticket,recovery,qbq_spend:qSpend.value.trim(),btc_spend:bSpend.value.trim()});await load();go(recovery?"refunds":"echange");
      toast("Ticket saved locally. Share its public copy directly with your partner.");
    };
    pub.root.replaceChildren(hold(),h("div",{class:"grid-2"},
      panel("01   ·   Public keys","key",field("Your role",sell),text("Exchange public keys privately with your partner. The seller creates the terms. Use new keys for every offer."),
        action("Generate public keys",async()=>{keys=await desk("keys");own.replaceChildren(hashbox(keys.qbq,"QBQ key ID"),hashbox(keys.btc,"BTC public key"),hashbox(keys.hashlock,"Seller hash"));},"key"),own,
        h("div",{class:"grid-2"},field("QBQ amount",q),field("BTC amount",b)),field("Partner QBQ",key),field("Partner BTC",pk),field("Hashlock if buying",hash),
        action("Build terms",build,"swap")),
      h("div",{class:"stack"},panel("02   ·   Contract","book",text("Build or paste terms. Import the descriptor before funding. New contracts open in 90 minutes."),raw,action("Inspect terms",inspect,"search")),review,
        panel("03   ·   Funded offer","lock",text("Fund QBQ first. Enter its output below for the Bitcoin payment. Each deposit needs six confirmations before the offer opens."),field("QBQ outpoint",qp),field("BTC outpoint",bp),
          h("details",null,h("summary",null,"Recovery with existing claims or refunds"),field("QBQ spend",qSpend),field("BTC spend",bSpend)),
          group(action("Verify and publish locally",()=>add(false)),button("Recover ticket",{on:()=>add(true)})),text("This bilateral order book exchanges public tickets directly between the named wallets. Cancellation hides a local offer only.")))));
  }
  let previous=null;
  c.onState(s=>{
    if(!s.unlocked||s.active!==owner){
      owner=s.unlocked?s.active:null;deadline=0;data={orders:[],time:0};balance=null;external=false;selected=null;
      pub.root.replaceChildren();btcPanel.replaceChildren();previous=null;
      if(owner){publishing();renderBitcoin();}
    }
    if(owner&&!document.hidden){
      if(s.app.devnet && Date.now()>deadline){deadline=Date.now()+15000;load().catch(c.fail);}
      if(previous!==s.wallet.balance.available){previous=s.wallet.balance.available;render();}
    }
  });
  return {echange,swap,publish:pub,swaps,trades,refunds,bitcoin:btcView};
}
