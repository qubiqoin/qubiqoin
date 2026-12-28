import test from "node:test";
import assert from "node:assert/strict";
import { quoteCandles, quoteLevels, quoteValue, createQuoteChart } from "../shared/quote-chart.js";

const t = 20_000*86400;
const make = (id,side,created,quantity,sats) => ({
  id,side,created,qbq_qubits:quantity*100000000,btc_sats:sats*quantity
});
const rows = [
  make("f","sell",t+23,60,300), make("x","sell",t+24,50,280),
  make("a","buy",t+22,30,250), make("b","buy",t+24,10,260),
  make("c","buy",t+4*900,11,250)
];

test("open quotes produce UTC candles using creation time, gaps and exact live sizes",()=>{
  const bars = quoteCandles(rows,900,t+3600,8);
  assert.deepEqual(bars,[
    {at:t, open:250/1e8, high:300/1e8,low:250/1e8,close:280/1e8,amount:15000000000n,side:"sell"},
    {at:t+3600,open:250/1e8,high:250/1e8,low:250/1e8,close:250/1e8,amount:1100000000n,side:"buy"}
  ]);
  assert.deepEqual(quoteCandles(rows,900,t+3600,4),bars.slice(1));
  assert.deepEqual(quoteCandles(rows,900,t+3599,8),bars.slice(0,1));
  assert.deepEqual(quoteCandles([...rows].reverse(),900,t+3600,8),bars);
  assert.equal(rows[0].id,"f");
  assert.deepEqual(quoteCandles([],900,t,8),[]);
});

test("depth groups equal rational levels and accumulates from the best price on each side",()=>{
  assert.deepEqual(quoteLevels(rows,"buy"),[
    {side:"buy",price:260/1e8,amount:1000000000n},
    {side:"buy",price:250/1e8,amount:5100000000n}
  ]);
  assert.deepEqual(quoteLevels(rows,"sell"),[
    {side:"sell",price:280/1e8,amount:5000000000n},
    {side:"sell",price:300/1e8,amount:11000000000n}
  ]);
  assert.deepEqual(quoteLevels(rows.filter(r=>r.side==="buy"),"sell"),[]);
});

test("USD is presentational only and falls back to eight-place BTC when missing",()=>{
  assert.equal(quoteValue(.000003,5000000),"$0.15");
  assert.equal(quoteValue(.000003,null),"0.00000300");
  assert.equal(quoteValue(.000003,0),"0.00000300");
  assert.equal(quoteValue(.000003,Infinity),"0.00000300");
  assert.equal(quoteValue(1e-13,null),"<0.000000000001");
});

test("the shared chart switches views, supports keyboard inspection and clears every stale mark",tst=>{
  class Element {
    clientWidth=590; clientHeight=280; attrs={}; children=[]; listeners={}; classList={add(){}};
    append(...children){this.children.push(...children);}
    replaceChildren(...children){this.children=children;}
    setAttribute(k,v){this.attrs[k]=String(v);}
    removeAttribute(k){delete this.attrs[k];}
    addEventListener(name,fn){this.listeners[name]=fn;}
  }
  const doc = globalThis.document, ro = globalThis.ResizeObserver;
  tst.after(()=>{globalThis.document=doc;globalThis.ResizeObserver=ro;});
  globalThis.document={createElement:()=>new Element(),createElementNS:()=>new Element()};
  let disconnected=false;
  globalThis.ResizeObserver = class { observe(){} disconnect(){disconnected=true;} };
  const chart = createQuoteChart();
  const [head,controls,info,plot] = chart.root.children[0].children;
  const tabs = controls.children[0].children;
  const ingest = ready => chart.update({ready,rows,time:t+3600,fxCents:5000000});
  ingest(true);
  assert.equal(head.children[1].textContent,"USD");
  assert.match(info.textContent,/\$/);
  head.children[1].listeners.click();
  assert.equal(head.children[1].textContent,"BTC");
  assert.doesNotMatch(info.textContent,/\$/);
  tabs[0].listeners.click();
  const press = key=>plot.listeners.keydown({key,preventDefault(){}});
  press("Home");
  assert.match(info.textContent,/150 QBQ/);
  press("ArrowRight");
  assert.match(info.textContent,/11 QBQ/);
  tabs.at(-1).listeners.click();
  assert.match(info.textContent,/QBQ cumulative/);
  ingest(false);
  assert.match(plot.attrs["aria-label"],/Waiting for network checks/);
  assert.equal(plot.children[0].children.some(n=>n.attrs.class?.startsWith("xtc-up")),false);
  press("Home");
  assert.doesNotMatch(info.textContent,/cumulative/);
  chart.dispose();
  assert.ok(disconnected);
});
