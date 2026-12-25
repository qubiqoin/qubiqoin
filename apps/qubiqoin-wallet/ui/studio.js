import {buildPayments, paymentTabs} from "/ui/payments.js";
import {drawQidCard} from "/assets/qid-card.js";
import {neuralMap, countryList, sizeBars} from "/ui/netmap.js";
import * as live from "/ui/live.js";

const tab = (id,label,icon,sub) => ({id,label,icon,title:label,sub});
const testSwap=(...args)=>({...tab(...args),testSwap:true});
export const studioTabs = {
  payments:paymentTabs,
  exchange: [
    {group:"Markets"},
    tab("echange","Exchanger","dash",""),
    {...tab("quickswap","Quick Swap","bolt","Choose an amount to compare up to three public requests."),publicMarket:true},
    testSwap("swap","Quick Swap","bolt","Choose a funded offer and review both legs before settlement."),
    testSwap("publish","Publish an offer","plus","Build a two-chain contract and share the public terms directly."),
    testSwap("swaps","Your swaps","swap","Track funding, claims and the time left on each chain."),
    testSwap("trades","Trade history","history","Completed exchanges with a claim on each chain."),
    testSwap("refunds","Refunds","refund","Cancelled and expired orders keep their original deadlines."),
    tab("bitcoin","Bitcoin","btc","Receive, check your balance and review payments."),
  ],
  network:[tab("map","Network map","globe","Country totals from your DNA. No peer addresses.")],
  tools:[
    {group:"Tools"},
    tab("developers","Developer Center","code","Documentation, network tools and integration guides"),
    tab("console","Console","term",""),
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
  const {h,api,state,button,paired,icon}=c;
  const output=h("div",{class:"term-out",role:"log","aria-label":"Command results",tabindex:0});
  const input=h("input",{id:"terminal",autocomplete:"off",spellcheck:"false",maxlength:128,autocapitalize:"none",placeholder:"Type a command or choose one","aria-label":"Console command"});
  const hint=h("div",{class:"term-hints"});
  const methods=new Map();
  const wallet=()=>state().wallet, chain=()=>state().chain;
  const pick=(obj,...fields)=>Object.fromEntries(fields.map(k=>[k,obj[k]??null]));
  const network=()=>api("/api/dna/details");
  const limit=/^(?:[1-9]|[1-4][0-9]|50)?$/, id=/^[0-9a-f]{64}$/, name=/^[a-z0-9-]{3,32}(?:\.q)?$/;
  const add=(group,key,desc,exec,syntax="",valid=/^$/,example="")=>{
    methods.set(key,{group,key,desc,exec,syntax,valid,example});
  };
  const recent=(key,desc,rows,group="Payments")=>add(group,key,desc,
    n=>rows().slice(0,Number(n)||10),"[1–50]",limit,"5");
  const net=(key,desc,...fields)=>add("Network",key,desc,()=>pick(chain(),...fields));
  const market=()=>state().app.devnet?api("/api/echange"):api("/api/market/feed",{wallet:state().active});
  const describe=m=>[m.key,m.syntax].filter(Boolean).join(" ")+"  —  "+m.desc+(m.example?"\nExample   "+m.key+" "+m.example:"");
  add("Session","help","Explain one command or list the catalog",arg=>arg?describe(methods.get(arg)):
    [...methods.values()].map(m=>m.key.padEnd(22)+m.desc).join("\n"),"[command]",/^[a-z]*$/,"getblockchaininfo");
  add("Session","getversion","Wallet and node versions",()=>({wallet:state().app.version,node:chain().node_version,network:state().app.network}));
  add("Network","getblockchaininfo","Network, height and verification",chain);
  add("Network","getblockcount","Local chain height",()=>chain().height);
  add("Network","getverification","Verification mode and trust assumptions",()=>chain().verification);
  net("getblocktiming","Block time in seconds and measurement window","block_time_avg","block_time_window");
  net("getblocksubsidy","Current block subsidy and reward pool in qubits","subsidy","pool");
  net("getsyncstatus","Local and peer progress","stage","progress","height","node_height","best_peer_height","synced","verification");
  net("getnodestatus","DNA mode and connection","mode","connection","reachable","attempts","node_version");
  add("Network","getconnectioncount","Connected peers",()=>chain().peers);
  add("Network","getnetworkinfo","Detailed node report",network);
  net("getmempoolinfo","Pending transaction count and tip height","mempool_count","height");
  net("getdifficulty","Work difficulty and average block time","difficulty","block_time_avg");
  net("getnetworkhashps","Estimated network hash rate","hashrate");
  net("getsupply","Issued units, subsidy and mining pool","issued","subsidy","pool");
  net("getstorageinfo","Disk space and node storage in bytes","storage_bytes","free_disk","low_disk");
  add("Wallet","getwalletinfo","Balances in integer qubits",()=>wallet().balance);
  add("Wallet","getscaninfo","Wallet scan height and next block",()=>pick(wallet(),"birthday","height","next_height"));
  add("Wallet","getwalletwarnings","Current backup and wallet warnings",()=>wallet().warnings);
  add("Wallet","getbalance","Spendable QBQ",()=>c.qbq(wallet().balance.spendable??wallet().balance.available)+" QBQ");
  add("Wallet","getchangeinfo","Eligible change and unconfirmed amounts",()=>pick(wallet().balance,"eligible_change","unconfirmed","unconfirmed_untrusted"));
  add("Wallet","getlockedbalance","Contracts, names and immature rewards",()=>pick(wallet().balance,"contracts","names","immature"));
  add("Wallet","getaddress","Current receiving address",()=>wallet().receive.current);
  add("Wallet","getwalletstatus","Backup confirmation, scan progress and warnings",()=>pick(wallet(),"backup_confirmed","height","birthday","warnings"));
  recent("listaddresses","Receiving addresses and their balances",()=>wallet().receive.addresses,"Wallet");
  recent("listunspent","Wallet outputs and spending eligibility",()=>wallet().coins,"Wallet");
  recent("listspendable","Outputs currently eligible to spend",()=>wallet().coins.filter(o=>o.spendable),"Wallet");
  recent("listtransactions","Recent wallet transactions",()=>wallet().history);
  recent("listreceived","Incoming wallet entries including rewards",()=>wallet().history.filter(t=>t.direction==="in"));
  recent("listsent","Outgoing wallet entries including internal moves",()=>wallet().history.filter(t=>t.direction==="out"));
  recent("listpending","Wallet transactions awaiting confirmation",()=>wallet().history.filter(t=>t.state==="pending"));
  add("Payments","gettransaction","Wallet transaction by ID",tx=>api("/api/history/detail?id="+encodeURIComponent(tx)),"<txid>",id,"0".repeat(64));
  if(!paired) add("Payments","getincoming","Check the node for unconfirmed receipts",()=>api("/api/payments/incoming"));
  add("Payments","getfeeinfo","Wallet fee ceiling and current send options",async()=>({ceiling:wallet().fee_ceiling,options:await api("/api/send/options?rate=0")}));
  add("Payments","validateaddress","Check a public address or Q-ID with the node",arg=>api("/api/send/check",{recipient:arg}),"<address or name>",/^(?:[a-z0-9-]{3,32}(?:\.q)?|[dt]?qbq1[a-z0-9]{59})$/,"example.q");
  add("Payments","toqubits","Convert QBQ to integer qubits",arg=>{
    const [whole,part=""]=arg.split(".");
    return (BigInt(whole)*100000000n+BigInt(part.padEnd(8,"0"))).toString()+" qubits";
  },"<QBQ>",/^\d{1,8}(?:\.\d{1,8})?$/,"1.25");
  add("Payments","toqbq","Convert integer qubits to QBQ",arg=>(BigInt(arg)/100000000n)+"."+(BigInt(arg)%100000000n).toString().padStart(8,"0")+" QBQ","<qubits>",/^\d{1,16}$/,"125000000");
  add("Q-ID","listnames","Names in this wallet",()=>wallet().names);
  add("Q-ID","listcommits","Pending name commitments",()=>wallet().commits);
  add("Q-ID","getqidinfo","Registration period and grace blocks",()=>wallet().qid);
  add("Q-ID","resolve","Ask the node to resolve a public Q-ID",arg=>api("/api/qid/lookup?name="+encodeURIComponent(arg)),"<name>",name,"example.q");
  add("Mining","getmininginfo","Miner status",()=>state().miner);
  add("Mining","getminingaddress","Current payout address",()=>wallet().mining.address);
  add("Mining","getminingrewards","Mined, immature and spendable rewards",()=>pick(wallet().mining,"mined_total","immature_total","spendable","payouts"));
  add("Mining","getminingrules","Reward maturity and share window",()=>pick(wallet().mining,"maturity","payout_interval","share_window"));
  recent("listimmature","Rewards and their maturity heights",()=>wallet().mining.immature,"Mining");
  add("Exchanger","getmarketinfo","Public relay requests or local test book",market);
  if(!paired){
    add("Exchanger","verifyrequest","Verify signatures for a Mainnet request",id=>api("/api/market/verify",{wallet:state().active,id}),"<request ID>",id,"0".repeat(64));
    add("Exchanger","getbtcinfo","Shares your Bitcoin address and IP with Blockstream on Mainnet. Uses local Core on Regtest.",()=>state().app.devnet?api("/api/bitcoin/status",{}):api("/api/bitcoin/account-status",{wallet:state().active}));
  }
  add("Session","clear","Erase this session’s output and history",()=>reset());
  // A session owns its history, pending reads and output. No command is
  // evaluated as code. Only validated method arguments reach the handlers.
  let history=[],pointer=0,draft="",generation=0,last="",busy=false,recall=false;
  let owner=state().active,unlocked=state().unlocked;
  const groups=[...new Set([...methods.values()].map(m=>m.group))];
  const symbols={Session:"term",Network:"globe",Wallet:"wallet",Payments:"coins","Q-ID":"qid",Mining:"mining",Exchanger:"swap"};
  const search=h("input",{type:"search",placeholder:"Search commands",autocomplete:"off",spellcheck:"false",maxlength:64,
    "aria-label":"Find a command","aria-keyshortcuts":"Control+/"});
  const categories=h("select",{"aria-label":"Command category"},
    ["All",...groups].map(k=>h("option",{value:k},k==="All"?"All groups":k)));
  const catalog=h("div",{class:"cmd-catalog"}),count=h("small");
  const commandTab=h("button",{type:"button",on:{click:()=>mode(false)}},"Commands",count);
  const historyCount=h("small");
  const historyTab=h("button",{type:"button",on:{click:()=>mode(true)}},"History",historyCount);
  const detail=h("div",{class:"cmd-detail"});
  const panel=h("div",{class:"cmd-search"},
    h("label",null,icon("search"),search),categories);
  const copy=button("Copy result",{small:true,icon:"copy",disabled:true,on:btn=>last&&c.copyChecked(last,btn)});
  const clear=button("Clear",{small:true,icon:"trash",title:"Clear output and history (Ctrl+L)",on:reset});
  const submit=h("button",{class:"btn btn-primary",type:"button",on:{click:run}},icon("play"),h("span",null,"Run"));
  const version=h("span",{class:"term-version",text:"v"+state().app.version});
  const top=h("header",{class:"term-toolbar"},
    h("div",{class:"term-session"},icon("term"),h("strong",{text:state().app.devnet?"Devnet":"Mainnet"}),version),
    c.pill("ok","Read only","lock"),h("span",{class:"spacer"}),copy,clear);
  const shortcuts=h("div",{class:"term-shortcuts"},[
    ["Enter","Run"],["Tab","Complete"],["↑ ↓","History"],["Ctrl /","Find"],["Ctrl L","Clear"]
  ].map(([key,caption])=>h("span",null,h("kbd",null,key),caption)));
  function prepare(value){
    if(!state()?.unlocked)return;
    input.value=value;pointer=history.length;draft="";suggest();input.focus();
  }
  function choose(m){prepare(m.key+(m.syntax?" ":""));}
  function mode(hist){
    recall=hist;
    commandTab.setAttribute("aria-pressed",String(!hist));
    historyTab.setAttribute("aria-pressed",String(hist));
    panel.hidden=hist;
    browse();
  }
  function browse(){
    historyCount.textContent=String(history.length);
    catalog.replaceChildren();catalog.scrollTop=0;
    if(recall){
      if(!history.length) catalog.append(h("p",{class:"term-empty-note"},"Commands you run will appear here until the wallet locks or you clear this session."));
      for(const entry of [...history].reverse()){
        catalog.append(h("button",{type:"button",class:"cmd-row recall",on:{click:()=>prepare(entry.text)}},
          h("code",null,entry.text),h("small",null,entry.time),h("span",null,"Load for review")));
      }
      return;
    }
    const words=search.value.toLowerCase().trim().split(/\s+/);
    let matches=0;
    for(const group of groups) {
      if(categories.value!=="All"&&categories.value!==group)continue;
      const rows=[...methods.values()].filter(m=>m.group===group&&
        words.every(w=>[m.key,m.desc,m.group].join(" ").toLowerCase().includes(w)));
      if(!rows.length)continue;
      matches+=rows.length;
      catalog.append(h("div",{class:"cmd-section"},icon(symbols[group]),group,h("small",null,String(rows.length))));
      for(const m of rows) catalog.append(h("button",{type:"button",class:"cmd-row",data:{method:m.key},on:{click:()=>choose(m)}},
        h("code",null,m.key),icon("plus"),h("span",null,m.desc)));
    }
    count.textContent=String(matches);
    if(!matches)catalog.append(h("p",{class:"term-empty-note"},"No matches in this group."),
      button("Reset filters",{small:true,on:()=>{categories.value="All";search.value="";browse();search.focus();}}));
  }
  search.addEventListener("input",browse);
  categories.addEventListener("change",browse);
  search.addEventListener("keydown",e=>{
    if(e.key==="Enter"&&catalog.querySelectorAll(".cmd-row").length===1){e.preventDefault();catalog.querySelector(".cmd-row").click();}
    if(e.key==="ArrowDown"){e.preventDefault();catalog.querySelector(".cmd-row")?.focus();}
    if(e.key==="Escape"){search.value="";browse();input.focus();}
  });
  catalog.addEventListener("keydown",e=>{
    if(!["ArrowUp","ArrowDown"].includes(e.key))return;
    const rows=[...catalog.querySelectorAll(".cmd-row")];
    const next=rows.indexOf(e.target)+(e.key==="ArrowUp"?-1:1);
    e.preventDefault();
    if(next<0&&!recall)search.focus();else rows[next]?.focus();
  });
  function reset(){
    generation++;busy=false;history=[];pointer=0;draft="";input.value="";last="";
    copy.disabled=true;submit.disabled=false;submit.lastChild.textContent="Run";
    search.value="";categories.value="All";mode(false);
    output.replaceChildren(h("div",{class:"term-welcome"},
      h("div",{class:"term-mark"},icon("term")),
      h("h3",null,"Start with a query"),
      h("p",null,"Choose a command to review it before running. Results stay in this wallet session."),
      h("div",{class:"term-starters"},["getblockchaininfo","getbalance","listtransactions"].map(key=>{
        const m=methods.get(key);
        return h("button",{type:"button",on:{click:()=>choose(m)}},icon(symbols[m.group]),
          h("div",null,h("code",null,key),h("span",null,m.desc)),icon("plus"));
      }))));
    suggest();
  }
  function suggest(){
    const word=input.value.trimStart().split(/\s+/)[0];
    const found=word?[...methods.values()].filter(m=>m.key.startsWith(word)):[],m=methods.get(word);
    detail.replaceChildren();
    if(m){
      detail.append(h("code",null,[m.key,m.syntax].filter(Boolean).join(" ")),h("span",null,m.desc));
      if(m.example&&m.example!=="0".repeat(64))detail.append(h("button",{type:"button",on:{click:()=>prepare(m.key+" "+m.example)}},
        "Use example ",h("code",null,m.example)));
    }
    hint.replaceChildren(...(m?[]:found.slice(0,4)).map(x=>button(x.key,{small:true,on:()=>choose(x)})));
    for(const row of catalog.querySelectorAll("[data-method]"))row.classList.toggle("chosen",row.dataset.method===word);
    submit.disabled=busy||!input.value.trim();
    return found;
  }
  // Format only JSON produced by JSON.stringify. Everything, including
  // strings received from nodes, stays text. Bound both history and DOM.
  function format(pre,text,json){
    if(!json||text.length>15000){pre.textContent=text;return;}
    const tokens=/"(?:\\.|[^"\\])*"(?::)?|true|false|null|-?\d+(?:\.\d+)?(?:e[+-]?\d+)?/g;
    let pos=0;
    for(const part of text.matchAll(tokens)){
      const atom=part[0],kind=atom.endsWith(":")?"key":atom.startsWith('"')?"str":atom==="null"?"dim":"num";
      pre.append(text.slice(pos,part.index),h("span",{class:"tok-"+kind,text:atom}));
      pos=part.index+atom.length;
    }
    pre.append(text.slice(pos));
  }
  function showResult(entry,data,json,error=false) {
    output.querySelector(".term-welcome")?.remove();
    const pre=h("pre",{class:error?"term-error":""});
    format(pre,data,json);
    const item=h("details",{open:true,class:"term-result"+(error?" failed":"")},
      h("summary",null,icon(error?"alert":"check"),h("code",null,entry.text),h("time",null,entry.time),icon("chevron")),pre);
    output.append(item);
    while(output.children.length>25)output.firstChild.remove();
    output.scrollTop+=item.getBoundingClientRect().top-output.getBoundingClientRect().top-12;
  }
  function invalid(){
    input.value="";draft="";pointer=history.length;last="";copy.disabled=true;suggest();
    showResult({text:"Invalid command",time:new Date().toTimeString().slice(0,8)},
      "Unknown command or invalid argument. Input discarded. Use help for valid commands.",false,true);
  }
  async function run(){
    if(busy||!input.value.trim()||!state()?.unlocked)return;
    const text=input.value.trim(),[cmd,arg="",...rest]=text.split(/\s+/),method=methods.get(cmd);
    if(!method||rest.length||!method.valid.test(arg)||(cmd==="help"&&arg&&!methods.has(arg))){invalid();return;}
    if(cmd==="clear"){reset();input.focus();return;}
    const gen=generation, id=state().active;
    const current=()=>gen===generation&&state()?.unlocked&&state().active===id;
    busy=true;submit.disabled=true;submit.lastChild.textContent="Running";
    const entry={text:cmd+(arg?" "+arg:""),time:new Date().toTimeString().slice(0,8)};
    try{
      if(cmd==="getbtcinfo"&&!state().app.devnet){
        const ok=await c.confirmModal({title:"Check Bitcoin balance?",text:"Blockstream will receive your public Bitcoin address and IP address for this request.",ok:"Check once"});
        if(!ok||!current())return;
      }
      input.value="";draft="";last="";copy.disabled=true;suggest();
      history.push(entry);if(history.length>50)history.shift();pointer=history.length;
      historyCount.textContent=String(history.length);
      if(recall)browse();
      const result=await method.exec(arg);
      if(!current())return;
      const json=typeof result!=="string";
      const data=json?JSON.stringify(result??null,null,2):result;
      last=data.length>30000?data.slice(0,30000)+"\n… Output truncated at 30,000 characters.":data;
      copy.disabled=false;showResult(entry,last,json);
    }catch(e){
      if(current())showResult(entry,e.message||"The request failed.",false,true);
    }finally{
      if(gen===generation){busy=false;submit.lastChild.textContent="Run";suggest();}
    }
  }
  input.addEventListener("paste",e=>{
    const text=e.clipboardData?.getData("text/plain")||"";
    if(/[\r\n]/.test(text)||text.length>128){e.preventDefault();invalid();}
  });
  input.addEventListener("input",()=>{pointer=history.length;draft="";suggest();});
  input.addEventListener("keydown",e=>{
    if(e.isComposing)return;
    if(e.key==="Tab"&&!e.shiftKey&&/^[a-z]+$/.test(input.value)){
      const matches=suggest();
      if(matches.length===1&&matches[0].key!==input.value){e.preventDefault();choose(matches[0]);}
    }
    if(e.key==="Enter"){e.preventDefault();run();}
    if(e.key==="Escape"){input.value="";pointer=history.length;draft="";suggest();}
    if(["ArrowUp","ArrowDown"].includes(e.key)){
      e.preventDefault();
      if(pointer===history.length)draft=input.value;
      pointer=Math.max(0,Math.min(history.length,pointer+(e.key==="ArrowUp"?-1:1)));
      input.value=history[pointer]?.text??draft;suggest();
    }
  });
  const v=view("console",h("div",{class:"cmd-desk"},
    h("section",{class:"terminal","aria-label":"Read-only console"},top,output,
      h("div",{class:"term-bottom"},hint,detail,
        h("div",{class:"term-entry"},icon("term"),input,submit),shortcuts),
      h("p",{class:"term-safety"},icon("security"),"Never enter passwords, recovery words or private keys.")),
    h("aside",{class:"card cmd-reference","aria-label":"Command reference"},
      h("div",{class:"cmd-tabs"},commandTab,historyTab),panel,catalog)));
  v.root.addEventListener("keydown",e=>{
    if(!e.ctrlKey&&!e.metaKey)return;
    if(e.key==="/"){e.preventDefault();mode(false);search.focus();search.select();}
    if(e.key.toLowerCase()==="l"){e.preventDefault();reset();input.focus();}
  });
  reset();v.reset=reset;v.shown=()=>input.focus({preventScroll:true});
  c.onState(s=>{
    if(s.active!==owner||unlocked!==s.unlocked){owner=s.active;unlocked=s.unlocked;reset();}
  });
  return v;
}

function developerCenter(c,view) {
  const {h,icon,button,openLink,go,copyChecked,state,onState,int,setText}=c;
  const external=(name,key)=>button(name,{small:true,icon:"external",on:()=>openLink(key)});
  const local=(name,key)=>button(name,{small:true,on:()=>go(key)});
  const label=(text)=>h("span",{class:"dev-label",text});
  const mode=h("strong"),height=h("strong"),network=h("strong"),status=h("p",{class:"dev-status"});
  const intro=h("section",{class:"card dev-intro","aria-label":"Developer workspace"},
    h("div",{class:"dev-start"},h("h2",null,icon("term"),"Inspect your network"),
      status,h("div",{class:"cluster"},
        button("Open console",{kind:"btn-primary",small:true,on:()=>go("console")}),
        external("Integration guides","developers"))),
    h("dl",{class:"dev-env"},[["Network",network],["DNA mode",mode],["Block height",height]].map(
      ([title,value])=>h("div",null,h("dt",{text:title}),h("dd",null,value)))));

  // Only fixed, read-only examples enter the Console. Never submit a command,
  // interpolate a search term or replace something the user has already typed.
  function prepare(command) {
    if (!state()?.unlocked) return;
    go("console");
    const input=document.getElementById("terminal");
    if (!input) return;
    if (input.value && input.value!==command) {
      c.toast("Your current Console input was kept. Clear it before choosing a command.");
    } else {
      input.value=command;
      input.dispatchEvent(new Event("input"));
    }
    input.focus();
  }

  const topics=[
    ["Console","Read-only examples open for review. Press Enter in Console to run one. Keep passwords, recovery words and private keys out of these tools."],
    ["Node API","These are paths on a DNA node. Check the network and genesis hash first. A remote node can log requests. Copying a path sends nothing."],
    ["Guides","Open a wallet tool or follow a project link in your browser. Remove addresses, keys and wallet files from reports."],
  ];
  const examples=[
    ["dna","Check synchronization","getblockchaininfo","Compare the reported height, verification level and sync stage before relying on a balance."],
    ["wallet","Read wallet balances","getwalletinfo","Inspect balance fields in integer qubits. One QBQ equals 100,000,000 qubits. Keep wallet output private."],
    ["history","Trace a payment","listtransactions 5","Inspect the five most recent wallet entries. For a single record, use gettransaction followed by its 64-character transaction ID."],
    ["qid","Check a Q-ID","help resolve","Review the lookup command, then use resolve with the intended name. Check its target before paying. The node may see the name."],
    ["mining","Inspect mining","getmininginfo","Check the wallet’s miner status without starting work or changing the selected device."],
    ["swap","Inspect Exchanger","getmarketinfo","Mainnet reads public requests from the relay. A match proves no payment. Devnet reads the local test book."],
    ["send","Identify spendable change","getchangeinfo","Compare eligible change with all unconfirmed outputs. Incoming payments from other wallets need confirmation before you can spend them."],
    ["list","Review pending payments","listpending 5","Inspect up to five entries waiting for confirmation. Check the original transaction ID in History before retrying a payment."],
    ["coins","Convert QBQ to qubits","toqubits 1.25","Convert a decimal amount to the integer used by the REST API. This example returns 125,000,000 qubits."],
  ];
  const routes=[
    ["node","Node identity","/v1/info","Read network, genesis, tip and height. Parse difficulty as a decimal string to keep all 128 bits."],
    ["list","Recent blocks","/v1/blocks?limit=5","Read up to five blocks, newest first. Pass the returned next value in the before parameter to fetch older blocks."],
    ["history","Transaction status","/v1/tx/{txid}","Replace {txid} with a lowercase transaction hash. Recheck its block after a reorganization. A pending receipt can disappear."],
    ["dash","Pending transactions","/v1/mempool","Compare the total count with the sample of up to 500 transactions ordered by fee rate. Other nodes can differ."],
    ["qid","Resolve a name","/v1/name/{name}","Replace {name} with a Q-ID. Use the target only while the record is active. A name can expire or point elsewhere."],
    ["bolt","WebSocket events","/v1/ws","Upgrade to WebSocket for network updates. On a reorg event or reconnect, fetch the tip again and reconcile affected blocks."],
  ];
  const guides=[
    ["book","Wallet handbook","Review backups, fee selection and coin control before testing. For experiments, create a dedicated Devnet wallet.","Documentation","docs","Settings","settings"],
    ["coins","Amount handling","REST amounts are integer qubits. JSON-RPC amounts are decimals in QBQ. Parse exactly and avoid binary floating point for payments.","API guides","developers","Q-Pay","qpay"],
    ["swap","Exchanger safety","Mainnet Quick Swap compares signed requests. Matching locks no funds. Private test contracts have separate claim and refund deadlines.","Documentation","docs","Exchanger","echange"],
    ["security","Report a security issue","Use the private reporting instructions. Include the affected version and minimal steps with disposable test data.","Security policy","security","Security center","security"],
    ["code","Source and releases","Compare the installed version with the release tag. Review source, tests and verification instructions before running a build.","Source code","source","About","about"],
    ["box","Browser integration","Pair Chrome only on a trusted device. The read-only session can expose balances, labels and transaction history.","Chrome guide","chrome","Chrome","chrome"],
  ];
  const speed=h("article",{class:"card dev-speed"},
    h("h3",null,icon("bolt"),"Payment speed"),
    h("div",{class:"dev-stages"},[
      ["Standard QBQ","A pending payment can appear within seconds. The first confirmation comes when a block includes it. Check History for confirmation depth before accepting payment."],
      ["On-chain priority","Economy costs 1 qubit per 1,000 bytes and Standard costs 10. When the queue fills, upgraded nodes close these tiers. Compatible uses the original minimum of 1,000. Priority requires an earlier estimated block. Review the exact fee and change before signing."],
      ["Pre-signed vouchers · Test only","With a confirmed one-way escrow, one merchant can verify a payer’s pre-signed voucher immediately. The voucher cannot be transferred. On-chain settlement still needs a confirmation before the refund deadline."],
    ].map(([title,text])=>h("section",null,h("h4",{text:title}),h("p",{text})))));
  function entry(group,[glyph,title,example,description]) {
    const api=group===1;
    const copy=button(api?"Copy path":"Copy",{small:true,icon:"copy",title:"Copy "+example,on:b=>copyChecked(example,b)});
    const action=api?external("API guides","developers"):button("Prepare in Console",{small:true,icon:"term",on:()=>prepare(example)});
    return h("article",{class:"card dev-entry"},
      h("h3",null,icon(glyph),title),h("p",{text:description}),
      h("div",{class:"dev-example"},label(api?"GET ":"› "),h("code",{text:example})),
      h("div",{class:"cluster"},copy,action));
  }
  const sections=[
    examples.map(row=>entry(0,row)),
    routes.map(row=>entry(1,row)),
    [speed,...guides.map(([glyph,title,text,linkLabel,key,tabLabel,tab])=>h("article",{class:"card dev-entry"},
      h("h3",null,icon(glyph),title),h("p",{text}),h("div",{class:"cluster"},external(linkLabel,key),local(tabLabel,tab))))],
  ];
  const entries=sections.flatMap((rows,group)=>rows.map(el=>({
    el,group,keywords:[topics[group][0],...Array.from(el.children,node=>node.textContent)].join(" ").toLowerCase(),
  })));
  const search=h("input",{type:"search",autocomplete:"off",maxlength:80,spellcheck:"false",
    placeholder:"Find a command, API path or guide","aria-label":"Find a developer resource"});
  const feedback=h("span",{role:"status",class:"dev-count"});
  const hint=h("p",{class:"dev-hint"});
  const list=h("div",{class:"dev-list"},entries.map(row=>row.el));
  let selected=0;
  function choose(i) {
    selected=i;
    search.value="";
    filter();
  }
  const tabs=topics.map(([name],i)=>button(name,{small:true,on:()=>choose(i)}));
  const empty=h("div",{class:"dev-empty"},h("p",null,"No matching resources. Try a command or part of a path."),
    button("Clear search",{small:true,on:()=>{choose(selected);search.focus();}}));
  function filter() {
    const query=search.value.trim().toLowerCase();
    let count=0;
    for(const {el,group,keywords} of entries) {
      el.hidden=query?!keywords.includes(query):group!==selected;
      if(!el.hidden) count++;
    }
    tabs.forEach((btn,i)=>btn.setAttribute("aria-pressed",String(!query&&i===selected)));
    feedback.textContent=count+(count===1?" result":" results");
    hint.textContent=query?"Searching all sections on this device. Commands open for review. Keep secrets out of search and Console.":topics[selected][1];
    empty.hidden=count>0;
    list.hidden=!count;
  }
  search.addEventListener("input",filter);
  filter();
  const center=view("developers",intro,
    h("div",{class:"dev-tools"},h("div",{class:"dev-tabs",role:"group","aria-label":"Developer resources"},tabs),
      h("div",{class:"dev-search"},icon("search"),search,feedback)),hint,list,empty);
  center.update=s=>{
    const chain=s.chain,full=chain.mode==="full",light=chain.mode==="light";
    setText(network,s.app.devnet?"Devnet":s.app.network_name||s.app.network);
    setText(mode,full?"Full DNA":light?"Light DNA":"Unavailable");
    setText(height,Number.isSafeInteger(chain.height)?int(chain.height):"—");
    setText(status,chain.stage!=="ready"?"Verification is not ready. Check Your DNA before relying on these readings.":
      light?"Light DNA checks headers and filters. The remote node can see requests and omit data.":
      full?"Full DNA validates blocks locally. Check the tip before testing an integration.":"Check the active connection in Your DNA.");
  };
  let owner=state().active;
  onState(s=>{if(!s.unlocked||owner!==s.active){owner=s.active;if(search.value||selected)choose(0);}});
  return center;
}

export function buildStudio(c){
  const {h,button,icon,notice,api,openLink,openModal,hashbox,state,toast}=c;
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
  const developers=developerCenter(c,view);
  const chrome=view("chrome",card("Chrome wallet","box",text("The extension can create a separate QBQ wallet and sign payments locally. For a read-only desktop connection, paste the code below into Link. The paired tab can see balances, labels, addresses, history, swaps and network details for 15 minutes. Pairing never grants signing access."),link("Installation guide","chrome"),
    c.paired?notice("ok","Read-only session","Lock the desktop wallet or switch wallet to end this session."):
    h("div",{class:"cluster"},button("Create pairing code",{kind:"btn-primary",on:async()=>{
      const result=await api("/api/chrome/issue",{});
      let timer=setTimeout(()=>c.closeModal(),90000);
      openModal({title:"Connect on this computer",body:[text("One use within 90 seconds. Paste only in the QCoin extension."),hashbox(result.code,"Copy code")],actions:[button("Close",{on:()=>c.closeModal()})],onClose:()=>clearTimeout(timer)});
    }}),button("Revoke access",{on:async()=>{await api("/api/chrome/revoke",{});toast("Chrome access revoked.");}}))));
  return {map:mapView,developers,console:consoleView(c,view),chrome,...buildPayments(c,view,card)};
}
