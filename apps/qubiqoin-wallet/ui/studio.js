import {createRoom} from "/assets/talks-room.js";
import {buildPayments, paymentTabs} from "/ui/payments.js";
import {drawQidCard} from "/assets/qid-card.js";
import {neuralMap, countryList, sizeBars} from "/ui/netmap.js";
import * as live from "/ui/live.js";

const tab = (id,label,icon,sub) => ({id,label,icon,title:label,sub});
const testSwap=(...args)=>({...tab(...args),testSwap:true});
export const studioTabs = {
  payments:paymentTabs,
  exchange: [
    {group:"Exchange"},
    tab("echange","Exchange","dash","QBQ and Bitcoin balances, prices and public requests."),
    {...tab("quickswap","Quick Swap","bolt","Choose an amount to compare up to three public requests."),publicMarket:true},
    testSwap("swap","Quick Swap","bolt","Choose a funded offer and review both legs before settlement."),
    testSwap("publish","Publish an offer","plus","Build a two-chain contract and share the public terms directly."),
    testSwap("swaps","Your swaps","swap","Track funding, claims and the time left on each chain."),
    testSwap("trades","Trade history","history","Completed exchanges with a claim on each chain."),
    testSwap("refunds","Refunds","refund","Cancelled and expired orders keep their original deadlines."),
    tab("bitcoin","Bitcoin","btc","Receive, check your balance and review payments."),
  ],
  network:[tab("map","Network map","globe","Country totals from your DNA. No peer addresses.")],
  community:[
    {group:"Community"},
    tab("talks","Talks","chat","Public conversation. Keep wallet information private."),
    tab("news","News","list","Release notes and network updates"),
  ],
  tools:[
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
  const {h,api,state,button,paired}=c;
  const output=h("div",{class:"term-out",role:"log"});
  const input=h("input",{id:"terminal",autocomplete:"off",spellcheck:"false",maxlength:128,placeholder:"Type a command or select one","aria-label":"Console command"});
  const hint=h("div",{class:"term-hints cluster"});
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
  recent("listpending","Wallet transactions awaiting confirmation",()=>wallet().history.filter(t=>!t.confirmations&&t.state!=="reorged"));
  add("Payments","gettransaction","Wallet transaction by ID",tx=>api("/api/history/detail?id="+encodeURIComponent(tx)),"<txid>",id,"0".repeat(64));
  add("Payments","getincoming","Check the node for unconfirmed receipts",()=>api("/api/payments/incoming"));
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
  add("Mining","getminingrewards","Mined, immature and spendable rewards",()=>pick(wallet().mining,"mined_total","immature_total","spendable","payouts"));
  add("Mining","getminingrules","Reward maturity and share window",()=>pick(wallet().mining,"maturity","payout_interval","share_window"));
  recent("listimmature","Rewards and their maturity heights",()=>wallet().mining.immature,"Mining");
  add("Exchange","getmarketinfo","Public relay requests or local test book",market);
  if(!paired){
    add("Exchange","verifyrequest","Verify signatures for a Mainnet request",id=>api("/api/market/verify",{wallet:state().active,id}),"<request ID>",id,"0".repeat(64));
    add("Exchange","getbtcinfo","Shares your Bitcoin address and IP with Blockstream on Mainnet. Uses local Core on Regtest.",()=>state().app.devnet?api("/api/bitcoin/status",{}):api("/api/bitcoin/account-status",{wallet:state().active}));
  }
  add("Session","clear","Erase this session’s output and history",()=>reset());
  let history=[],pointer=0,generation=0,group="All",last="";
  const search=h("input",{type:"search",placeholder:"Find a command",autocomplete:"off",maxlength:64,"aria-label":"Find a command"});
  const categories=h("select",{"aria-label":"Command category"},["All",...new Set([...methods.values()].map(m=>m.group))].map(k=>h("option",{value:k},k)));
  const catalog=h("div",{class:"cmd-catalog"}),count=h("small"),detail=h("div",{class:"cmd-detail"});
  function choose(m){
    input.value=m.key+(m.syntax?" ":"");input.focus();suggest();
  }
  function browse(){
    const find=search.value.toLowerCase().trim();
    const rows=[...methods.values()].filter(m=>(group==="All"||m.group===group)&&[m.key,m.desc,m.group].join(" ").toLowerCase().includes(find));
    count.textContent=rows.length+" / "+methods.size;
    catalog.replaceChildren(...rows.map(m=>h("button",{type:"button",class:"cmd-row",on:{click:()=>choose(m)}},
      h("code",null,m.key),h("small",null,m.group),h("span",null,m.desc))));
    if(!rows.length)catalog.append(h("p",{class:"muted"},"No matching commands."));
    catalog.scrollTop=0;
  }
  search.addEventListener("input",browse);
  categories.addEventListener("change",()=>{group=categories.value;browse();});
  const copy=button("Copy result",{small:true,disabled:true,on:btn=>last&&c.copyChecked(last,btn)});
  function line(text,cls="") {
    output.append(h("pre",{class:cls,text}));
    while(output.children.length>120)output.firstChild.remove();
    output.scrollTop=output.scrollHeight;
  }
  function reset(){
    generation++;history=[];pointer=0;input.value="";last="";copy.disabled=true;
    search.value="";categories.value=group="All";output.replaceChildren();
    line("QUBIQOIN   /   "+(state()?.app.network||"").toUpperCase()+"   ·   LOCAL SESSION","term-title");
    line("Never enter passwords, recovery words or private keys. Use help for available commands.");
    suggest();browse();
  }
  function suggest(){
    const word=input.value.toLowerCase().trim().split(/\s+/)[0];
    const keys=[...methods.keys()].filter(k=>k.startsWith(word));
    const m=methods.get(word);
    detail.textContent=m?describe(m):"Enter to run  ·  Tab to complete  ·  ↑ ↓ for history";
    hint.replaceChildren(...(word?keys.slice(0,6):["help","getblockchaininfo","getbalance","listtransactions"]).map(key=>button(key,{small:true,on:()=>choose(methods.get(key))})));
    return keys;
  }
  async function run(){
    const text=input.value.trim(),[cmd,arg="",...rest]=text.split(/\s+/),method=methods.get(cmd);
    input.value="";suggest();
    last="";copy.disabled=true;
    if(!state()?.unlocked||!method||rest.length||!method.valid.test(arg)||(cmd==="help"&&arg&&!methods.has(arg))){
      line("Unknown command or invalid argument. Input discarded.","term-error");return;
    }
    const gen=generation;history.push(text);history=history.slice(-50);pointer=history.length;line("› "+text,"term-title");
    try{
      const result=await method.exec(arg);
      if(gen!==generation||result===undefined)return;
      const data=typeof result==="string"?result:JSON.stringify(result,null,2);
      last=data.length>30000?data.slice(0,30000)+"\n… Output truncated at 30,000 characters.":data;
      copy.disabled=false;line(last);
    }catch(e){if(gen===generation)line(e.message,"term-error");}
  }
  input.addEventListener("input",suggest);
  input.addEventListener("keydown",e=>{
    if(e.key==="Tab"&&/^[a-z]+$/.test(input.value)&&suggest().length===1){e.preventDefault();choose(methods.get(suggest()[0]));}
    if(e.key==="Enter"){e.preventDefault();run();}
    if(["ArrowUp","ArrowDown"].includes(e.key)){
      e.preventDefault();pointer=Math.max(0,Math.min(history.length,pointer+(e.key==="ArrowUp"?-1:1)));input.value=history[pointer]||"";suggest();
    }
  });
  const v=view("console",h("div",{class:"cmd-desk"},
    h("div",{class:"stack-sm"},h("div",{class:"cluster"},c.pill("ok","Read only"),h("span",{class:"spacer"}),copy,button("Clear",{small:true,on:reset})),
      h("div",{class:"terminal"},output,h("div",{class:"term-entry"},h("b",null,"›"),input,button("Run",{kind:"btn-primary",on:run}))),detail,hint),
    h("div",{class:"card cmd-reference"},h("div",{class:"public-heading"},h("b",null,"Commands"),count),
      h("div",{class:"cmd-search"},search,categories),catalog)));
  reset();v.shown=()=>input.focus({preventScroll:true});
  let owner=state().active,locked=!state().unlocked;
  c.onState(s=>{if(s.active!==owner||locked===s.unlocked){owner=s.active;locked=!s.unlocked;reset();}});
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
    ["swap","Inspect Exchange","getmarketinfo","Mainnet reads public requests from the relay. A match proves no payment. Devnet reads the local test book."],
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
    ["swap","Exchange safety","Mainnet Quick Swap compares signed requests. Matching locks no funds. Private test contracts have separate claim and refund deadlines.","Documentation","docs","Exchange","echange"],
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
  const status=text("Public chat · Read only");
  const pairingHelp=text("Register on the website. Generate a temporary code there to post from this wallet.");
  const code=h("input",{placeholder:"Pairing code",maxlength:20,autocomplete:"off","aria-label":"Talks pairing code"});
  let next=0,owner=state().active;
  const connect=h("div",{class:"field-row",hidden:true},code,button("Pair",{on:async()=>{
    try { await api("/api/talks",{code:code.value}); account.close(); }
    finally { code.value=""; await room.refresh(true); }
  }}));
  const disconnect=button("Disconnect",{on:async()=>{
    try { await api("/api/talks",{disconnect:true}); }
    finally { room.reset(); await room.refresh(true); }
  }});
  disconnect.hidden=true;
  const moderateLink=link("Moderation","moderation");
  moderateLink.hidden=true;
  const room=createRoom({
    portrait:"/assets/zarazi.webp",
    signIn:c.paired?"Open the desktop wallet to post.":"Pair a Talks account to reply and react.",
    accountLabel:c.paired?"Account":"Pair account",
    openAccount:()=>{ if(!account.open)account.showModal(); },
    load:async before=>{
      if(document.hidden||talks.root.hidden||!state()?.unlocked)return;
      next=Date.now()+12000;
      const r=await api("/api/talks"+(before?"?before="+before:""));
      const user=!c.paired&&r.username?{username:r.username,founder:r.username==="zarazi"}:null;
      return {data:r,user};
    },
    onSession:user=>{
      status.textContent=user?"Connected as @"+user.username:"Public chat · Read only";
      pairingHelp.hidden=!!user||c.paired;
      moderateLink.hidden=!user?.founder||c.paired;
      disconnect.hidden=!user||c.paired;
      connect.hidden=!!user||c.paired;
    },
    send:async payload=>{
      if(c.paired||!state()?.unlocked)return;
      await api("/api/talks",payload);
      if(payload.text)c.tone("sent");
    }
  });
  const account=h("dialog",{class:"talk-panel","aria-label":"Talks account"},
    h("div",{class:"talk-dialog-title"},h("h2",null,"Talks account"),button("Close",{on:()=>account.close()})),
    status,moderateLink,disconnect,
    h("div",{class:"founder"},h("span",{class:"talk-avatar"},h("img",{src:"/assets/zarazi.webp",width:48,height:48,alt:""})),h("div",null,h("b",null,"Zarazi Sokani"),text("@zarazi · Founder"))),
    pairingHelp,link("Open Talks","talks"),connect,
    notice("warn","Keep secrets offline","Never post a password, seed phrase or pairing code."));
  account.addEventListener("close",()=>{code.value="";});
  const talks=view("talks",room.root,account);
  talks.shown=()=>room.refresh(true);
  talks.update=()=>{if(Date.now()>=next)room.refresh();};
  c.onState(s=>{
    if(owner!==s.active||!s.unlocked){
      owner=s.active;
      if(account.open)account.close();
      room.reset();
      code.value="";
      connect.hidden=disconnect.hidden=moderateLink.hidden=true;
      status.textContent="";
      next=0;
    }
  });
  const news=view("news",card("Wallet · 1.2.5 · 14 December 2026","swap",h("h2",null,"Public QBQ / BTC requests"),
    text("Enter a QBQ or BTC amount in Quick Swap, match a whole request or withdraw your interest. The wallet checks signatures before a match. No funds move and Mainnet settlement is unavailable."),
    h("div",{class:"cluster"},button("Exchange",{on:()=>go("echange")}))),
    card("Wallet · 1.2.4 · 14 December 2026","btc",h("h2",null,"Receive Bitcoin from Exchange"),
    text("Choose Add Bitcoin to display your receiving QR. Enable live balance for this wallet to check pending and confirmed BTC while the screen is open. The built-in account shares its public address and your IP with Blockstream for balance checks."),
    h("div",{class:"cluster"},button("Bitcoin wallet",{on:()=>go("bitcoin")}),link("Release notes","releases"))),
    card("Wallet · 1.2.2 · 14 December 2026","qsplit",h("h2",null,"Send again with verified change"),
    text("Use eligible change for another payment while the first is pending. Q-Split accepts lists of up to 1,000 recipients within transaction limits. Send starts at the minimum fee. Priority is available only when the queue suggests an earlier block."),
    h("div",{class:"cluster"},button("Send QBQ",{on:()=>go("send")}),button("Q-Split",{on:()=>go("split")}))),
    card("Wallet · 1.2.1","receive",h("h2",null,"Follow incoming payments"),
    text("Your wallet now watches for incoming QBQ while it is open. Pending entries can disappear. Check History for confirmations before releasing goods."),
    h("div",{class:"cluster"},button("Payment history",{on:()=>go("history")}),link("Release notes","releases"))),
    card("Wallet · 1.2.0","bolt",h("h2",null,"Choose how to connect"),
    text("Full DNA checks every block and connects to peers. Light DNA verifies headers and scans filters without downloading the full chain. Keys stay here in both modes."),
    h("div",{class:"cluster"},button("Your DNA",{on:()=>go("dna")}),button("Q-Pay",{on:()=>go("qpay")}))),
    card("Earlier release · 1.1.2","wallet",h("h2",null,"A single public conversation"),
    text("Talks now fills the available space. Read earlier messages, reply and react in one shared conversation."),
    h("div",{class:"cluster"},button("Open Talks",{on:()=>go("talks")}),link("All news","news"),link("Release notes","releases"))),
    card("Earlier release · 1.0.2","wallet",text("Coin control, fee selection, multiple open wallets and a live mining dashboard.")));
  const developers=developerCenter(c,view);
  const chrome=view("chrome",card("Chrome wallet","box",text("The extension can create a separate QBQ wallet and sign payments locally. For a read-only desktop connection, paste the code below into Link. The paired tab can see balances, labels, addresses, history, swaps and network details for 15 minutes. Pairing never grants signing access."),link("Installation guide","chrome"),
    c.paired?notice("ok","Read-only session","Lock the desktop wallet or switch wallet to end this session."):
    h("div",{class:"cluster"},button("Create pairing code",{kind:"btn-primary",on:async()=>{
      const result=await api("/api/chrome/issue",{});
      let timer=setTimeout(()=>c.closeModal(),90000);
      openModal({title:"Connect on this computer",body:[text("One use within 90 seconds. Paste only in the QUBIQOIN extension."),hashbox(result.code,"Copy code")],actions:[button("Close",{on:()=>c.closeModal()})],onClose:()=>clearTimeout(timer)});
    }}),button("Revoke access",{on:async()=>{await api("/api/chrome/revoke",{});toast("Chrome access revoked.");}}))));
  return {map:mapView,talks,news,developers,console:consoleView(c,view),chrome,...buildPayments(c,view,card)};
}
