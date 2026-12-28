// Display-only projection of an already validated V2 book. A candle groups
// still-open quotes by creation time. Removed quotes disappear from the plot.
// No rounded or converted value in this module is used to sign a quote.
const intervals = new Map([["15m",900],["1h",3600],["4h",14400],["1D",86400],["Depth",0]]);
const unit = 100000000;
const price = r => r.btc_sats / r.qbq_qubits;
const size = n => n.toLocaleString("en-US", {maximumSignificantDigits:6});
const date = seconds => new Date(seconds * 1000).toISOString().slice(5,16).replace("T"," ");

export function quoteCandles(rows, step, time, count) {
  const end = Math.floor(time / step) * step;
  const start = end - (count - 1) * step;
  const bars = [];
  // Break ties consistently when the same snapshot arrives in a new order.
  const ordered = rows.filter(r => r.created >= start && r.created <= time)
    .sort((a,b) => a.created - b.created || a.id.localeCompare(b.id));
  for (const row of ordered) {
    const at = Math.floor(row.created / step) * step;
    const p = price(row), last = bars.at(-1);
    if (!last || last.at !== at) {
      bars.push({at, open:p, high:p, low:p, close:p, amount:BigInt(row.qbq_qubits), side:row.side});
    } else {
      last.high = Math.max(last.high, p);
      last.low = Math.min(last.low, p);
      last.close = p;
      last.amount += BigInt(row.qbq_qubits);
      last.side = row.side;
    }
  }
  return bars;
}

function compare(a,b) {
  const d = BigInt(a.btc_sats)*BigInt(b.qbq_qubits) - BigInt(b.btc_sats)*BigInt(a.qbq_qubits);
  return d === 0n ? 0 : d < 0n ? -1 : 1;
}
export function quoteLevels(rows, side) {
  const ordered = rows.filter(r => r.side === side)
    .sort((a,b) => compare(a,b) * (side === "buy" ? -1 : 1));
  const levels = [];
  let total = 0n, prev;
  for (const row of ordered) {
    total += BigInt(row.qbq_qubits);
    if (prev && compare(prev,row) === 0) levels.pop();
    levels.push({side, price:price(row), amount:total});
    prev = row;
  }
  return levels;
}

export function quoteValue(btc, cents) {
  const dollars = Number.isSafeInteger(cents) && cents > 0 && cents < 100000000000;
  const n = dollars ? btc * cents / 100 : btc;
  const decimals = Math.min(12,Math.max(dollars ? 2 : 8, 4-Math.floor(Math.log10(n || 1))));
  return (dollars ? "$" : "") + (n > 0 && n < 1e-12 ? "<0.000000000001" :
    n.toLocaleString("en-US", {minimumFractionDigits:dollars ? 2 : 8,maximumFractionDigits:decimals}));
}

function el(tag, name, text) {
  const node = document.createElement(tag);
  node.className = name;
  if (text) node.textContent = text;
  return node;
}

function control(label, title, run) {
  const node = el("button","xtc-action",label);
  node.type = "button";
  node.title = title;
  node.addEventListener("click",run);
  return node;
}

function svg(parent, name, attrs, text) {
  const node = document.createElementNS("http://www.w3.org/2000/svg",name);
  for (const [k,v] of Object.entries(attrs)) node.setAttribute(k,String(v));
  if (text) node.textContent = text;
  parent.append(node);
  return node;
}

export function createQuoteChart() {
  const root = el("section","xt-chart");
  root.setAttribute("aria-label","Open QBQ quotes");
  const panel = el("div","xtc-panel");
  const head = el("div","xtc-head");
  const title = el("strong","xtc-title","Price per QBQ");
  const tabs = el("div","xtc-tabs");
  tabs.setAttribute("role","group");
  tabs.setAttribute("aria-label","Quote interval or depth");
  const info = el("div","xtc-info");
  const plot = el("div","xtc-plot");
  plot.tabIndex = 0;
  plot.setAttribute("role","img");
  const caption = el("div","xtc-caption");
  const modal = el("dialog","xtc-modal");
  modal.setAttribute("aria-label","Expanded QBQ quote chart");

  let period = 86400, preferUsd = true, fx = null, rows = [], time = 0, ready = false;
  let points = [], active = -1, disposed = false, mark = null, signature = "";
  const currency = control("BTC","Show quote prices in USD",()=>{
    preferUsd = !preferUsd;
    render();
  });
  const expand = control("Expand","Expand chart",()=>{
    if (modal.open) return modal.close();
    modal.append(panel);
    expand.textContent = "Close";
    expand.title = "Close expanded chart";
    modal.showModal();
    expand.focus();
  });
  expand.setAttribute("aria-haspopup","dialog");
  modal.addEventListener("close",()=>{
    if (disposed) return;
    root.prepend(panel);
    expand.textContent = "Expand";
    expand.title = "Expand chart";
    expand.focus({preventScroll:true});
  });
  const choices = [];
  for (const [name,step] of intervals) {
    const choice = control(name,step ? name+" quote candles" : "Cumulative open quote depth",()=>{
      period = step;
      render();
    });
    choices.push([choice,step]);
    tabs.append(choice);
  }

  const controls = el("div","xtc-controls");
  const kind = el("small","xtc-kind");
  controls.append(tabs,kind);
  head.append(title,currency,expand);
  panel.append(head,controls,info,plot,caption);
  root.append(panel,modal);

  function select(i) {
    if (!points.length) return;
    active = i;
    const p = points[i < 0 ? points.length-1 : i];
    info.textContent = p.summary;
    info.title = p.summary;
    plot.setAttribute("aria-label",caption.textContent+". "+p.summary+". Use left and right to inspect.");
    mark.setAttribute("visibility",i < 0 ? "hidden" : "visible");
    mark.setAttribute("transform","translate("+p.x+" "+p.y+")");
  }

  function render() {
    if (disposed) return;
    // Polling updates confirmations and observer timestamps. A quote ID
    // binds all chart fields, so keep the pointer and keyboard readout in
    // place when the data that affects the chart has not changed.
    const w = plot.clientWidth, h = plot.clientHeight;
    const key = [w,h,ready,period,period && Math.floor(time/period),fx,preferUsd,
      ...rows.map(q=>q.id)].join("|");
    if (key === signature) return;
    signature = key;
    active = -1;
    points = [];
    const money = preferUsd && fx ? fx : null;
    const rate = p => quoteValue(p,money);
    const unitLabel = money ? "USD" : "BTC";
    currency.textContent = unitLabel;
    currency.disabled = !fx;
    currency.title = !fx ? "USD conversion unavailable" : "Show prices in "+(money ? "BTC" : "USD");
    currency.setAttribute("aria-label",currency.title);
    for (const [choice,step] of choices) choice.setAttribute("aria-pressed",String(period === step));
    title.textContent = period ? "Price per QBQ" : "Market depth";
    kind.textContent = period ? "Open quotes · UTC" : "Cumulative QBQ";
    caption.textContent = (period ? "Open quotes by placement · Size in QBQ" : "Open bids & asks · QBQ depth") +
      (money ? " · Current USD rate" : " · BTC per QBQ");
    plot.replaceChildren();
    if (w < 80 || h < 60) return;

    const count = period === 86400 ? 30 : period === 14400 ? 42 : period === 3600 ? 24 : 48;
    const start = period ? (Math.floor(time/period)-count+1)*period : 0;
    const bars = period ? quoteCandles(rows,period,time,count) : [];
    const bids = period ? [] : quoteLevels(rows,"buy");
    const asks = period ? [] : quoteLevels(rows,"sell");
    const levels = [...bids,...asks];
    const empty = !bars.length && !levels.length;
    const top = 10, bottom = h-21;
    const floor = period ? bottom-Math.round(h*.19) : bottom;
    const left = 3, right = Math.max(left+12, w-(empty ? 4 : money ? 71 : 91)), width = right-left;
    const layer = svg(plot,"svg",{viewBox:"0 0 "+w+" "+h,"aria-hidden":"true",class:"xtc-layer"});
    const line = (x1,y1,x2,y2,cls) => svg(layer,"line",{x1,y1,x2,y2,class:cls});
    const label = (x,y,t,anchor="start") => svg(layer,"text",{x,y,"text-anchor":anchor},t);
    const quantities = levels.map(v=>Number(v.amount)/unit);
    const lower = bars.length ? Math.min(...bars.map(b=>b.low)) : 0;
    const upper = bars.length ? Math.max(...bars.map(b=>b.high)) : Math.max(1e-20,...quantities);
    const padding = Math.max(upper-lower,upper*.01)*.09;
    const min = Math.max(0,lower-padding), max = upper+padding;
    const y = n => floor-(n-min)/(max-min)*(floor-top);
    const prices = levels.map(v=>v.price);
    const first = levels.length ? Math.min(...prices) : 0;
    const last = levels.length ? Math.max(...prices) : 1;
    const margin = Math.max(last-first,last*.01)*.06;
    const lo = Math.max(0,first-margin), hi = last+margin;
    const depthX = p => left + width*(p-lo)/(hi-lo);
    const across = w < 390 ? 2 : w < 660 ? 3 : 5;
    const down = h < 230 ? 3 : 5;
    for (let k=0; k<=down; k++) {
      const pos = Math.round(top+(floor-top)*k/down)+.5;
      line(left,pos,right,pos,"xtc-guide");
      const n = max-(max-min)*k/down;
      if (!empty) {
        const value = period ? rate(n) : size(n);
        const tick = label(right+6,pos+3,value);
        if (value.length*6 > w-right-8) {
          tick.setAttribute("textLength",String(w-right-8));
          tick.setAttribute("lengthAdjust","spacingAndGlyphs");
        }
      }
    }
    if (period) line(left,bottom,right,bottom,"xtc-guide");
    for (let k=0; k<=across; k++) {
      const at = Math.round((count-1)*k/across);
      const x = left+width*(period ? (at+.5)/count : k/across);
      line(x,top,x,bottom,"xtc-guide");
      const anchor = k===0 ? "start" : k===across ? "end" : "middle";
      if (period && time) {
        const t = date(start+at*period);
        label(x,h-5,period >= 14400 ? t.slice(0,5) : t.slice(6),anchor);
      } else if (!period && !empty && (k===0 || k===across || width/across > 85)) {
        label(x,h-5,rate(lo+(hi-lo)*k/across),anchor);
      }
    }

    if (empty) {
      const message = !ready ? "Waiting for network checks" :
        rows.length ? "No placements in this interval" : "Waiting for open quotes";
      info.textContent = period ? "O —    H —    L —    C —" : "Bid —    Ask —";
      info.removeAttribute("title");
      plot.setAttribute("aria-label",caption.textContent+". "+message);
      layer.classList.add("xtc-idle");
      const callout = el("div","xtc-empty");
      const emblem = svg(callout,"svg",{viewBox:"0 0 28 28","aria-hidden":"true"});
      svg(emblem,"path",{d:"M5 6v4m0 8v4m9-20v4m0 9v4m9-10v3m0 9v4"});
      for (const [x,y] of [[2.5,10],[11.5,6],[20.5,12]]) {
        svg(emblem,"rect",{x,y,width:5,height:8,rx:1});
      }
      callout.append(el("strong","",message),el("small","",rows.length ?
        "Try a longer interval or Depth." : "Only confirmed locks appear here."));
      plot.append(callout);
      return;
    }

    if (period) {
      const barWidth = Math.min(23,Math.max(1,width/count*.58));
      const volume = Math.max(...bars.map(v=>Number(v.amount)));
      for (const b of bars) {
        const x = left + width*((b.at-start)/period+.5)/count;
        const up = b.open === b.close ? b.side === "buy" : b.close > b.open;
        const cls = up ? "xtc-up" : "xtc-down";
        const height = Math.abs(y(b.open)-y(b.close));
        const vol = Math.max(1,(bottom-floor-7)*Number(b.amount)/volume);
        line(x,y(b.high),x,y(b.low),cls);
        svg(layer,"rect",{x:x-barWidth/2,y:Math.min(y(b.open),y(b.close))-(height<1 ? 1 : 0),
          width:barWidth,height:Math.max(2,height),class:cls});
        svg(layer,"rect",{x:x-barWidth/2,y:bottom-vol,width:barWidth,height:vol,class:cls+" xtc-volume"});
        points.push({x,y:y(b.close),summary:date(b.at)+" UTC   O "+rate(b.open)+"   H "+rate(b.high)+
          "   L "+rate(b.low)+"   C "+rate(b.close)+"   ·   "+size(Number(b.amount)/unit)+" QBQ"});
      }
      const lastPoint = points.at(-1);
      line(left,lastPoint.y,right,lastPoint.y,"xtc-last");
    } else {
      for (const side of [bids,asks]) {
        if (!side.length) continue;
        const cls = side === bids ? "xtc-up" : "xtc-down";
        const edge = side === bids ? left : right;
        let path = "M "+depthX(side[0].price)+" "+floor;
        for (const l of side) {
          const x = depthX(l.price), amount = Number(l.amount)/unit, py = y(amount);
          path += " H "+x+" V "+py;
          points.push({x,y:py,summary:(side===bids?"Bid ":"Ask ")+rate(l.price)+" "+unitLabel+
            "   ·   "+size(amount)+" QBQ cumulative"});
        }
        path += " H "+edge;
        svg(layer,"path",{d:path+" V "+floor+" Z",class:cls+" xtc-area"});
        svg(layer,"path",{d:path,class:cls+" xtc-stair"});
      }
      points.sort((a,b)=>a.x-b.x);
    }
    mark = svg(layer,"g",{class:"xtc-cursor"});
    svg(mark,"line",{x1:-w,x2:w,y1:0,y2:0});
    svg(mark,"line",{x1:0,x2:0,y1:-h,y2:h});
    svg(mark,"circle",{cx:0,cy:0,r:4});
    select(-1);
  }

  function follow(event) {
    if (!points.length) return;
    const box = plot.getBoundingClientRect();
    const distance = p => Math.abs(p.x-event.clientX+box.left);
    let nearest = 0;
    for (let i=1; i<points.length; i++) {
      const d = distance(points[i]), best = distance(points[nearest]);
      if (d<best || (d===best && Math.abs(points[i].y-event.clientY+box.top) <
          Math.abs(points[nearest].y-event.clientY+box.top))) nearest = i;
    }
    if (nearest !== active) select(nearest);
  }
  plot.addEventListener("pointermove",follow);
  plot.addEventListener("pointerdown",follow);
  plot.addEventListener("pointerleave",()=>select(-1));
  plot.addEventListener("blur",()=>select(-1));
  plot.addEventListener("keydown",event=>{
    if (!points.length) return;
    const last = points.length-1;
    const index = {Home:0,End:last,ArrowLeft:active < 0 ? last : Math.max(0,active-1),
      ArrowRight:Math.min(last,active+1)}[event.key];
    if (Number.isInteger(index)) {
      event.preventDefault();
      select(index);
    }
  });
  const resize = new ResizeObserver(render);
  resize.observe(plot);
  render();
  return {
    root,
    update(snapshot) {
      if (disposed) return;
      ready = snapshot.ready === true;
      time = snapshot.time || 0;
      rows = ready ? snapshot.rows : [];
      const cents = snapshot.fxCents;
      fx = Number.isSafeInteger(cents) && cents > 0 && cents < 100000000000 ? cents : null;
      render();
    },
    dispose() {
      disposed = true;
      resize.disconnect();
      if (modal.open) modal.close();
      points = rows = [];
      signature = "";
    }
  };
}
