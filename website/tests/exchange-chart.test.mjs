import test from "node:test";
import assert from "node:assert/strict";
import { createMarketChart, fillCandles, requestDepth, requestHistory, requestBalance } from "../shared/exchange-chart.js";

const row = (side, price, quantity, at) => ({
  side, amount: BigInt(quantity) * 100000000n, sats: BigInt(price) * BigInt(quantity), at
});

test("depth groups identical rational levels and accumulates from the best offer on each side", () => {
  const rows = [row("buy", 102, 7), row("sell", 110, 9), row("buy", 104, 5),
    row("sell", 108, 6), row("sell", 110, 3), row("buy", 102, 2)];
  assert.deepEqual(requestDepth(rows, "buy"), [
    {side:"buy",rate:104,quantity:5}, {side:"buy",rate:102,quantity:14}
  ]);
  assert.deepEqual(requestDepth(rows, "sell"), [
    {side:"sell",rate:108,quantity:6}, {side:"sell",rate:110,quantity:18}
  ]);
  assert.deepEqual(requestDepth([], "buy"), []);
  assert.equal(rows[0].sats, 714n);
});

test("candles use UTC boundaries, sort fills, sum qubits and keep missing intervals empty", () => {
  const trades = [[901,21], [900,20], [965,17], [902,25], [2700,27], [2741,50], [899,41]]
    .map(([at,rate]) => row(null,rate,3,at));
  assert.deepEqual(fillCandles(trades, 900, 2740, 3), [
    {at:900,open:20,high:25,low:17,close:17,volume:1200000000n},
    {at:2700,open:27,high:27,low:27,close:27,volume:300000000n}
  ]);
  assert.deepEqual(fillCandles([], 3600, 2740), []);
  assert.equal(trades[0].at,901);
});

const DAY=86400, today=21000*DAY, asOf=today+1000;
const sample=(offset,ask=210,bid=200)=>({
  day:today-offset*DAY,at:asOf-offset*DAY,fx_at:asOf-offset*DAY-10,fx_cents:8500000,
  bid:bid ? {qbq_qubits:10000000000,btc_sats:bid*100} : null,
  ask:ask ? {qbq_qubits:10000000000,btc_sats:ask*100} : null
});

test("daily history honors UTC bounds, missing days, missing sides and original quote age", () => {
  const rows=[sample(29), sample(7), sample(6,null), sample(0,220,null)];
  assert.equal(requestHistory(rows,asOf,30).length,4);
  const week=requestHistory(rows,asOf,7);
  assert.equal(week.length,2);
  assert.equal(week[0].ask,null);
  assert.equal(week[0].bid,200);
  assert.equal(week[1].bid,null);
  assert.equal(week[1].ask,220);
  rows.at(-1).fx_at=asOf-120;
  const usd=requestHistory(rows,asOf,7,true);
  assert.ok(Math.abs(usd[0].bid-0.17) < Number.EPSILON);
  assert.equal(usd[1].ask,null);
  assert.equal(requestHistory(rows,asOf,7)[1].ask,220);
});

test("reject inconsistent history independently of the order book", () => {
  const valid=sample(0);
  for(const rows of [null,[null],[sample(30)],[sample(0),sample(2)],[valid,valid],
      [{...valid,day:today+1}],[{...valid,at:asOf+1}],[{...valid,ask:{qbq_qubits:0,btc_sats:2000}}],
      [{...valid,at:today-1}],Array(31).fill(valid)]) {
    assert.deepEqual(requestHistory(rows,asOf,30),[]);
  }
  assert.equal(requestBalance([]),null);
  assert.equal(requestBalance([row("sell",10,2),row("buy",12,1)]),333);
  assert.equal(requestBalance([row("buy",10,20000000)]),1000);
});

test("chart displays live depth in USD, uses each day's own rate, and falls back to BTC", t => {
  // Exercise the shared chart's actual labels, units and keyboard readouts.
  const labels = [];
  const ctx = {
    setTransform(){}, clearRect(){ labels.length=0; }, beginPath(){}, arc(){}, moveTo(){},
    lineTo(){}, stroke(){}, fill(){}, fillRect(){}, setLineDash(){},
    fillText(value){ labels.push(value); }, createLinearGradient(){ return {addColorStop(){}}; }
  };
  class Element {
    children=[]; dataset={}; events={}; attrs={}; clientWidth=480; clientHeight=240;
    append(...children){ this.children.push(...children); }
    replaceChildren(...children){ this.children=children; }
    setAttribute(key,value){ this.attrs[key]=value; }
    addEventListener(key,callback){ this.events[key]=callback; }
    querySelectorAll(){ return this.children.filter(el=>el.dataset.candle); }
    getContext(){ return ctx; }
  }
  class Observer { observe(){} disconnect(){} }
  const env = {
    document:{createElement:()=>new Element()}, window:{devicePixelRatio:1},
    getComputedStyle:()=>({getPropertyValue:()=>"#000"}),
    ResizeObserver:Observer, MutationObserver:Observer,
    Path2D:class { moveTo(){} lineTo(){} closePath(){} }
  };
  for(const [key,value] of Object.entries(env)){
    const original = Object.getOwnPropertyDescriptor(globalThis,key);
    t.after(()=>{ if(original) Object.defineProperty(globalThis,key,original); else delete globalThis[key]; });
    globalThis[key]=value;
  }
  const chart=createMarketChart();
  t.after(()=>chart.dispose());
  const [header,info,canvas,,caption]=chart.root.children;
  const tabs=header.children[1].children;
  const currency=tabs.at(-1);
  const focus=()=>canvas.events.keydown({key:"ArrowRight",preventDefault(){}});
  const update=(fx,history=[sample(0)])=>chart.update([row("buy",200,10)],
    [row(null,200,10,asOf)],asOf,history,fx);
  update(6000000);
  assert.match(caption.textContent,/USD \/ QBQ/);
  assert.ok(labels.includes("$0.12"));
  focus();
  assert.match(info.textContent,/\$0\.12 \/ QBQ/);
  currency.events.click();
  focus();
  assert.match(info.textContent,/0\.000002 BTC \/ QBQ/);
  update(6000000);
  assert.equal(currency.textContent,"BTC");
  currency.events.click();
  for(const fx of [undefined,0,-1,Infinity,100000000000]){
    update(fx);
    assert.equal(currency.hidden,true);
    assert.match(caption.textContent,/BTC \/ QBQ/);
    assert.ok(labels.includes("0.000002"));
  }
  update(6000000);
  tabs.find(el=>el.textContent==="7D").events.click();
  assert.equal(info.children[0].textContent,"Bid $0.17");
  update(6000000,[{...sample(0),fx_at:asOf-120}]);
  assert.equal(info.children[0].textContent,"Bid 0.000002 BTC");
  tabs.find(el=>el.textContent==="15m").events.click();
  assert.equal(currency.hidden,true);
  assert.match(canvas.attrs["aria-label"],/C 0\.000002 BTC/);
});
