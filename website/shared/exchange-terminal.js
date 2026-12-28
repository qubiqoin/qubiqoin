// A common, read-only projection of the already validated locked book.
// No feed reads, signatures or spending capabilities live in this module.
import { createQuoteChart } from "./quote-chart.js";
import { createQuoteTicket } from "./quote-ticket.js";

const el = (tag, cls, ...children) => {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  node.append(...children);
  return node;
};
function button(label, cls, onClick) {
  const b = el("button", cls, label);
  b.type = "button";
  b.addEventListener("click", onClick);
  return b;
}
const text = (node, value) => {
  if (node.textContent !== value) node.textContent = value;
};
function scaled(n, d, decimals, min = 0) {
  const scale = 10n ** BigInt(decimals);
  const raw = (n * scale + d/2n)/d;
  if (n && !raw) return "<0." + "0".repeat(decimals - 1) + "1";
  const fraction = (raw%scale).toString().padStart(decimals,"0").replace(/0+$/,"").padEnd(min,"0");
  return (raw/scale).toLocaleString("en-US") + (fraction ? "." + fraction : "");
}
const amount = n => scaled(BigInt(n), 100000000n, 8);
const total = (list, field) => list.reduce((n,r) => n + BigInt(r[field]), 0n);
const unit = r => scaled(BigInt(r.btc_sats), BigInt(r.qbq_qubits), 12, 8);
const fiat = (r, cents) => "$" + scaled(BigInt(r.btc_sats)*BigInt(cents), BigInt(r.qbq_qubits)*100n, 8, 2);
const gross = (n, cents) => "$" + scaled(n*BigInt(cents),10000000000n,2,2);
const rateOrder = (a,b) => {
  const n = BigInt(a.btc_sats)*BigInt(b.qbq_qubits) - BigInt(b.btc_sats)*BigInt(a.qbq_qubits);
  return n < 0n ? -1 : n > 0n ? 1 : a.created - b.created || a.id.localeCompare(b.id);
};
export function quoteStats(rows) {
  const sells = rows.filter(q => q.side === "sell").sort(rateOrder);
  const buys = rows.filter(q => q.side === "buy").sort((a,b) => -rateOrder(a,b));
  const ask = sells[0], bid = buys[0];
  let spread = "—";
  if (ask && bid) {
    const high = BigInt(ask.btc_sats)*BigInt(bid.qbq_qubits);
    const low = BigInt(bid.btc_sats)*BigInt(ask.qbq_qubits);
    spread = low > high ? "Crossed" : scaled(100n*(high-low),high,2,2)+"%";
  }
  return { sells, buys, ask, bid, spread, offered:total(sells,"qbq_qubits"), requested:total(buys,"btc_sats") };
}
const utc = ts => new Date(ts*1000).toISOString().slice(5,16).replace("T"," ");
function indicator(name) {
  const node = el("span","xt-status",name);
  return { node, set: ok => {
    node.dataset.ready = String(!!ok);
    const label = name + (ok ? " · Ready" : " · Unavailable");
    text(node,label);
  }};
}

export function createExchangeTerminal({onInspect,onList=null,onRefresh,downloadLink}) {
  const chart = createQuoteChart();
  const ticket = createQuoteTicket({onList, onInspect: inspect, downloadLink});
  const qbq = indicator("QBQ"), bitcoin = indicator("Bitcoin");
  const timestamp = el("span","xt-clock");
  const pair = el("div","xt-pair",
    el("div","xt-pair-icons",el("i","xt-q"),el("i","xt-b","₿")),
    el("div","",el("b","","QBQ / BTC"),el("small","","Locked quotes")));
  const metrics = ["Best ask","Best bid","Spread","QBQ offered","BTC bid total"].map(label =>
    el("div","xt-metric",el("small","",label),el("strong","","—"),el("small","","—")));
  function metric(i, main, sub) {
    text(metrics[i].children[1],main);
    text(metrics[i].lastElementChild,sub);
  }
  const refresh = button("Refresh","xt-refresh",()=>onRefresh?.());
  refresh.setAttribute("aria-label","Refresh quotes");
  const tape = el("div","xt-surface xt-tape",
    el("div","xt-metrics",pair,...metrics),
    el("div","xt-health",qbq.node,bitcoin.node,el("span","xt-condition","6+ confirmations · No swap execution"),timestamp,refresh));
  const search = el("input","xt-search");
  search.type = "search";
  search.placeholder = "Find a quote ID";
  search.autocomplete = "off";
  search.spellcheck = false;
  search.maxLength = 64;
  search.setAttribute("aria-label","Filter by quote ID");
  const searchButton = button("Find","xt-find",()=>{
    const hits = book.querySelectorAll(".xt-quote");
    if (hits.length === 1 && search.value.trim()) hits[0].click();
    else if (hits.length) hits[0].focus();
    else search.focus();
  });
  const count = el("small","xt-count");
  const header = el("header","xt-header",el("h2","","Order book"),count);
  const splitPrice = el("strong","","—");
  const splitLabel = el("span","","Spread");
  const quoteUnit = el("small","");
  const middle = el("div","xt-spread",el("div","",splitPrice,quoteUnit),splitLabel);
  const sides = ["sell","buy"].map(side=>{
    const id = "locked-"+side;
    const n = el("span","","—");
    n.id = id+"-count";
    const list = el("div","xt-orders");
    list.id = id;
    const volume = el("small","");
    const price = el("span","","Price");
    const section = el("section","xt-side xt-"+side,
      el("div","xt-side-head",el("b","",side==="sell"?"Sell offers (":"Buy offers (",n,")"),volume),
      el("div","xt-grid xt-labels",price,el("span","","QBQ"),el("span","","Total BTC")),list);
    return {side,n,list,volume,price,section};
  });
  const book = el("section","xt-surface xt-book",header,el("div","xt-filter",search,searchButton),
    sides[0].section,middle,sides[1].section);
  const sortTabs = ["Recent quotes","Expiring soon"].map((name,i)=>button(name,"xt-tab",()=>{
    sortMode=i;
    paintRecent();
  }));
  const recent = el("div","xt-recent-rows");
  const recentUnit = el("span","","Price");
  const activity = el("section","xt-surface xt-activity",
    el("div","xt-header",el("div","xt-tabs",...sortTabs),el("small","","Whole lots")),
    el("div","xt-history xt-labels",el("span","","UTC"),el("span","","Side"),recentUnit,el("span","","QBQ"),el("span","","BTC")),recent);
  const root = el("div","xt-terminal",tape,el("div","xt-workspace",
    el("div","xt-trend",el("div","xt-surface xt-chart-host",chart.root),activity),
    book,el("div","xt-surface xt-ticket-host",ticket.root)));
  let current=[],owned=new Set(),ready=false,fx=null,sortMode=0,lastKey="",disposed=false;
  function inspect(row) {
    const fresh = ready && !disposed && current.find(q => q.id===row?.id);
    if (fresh) onInspect(fresh);
  }
  function restore(list, nodes) {
    const focused = list.contains(document.activeElement)?document.activeElement.dataset.id:null;
    const top = list.scrollTop;
    list.replaceChildren(...nodes);
    if (focused) Array.from(list.children).find(x=>x.dataset.id===focused)?.focus({preventScroll:true});
    list.scrollTop = top;
  }
  const formatted = q => fx ? fiat(q,fx) : unit(q);
  function paintRecent(){
    sortTabs.forEach((tab,i)=>tab.setAttribute("aria-pressed", String(sortMode===i)));
    text(recentUnit,fx?"Price · USD":"Price · BTC");
    const entries = [...current].sort((a,b)=>sortMode?a.expires-b.expires:b.created-a.created).slice(0,50);
    const nodes = entries.map(q=>{
      const b=button("","xt-history xt-tr "+(q.side==="sell"?"xt-sell":"xt-buy"),()=>inspect(q));
      b.dataset.id=q.id;
      b.append(el("span","",utc(sortMode?q.expires:q.created)),el("b","",q.side==="sell"?"Sell":"Buy"),
        el("span","",formatted(q)),el("span","",amount(q.qbq_qubits)),el("span","",amount(q.btc_sats)));
      return b;
    });
    restore(recent,nodes.length?nodes:[el("div","xt-empty",ready?"No active quotes":"Waiting for network checks")]);
  }
  function paintBook(){
    const stats=quoteStats(current);
    const query=search.value.trim().toLowerCase();
    const hits=current.filter(q=>q.id.includes(query));
    text(count,ready?(query?hits.length+" of ":"")+current.length+" active":"Unavailable");
    for (const {side,n,list,volume,price} of sides) {
      const isAsk=side==="sell";
      const group = (isAsk?stats.sells:stats.buys).filter(q=>q.id.includes(query));
      text(n,ready?String(group.length):"—");
      const aggregate=total(group,"qbq_qubits");
      text(volume,ready?amount(aggregate)+" QBQ":"—");
      text(price,fx?"Price · USD":"Price · BTC");
      const peak=group.reduce((v,q)=>Math.max(v,q.qbq_qubits),1);
      const nodes=group.map(q=>{
        const b=button("","xt-grid xt-quote",()=>inspect(q));
        b.dataset.id=q.id;
        b.title="Quote "+q.id+" · "+unit(q)+" BTC per QBQ";
        const depth=el("progress","xt-depth");
        depth.setAttribute("aria-hidden","true");
        depth.max=peak; depth.value=q.qbq_qubits;
        b.append(depth,el("b","",formatted(q)),el("span","",amount(q.qbq_qubits)+(owned.has(q.id)?" •":"")),
          el("span","",amount(q.btc_sats)),el("span","xt-sr",unit(q)+" BTC per QBQ"+(owned.has(q.id)?" · Yours":"")));
        return b;
      });
      const label=!ready?"Checks unavailable":query?"No matching ID":isAsk?"No sell offers":"No buy offers";
      restore(list,nodes.length?nodes:[el("div","xt-empty",label)]);
    }
    text(splitPrice,stats.spread);
    text(quoteUnit,"Bid–ask spread");
    text(splitLabel,current.length?"Whole lots":"No quotes");
    for (const [i,row] of [stats.ask,stats.bid].entries()) {
      metric(i,row?formatted(row):"—",row?(fx?unit(row)+" BTC":"BTC per QBQ"):ready?(i?"No bids":"No asks"):"Awaiting checks");
    }
    metric(2,stats.spread,"Ask vs bid");
    metric(3, ready?amount(stats.offered):"—",stats.sells.length+" sell "+(stats.sells.length===1?"quote":"quotes"));
    metric(4, ready?amount(stats.requested):"—",fx&&stats.requested?"≈ "+gross(stats.requested,fx):stats.buys.length+" buy "+(stats.buys.length===1?"quote":"quotes"));
  }
  search.addEventListener("input",paintBook);
  search.addEventListener("keydown",e=>{if(e.key==="Enter"){e.preventDefault();searchButton.click();}});
  return {root,update(model){
    if(disposed)return;
    ready=!!model.ready;
    current=ready?model.rows:[];
    owned=new Set((model.owned||[]).map(q=>q.id));
    fx=Number.isSafeInteger(model.fxCents)&&model.fxCents>0?model.fxCents:null;
    qbq.set(model.qbqReady);bitcoin.set(model.btcReady);
    refresh.disabled=!!model.busy;
    text(timestamp,model.time?new Date(model.time*1000).toISOString().slice(11,19)+" UTC":"Checking…");
    const safe={...model,rows:current,ready,fxCents:fx,owned:model.owned||[]};
    ticket.update(safe);chart.update(safe);
    const key=[ready,fx,current.map(q=>q.id),...owned].join("|");
    if(key!==lastKey){lastKey=key;paintBook();paintRecent();}
  },dispose(){disposed=true;current=[];owned.clear();chart.dispose();ticket.dispose();root.replaceChildren();}};
}
