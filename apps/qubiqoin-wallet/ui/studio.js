import {drawQidCard} from "/assets/qid-card.js";
import {neuralMap, countryList, sizeBars} from "/ui/netmap.js";
import * as live from "/ui/live.js";

const tab = (id,label,icon,sub) => ({id,label,icon,title:label,sub});
export const studioTabs = {
  exchange: [
    {group:"Echange"},
    tab("echange","Echange","dash","QBQ / BTC  ·  Bilateral order book and verified settlements"),
    tab("swap","Quick Swap","bolt","Choose a funded offer and review both legs before settlement."),
    tab("publish","Publish an offer","plus","Build a two-chain contract and share the public terms directly."),
    tab("swaps","Your swaps","swap","Track funding, claims and the time left on each chain."),
    tab("trades","Trade history","history","Completed exchanges with a claim on each chain."),
    tab("refunds","Refunds","refund","Cancelled and expired orders keep their original deadlines."),
    tab("bitcoin","Bitcoin","btc","Your local Bitcoin Core wallet. Keep its backup separately."),
  ],
  network:[tab("map","Network map","globe","Country totals from your DNA. No peer addresses.")],
  tools:[
    {group:"Community"},
    tab("talks","Talks","chat","Public conversation. Keep wallet information private."),
    tab("news","News","list","Release notes and network updates"),
    {group:"Tools"},
    tab("developers","Developer Center","code","Documentation, network tools and integration guides"),
    tab("console","Console","term","Local, read-only commands. Press Tab to complete a command."),
    tab("chrome","Chrome","box","Connect your browser without sharing keys."),
  ]
};

export async function showCard(c,name,address) {
  const {h,api,button,hashbox,openModal,state}=c;
  const account=state().active, network=state().app.network;
  const matrix=await api("/api/qr?d="+encodeURIComponent(address));
  if (!state()?.unlocked || state().active!==account) return;
  const canvas=h("canvas",{class:"identity-card","aria-label":"Public address card"});
  drawQidCard(canvas,{name,address,network,matrix});
  const png=()=>new Promise((resolve,reject)=>canvas.toBlob(blob=>blob?resolve(blob):reject(new Error("PNG export failed.")),"image/png"));
  const filename=(name||"QBQ")+"-"+network+".png";
  openModal({title:name||"Receiving card",wide:true,body:[canvas,hashbox(address,"Copy address"),
    h("p",{class:"faint",text:"Only public information is included. Always check the address and current name record before paying."})],
    actions:[
      name?button("Copy Q-ID",{on:b=>c.copyChecked(name,b)}):null,
      navigator.share?button("Share",{on:async()=>{const file=new File([await png()],filename,{type:"image/png"}); if (!navigator.canShare?.({files:[file]})) throw new Error("Save the PNG and share it as a file."); await navigator.share({files:[file]});}}):null,
      button("Save PNG",{icon:"download",kind:"btn-primary",on:async()=>{const url=URL.createObjectURL(await png());const a=h("a",{download:filename,href:url});document.body.append(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(url),30000);}})
    ].filter(Boolean)});
}

function consoleView(c, view) {
  const {h,api,state,button}=c;
  const output=h("div",{class:"term-out",role:"log"});
  const input=h("input",{id:"terminal",autocomplete:"off",spellcheck:"false",placeholder:"Type help or select a command","aria-label":"Console command"});
  const hint=h("div",{class:"term-hints cluster"});
  const methods={
    help:["List commands or explain one",arg=>arg ? methods[arg]?.[0]||"Unknown command" : Object.entries(methods).map(([k,[d]])=>k.padEnd(21)+d).join("\n")],
    getblockchaininfo:["Network, height and verification",()=>state().chain],
    getblockcount:["Verified block height",()=>state().chain.height],
    getconnectioncount:["Connected peers",()=>state().chain.peers],
    getnetworkinfo:["Network and node details",()=>api("/api/dna/details")],
    getmininginfo:["Miner status",()=>state().miner],
    getwalletinfo:["Wallet balances in qubits",()=>state().wallet.balance],
    getbalance:["Spendable QBQ",()=>c.qbq(state().wallet.balance.spendable??state().wallet.balance.available)+" QBQ"],
    getaddress:["Current public receiving address",()=>state().wallet.receive.current],
    listtransactions:["Recent transactions, limit 1 to 50",arg=>state().wallet.history.slice(0,Math.max(1,Math.min(50,Number(arg)||10)))],
    gettransaction:["Wallet transaction by txid",id=>api("/api/history/detail?id="+encodeURIComponent(id))],
    listnames:["Q-ID names",()=>state().wallet.names],
    resolve:["Look up a Q-ID name",arg=>api("/api/qid/lookup?name="+encodeURIComponent(arg))],
    validateaddress:["Check a QBQ address or Q-ID",arg=>api("/api/send/check",{recipient:arg})],
    getmarketinfo:["Local Echange book",()=>api("/api/echange")],
    getbtcinfo:["Read Bitcoin Core balances",()=>api("/api/bitcoin/status",{})],
    clear:["Clear output and history",()=>reset()],
  };
  let history=[], pointer=0, generation=0;
  function line(text,cls="") {
    output.append(h("pre",{class:cls,text}));
    while(output.children.length>120) output.firstChild.remove();
    output.scrollTop=output.scrollHeight;
  }
  function reset(){
    generation++;history=[];pointer=0;input.value="";output.replaceChildren();
    line("QUBIQOIN   /   "+(state()?.app.network||"").toUpperCase()+"   ·   LOCAL SESSION","term-title");
    line("Never enter passwords, recovery words or private keys. Use help for available commands.");
  }
  function suggest() {
    const word=input.value.toLowerCase().trim();
    const options=word ? Object.keys(methods).filter(k=>k.startsWith(word)) : ["help","getblockchaininfo","getbalance","listtransactions","clear"];
    hint.replaceChildren(...options.slice(0,6).map(key=>button(key,{small:true,on:()=>{input.value=key;input.focus();suggest();}})));
    return options;
  }
  async function run(){
    const text=input.value.trim(), [cmd,arg="",...rest]=text.split(/\s+/);
    input.value=""; suggest();
    const test={help:/^[a-z]*$/,listtransactions:/^\d{0,2}$/,gettransaction:/^[0-9a-f]{64}$/,resolve:/^[a-z0-9-]{3,32}(?:\.q)?$/,validateaddress:/^(?:[a-z0-9-]{3,32}(?:\.q)?|[dt]?qbq1[a-z0-9]{59})$/};
    if (!Object.hasOwn(methods,cmd)||rest.length||!(test[cmd]||/^$/).test(arg)){line("Unknown command or invalid argument. Input discarded.","term-error");return;}
    const gen=generation;history.push(text);history=history.slice(-50);pointer=history.length;line("› "+text,"term-title");
    try {
      const result=await methods[cmd][1](arg);
      if (gen===generation && result!==undefined) line(typeof result==="string"?result:JSON.stringify(result,null,2).slice(0,30000));
    } catch(e){ if(gen===generation)line(e.message,"term-error"); }
  }
  input.addEventListener("input",suggest);
  input.addEventListener("keydown",e=>{
    if(e.key==="Tab" && input.value && suggest().length===1){e.preventDefault(); input.value=suggest()[0]+" ";}
    if(e.key==="Enter"){e.preventDefault();run();}
    if(["ArrowUp","ArrowDown"].includes(e.key)){
      e.preventDefault(); pointer=Math.max(0,Math.min(history.length,pointer+(e.key==="ArrowUp"?-1:1)));input.value=history[pointer]||"";suggest();
    }
  });
  const v=view("console",h("div",{class:"terminal"},output,h("div",{class:"term-entry"},h("b",null,"›"),input,button("Run",{on:run}))),hint);
  reset();suggest();v.shown=()=>input.focus();
  let owner=state().active;
  c.onState(s=>{if(!s.unlocked||s.active!==owner){owner=s.active;reset();}});
  return v;
}

export function buildStudio(c){
  const {h,button,icon,notice,api,put,go,openLink,openModal,hashbox,state,toast}=c;
  const view=(id,...kids)=>({id,root:h("section",{class:"view",id:"view-"+id,hidden:true},kids),update:()=>{}});
  const card=(label,ic,...kids)=>h("section",{class:"card"},h("h3",null,icon(ic),label),kids);
  const link=(label,key)=>button(label,{icon:"external",on:()=>openLink(key)});
  const text=s=>h("p",{class:"muted",text:s});
  const map=neuralMap({big:true}), countries=h("ol",{class:"nm-list"}), summary=h("h2"), credit=h("p",{class:"faint"});
  const mapView=view("map",h("div",{class:"grid-side"},card("DNA activity","globe",summary,h("div",{class:"nmap-box map-box"},map.root),credit),card("By country","map",countries)));
  let watching=false;
  c.onState(s=>{
    const active=s.unlocked&&!mapView.root.hidden;
    if(watching!==active){watching=active;live.want("studio",active?7000:0);}
  });
  live.onData(d=>{
    const n=d?.netmap;
    if(!n){summary.textContent="Waiting for network data"; countries.replaceChildren();credit.textContent="";return;}
    summary.textContent=(n.nodes_total??n.nodes?.length??0)+" nodes · "+(n.countries?.length||0)+" countries";
    map.update(n);credit.textContent=n.geography_attribution||"Counts reflect this observer only.";
    const items=countryList(h,n);
    countries.replaceChildren(...(items.length?items:[text("No country data from this observer yet.")]));sizeBars(countries);
  });
  live.onEvent(e=>{if(watching)map.pulse(e);});
  const feed=h("div",{class:"chat-feed",role:"log"}),status=h("p",{class:"muted"}),code=h("input",{placeholder:"Pairing code",maxlength:20,autocomplete:"off","aria-label":"Talks pairing code"}),msg=h("input",{placeholder:"Write a public message",maxlength:1000,autocomplete:"off","aria-label":"Message"});
  let fetching=false,next=0,owner="",last=null;
  const connect=h("div",{class:"field-row"},code,button("Pair",{on:async()=>{await api("/api/talks",{code:code.value});code.value="";await sync();}}));
  const send=button("Send",{icon:"send",kind:"btn-primary",on:async()=>{
    const value=msg.value.trim();if(!value)return;
    await api("/api/talks",{text:value}); if(msg.value.trim()===value)msg.value=""; c.tone("sent");await sync();
  }});
  msg.addEventListener("keydown",e=>{if(e.key==="Enter"&&!e.isComposing)send.click();});
  const compose=h("div",{class:"field-row",hidden:true},msg,send,button("Disconnect",{on:async()=>{try{await api("/api/talks",{disconnect:true});}finally{await sync();}}}));
  const talks=view("talks",h("div",{class:"grid-side"},card("Community room","chat",status,feed,compose),card("Talks account","user",
    h("div",{class:"founder"},h("img",{src:"/assets/zarazi.webp",width:48,height:48,alt:""}),h("div",null,h("b",null,"Zarazi Sokani"),text("@zarazi · Founder"))),
    text("Register on the website. Generate a temporary code there to post from this wallet. The chat is public."),link("Open Talks","talks"),connect,
    notice("warn","Keep secrets offline","Never post a password, seed phrase or pairing code."))));
  async function sync(){
    if(fetching||document.hidden||talks.root.hidden||!state()?.unlocked)return;
    fetching=true;next=Date.now()+9000;const instance=owner;
    try{
      const r=await api("/api/talks");
      if(instance!==owner || !state()?.unlocked)return;
      status.textContent=r.username?"Connected as @"+r.username:"Public feed · Read only";
      compose.hidden=!r.username||c.paired;connect.hidden=!!r.username||c.paired;
      if(last!==JSON.stringify(r.messages)){
        last=JSON.stringify(r.messages);
        feed.replaceChildren(...r.messages.map(m=>h("article",null,h("b",null,"@"+m.username+(m.founder?" · Founder":"")),h("time",null,new Date(m.createdAt).toLocaleString()),h("p",{text:m.text}))));
        if(!r.messages.length)feed.append(text("No public messages yet."));
        feed.scrollTop=feed.scrollHeight;
      }
    }catch(e){status.textContent=e.message;}finally{fetching=false;}
  }
  talks.shown=sync;talks.update=()=>{if(Date.now()>=next)sync();};
  c.onState(s=>{if(owner!==s.active||!s.unlocked){owner=s.active;last=null;code.value="";msg.value="";feed.replaceChildren();compose.hidden=true;connect.hidden=c.paired;status.textContent="";}});
  const news=view("news",card("Stable · 1.1.0","bolt",h("h2",null,"Echange, Chrome and public Q-ID cards"),
    text("Test the QBQ and BTC contracts on private chains. Use the Chrome companion to check public addresses or pair with your open wallet."),
    h("div",{class:"cluster"},button("Open Echange",{on:()=>go("echange")}),link("All news","news"),link("Release notes","releases"))),
    card("Earlier release · 1.0.2","wallet",text("Coin control, fee selection, multiple open wallets and a live mining dashboard.")));
  const developers=view("developers",h("div",{class:"grid-2"},
    card("Wallet handbook","book",text("Back up your phrase offline. Use Receive for a fresh address or look up an active Q-ID. Verify the destination and fee on the signing screen."),link("Browse documentation","docs")),
    card("Node and wallet API","code",text("Inspect local node status, balances and transactions. Use the integration guides for REST, JSON-RPC and WebSocket examples."),h("div",{class:"cluster"},button("Open console",{on:()=>go("console")}),link("Developer Center","developers"))),
    card("Echange protocol","swap",text("Participants share keys and public terms directly. Both outpoints need six confirmations. QBQ unlocks for the buyer after 49 days. The seller refund path opens one day later."),button("Review contracts",{on:()=>go("publish")})),
    card("Development and review","security",text("Review the implementation, reproducible tests and security disclosures before working with funds."),h("div",{class:"cluster"},link("Source code","source"),link("Security","security")))));
  const chrome=view("chrome",card("Chrome companion","box",text("Install the extension from the Chrome ZIP on the release page. Open its Link tab and paste the code below. For 15 minutes this browser can see the active wallet’s balances, labels, addresses, history, swaps and network details. It cannot sign payments."),link("Installation guide","chrome"),
    c.paired?notice("ok","Read-only session","Lock the desktop wallet or switch wallet to end this session."):
    h("div",{class:"cluster"},button("Create pairing code",{kind:"btn-primary",on:async()=>{
      const result=await api("/api/chrome/issue",{});
      let timer=setTimeout(()=>c.closeModal(),90000);
      openModal({title:"Connect on this computer",body:[text("One use within 90 seconds. Paste only in the QUBIQOIN extension."),hashbox(result.code,"Copy code")],actions:[button("Close",{on:()=>c.closeModal()})],onClose:()=>clearTimeout(timer)});
    }}),button("Revoke access",{on:async()=>{await api("/api/chrome/revoke",{});toast("Chrome access revoked.");}}))));
  return {map:mapView,talks,news,developers,console:consoleView(c,view),chrome};
}
