// A read-only projection of validated market data, shared by the site and wallet.
// Only fills can form candles. Unfunded requests always have a separate depth view.
// Rounded chart coordinates never feed back into pricing, matching or signing.
const unit = 100000000;
const fmt = n => n.toLocaleString("en-US", {maximumSignificantDigits: 6});
const price = row => Number(row.sats) / Number(row.amount) * unit;
const clock = at => new Date(at * 1000).toISOString().slice(5,16).replace("T", " ");

const DAY = 86400, LIMIT = 2100000000000000;
const quantity = (n, min) => Number.isSafeInteger(n) && n >= min && n <= LIMIT;
const pair = row => row === null || (quantity(row?.qbq_qubits, 100000) && quantity(row?.btc_sats, 2000));

// These are daily observations of unfunded requests. An unavailable day
// remains a gap. A malformed optional history cannot invalidate a live book.
export function requestHistory(rows, asOf, days, dollars = false) {
  if (!Array.isArray(rows) || rows.length > 30 || ![7,30].includes(days) ||
      !Number.isSafeInteger(asOf) || asOf < 500000000 || asOf > 4102444800) return [];
  const end = Math.floor(asOf / DAY) * DAY;
  let previous = end - 30*DAY;
  const out = [];
  for (const r of rows) {
    if (!Number.isSafeInteger(r?.day) || r.day % DAY || r.day <= previous || r.day > end ||
        !Number.isSafeInteger(r.at) || r.at < r.day || r.at >= r.day + DAY || r.at > asOf ||
        !pair(r.ask) || !pair(r.bid)) return [];
    previous = r.day;
    if (r.day <= end - days*DAY) continue;
    // A historical conversion is valid only with that sample's own rate.
    const fx = Number.isSafeInteger(r.fx_cents) && r.fx_cents > 0 && r.fx_cents < 100000000000 &&
      Number.isSafeInteger(r.fx_at) && r.fx_at <= r.at && r.at-r.fx_at < 120 ? r.fx_cents : null;
    const rate = row => !row || (dollars && !fx) ? null :
      row.btc_sats / row.qbq_qubits * (dollars ? fx/100 : unit);
    out.push({day:r.day, at:r.at, ask:rate(r.ask), bid:rate(r.bid)});
  }
  return out;
}

// The proportions are calculated with integer qubits. They indicate posted
// interest, never the probability of filling a trade or a verified price.
export function requestBalance(rows) {
  let buy = 0n, sell = 0n;
  for (const row of rows) {
    if (row.side === "buy") buy += row.amount;
    if (row.side === "sell") sell += row.amount;
  }
  return buy + sell ? Number((buy*1000n + (buy+sell)/2n) / (buy+sell)) : null;
}

export function requestDepth(rows, side) {
  const levels = [];
  const sorted = rows.filter(r => r.side === side).sort((a,b) => {
    const diff = a.sats * b.amount - b.sats * a.amount;
    return diff === 0n ? 0 : (diff < 0n ? -1 : 1) * (side === "buy" ? -1 : 1);
  });
  let sum = 0n, previous;
  for (const r of sorted) {
    sum += r.amount;
    if (previous && previous.sats * r.amount === r.sats * previous.amount) levels.pop();
    levels.push({rate: price(r), quantity: Number(sum) / unit, side});
    previous = r;
  }
  return levels;
}

export function fillCandles(fills, seconds, asOf, count = 48) {
  const end = Math.floor(asOf / seconds) * seconds;
  const candles = [];
  for (const fill of [...fills].sort((a,b) => a.at - b.at)) {
    if (fill.at > asOf || fill.at < end - seconds * (count - 1)) continue;
    const at = Math.floor(fill.at / seconds) * seconds;
    const p = price(fill);
    const last = candles.at(-1);
    if (!last || last.at !== at) {
      candles.push({at, open:p, high:p, low:p, close:p, volume:fill.amount});
    } else {
      last.high = Math.max(last.high, p);
      last.low = Math.min(last.low, p);
      last.close = p;
      last.volume += fill.amount;
    }
  }
  return candles;
}

function element(tag, name, text = "") {
  const el = document.createElement(tag);
  el.className = name;
  el.textContent = text;
  return el;
}

export function createMarketChart() {
  const root = element("section", "qx-chart");
  root.setAttribute("aria-label", "QBQ and Bitcoin market chart");
  const header = element("header", "qx-chart-head");
  const title = element("strong", "", "QBQ / BTC");
  const tabs = element("div", "qx-periods");
  tabs.setAttribute("role", "group");
  tabs.setAttribute("aria-label", "Depth, daily observations or reported fills");
  const info = element("div", "qx-info");
  const demand = element("div", "qx-demand");
  const buy = element("span", "qx-bid"), sell = element("span", "qx-ask");
  const weight = element("progress", "qx-weight");
  weight.max = 1000;
  weight.setAttribute("aria-label", "Buy share of open QBQ requests");
  demand.append(buy,weight,sell);
  demand.hidden=true;
  const canvas = element("canvas", "qx-canvas");
  canvas.tabIndex = 0;
  canvas.setAttribute("role", "img");
  const caption = element("div", "qx-caption");
  header.append(title, tabs);
  root.append(header, info, canvas, demand, caption);
  const ctx = canvas.getContext("2d");
  let interval = 0, bids = [], asks = [], fills = [], asOf = 0, active = -1;
  let dots = [], samples = [], preferDollars = true, spotCents = null;
  const currency = element("button", "qx-unit", "BTC");
  currency.type = "button";
  currency.hidden = true;
  currency.addEventListener("click", () => {
    preferDollars = !preferDollars;
    active=-1;
    paint();
  });
  for (const [name, value] of [["Depth",0],["7D",-7],["30D",-30],["15m",900],["1h",3600],["4h",14400],["1D",86400]]) {
    const b = element("button", "", name);
    b.type = "button";
    if (value>0) b.dataset.candle = "true";
    b.title = value<0 ? "Daily best requested prices over "+(-value)+" UTC days" :
      value ? "Reported fills in " + name + " intervals" : "Cumulative signed requests";
    b.setAttribute("aria-pressed", String(value === interval));
    b.addEventListener("click", () => {
      interval = value;
      active = -1;
      for (const key of tabs.children) if (key !== currency) key.setAttribute("aria-pressed", String(key === b));
      paint();
    });
    tabs.append(b);
  }
  tabs.append(currency);

  function paint() {
    const w = canvas.clientWidth, h = canvas.clientHeight;
    if (!ctx || !w || !h) return;
    const scale = Math.min(window.devicePixelRatio || 1, 3);
    const width = Math.round(w*scale), height = Math.round(h*scale);
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    ctx.setTransform(width / w, 0, 0, height / h, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const colors = getComputedStyle(root);
    const color = name => colors.getPropertyValue(name).trim();
    const green = color("--qx-buy"), red = color("--qx-sell");
    const muted = color("--text-secondary"), fg = color("--text-primary");
    const line = (x1,y1,x2,y2,c) => {
      ctx.beginPath(); ctx.moveTo(x1,y1); ctx.lineTo(x2,y2);
      ctx.strokeStyle = c; ctx.stroke();
    };
    const label = (text,x,y,align="left",ink=muted,limit=100) => {
      ctx.font = "11px ui-monospace, Consolas, monospace";
      ctx.textAlign = align;
      ctx.fillStyle = ink;
      ctx.fillText(text,x,y,limit);
    };
    const daily = interval < 0;
    const days = -interval;
    // Keep the book, candle and history APIs in their original units. Only
    // displayed labels change. A live estimate never reprices an older day.
    const historicalUsd = daily ? requestHistory(samples,asOf,days,true) : [];
    const canConvert = daily ? historicalUsd.some(r=>r.bid!==null || r.ask!==null) :
      interval === 0 && spotCents !== null;
    const dollars = preferDollars && canConvert;
    const currencyName = dollars ? "USD" : "BTC";
    currency.hidden = !canConvert;
    currency.textContent = currencyName;
    currency.title = "Show " + (dollars ? "BTC" : "USD") + " per QBQ";
    currency.setAttribute("aria-label", "Display rates in USD per QBQ");
    currency.setAttribute("aria-pressed", String(dollars));
    const history = !daily ? [] : dollars ? historicalUsd : requestHistory(samples,asOf,days);
    const rate = value => dollars ? "$" + fmt(daily ? value : value / unit * spotCents / 100) :
      fmt(value / unit);
    const shown = value => value === null ? "—" : rate(value) + (dollars ? "" : " BTC");
    const seen = history.filter(r=>r.bid!==null || r.ask!==null);
    const points = seen.flatMap(r=>[r.ask,r.bid]).filter(n=>n!==null);
    const candles = interval > 0 ? fillCandles(fills, interval, asOf) : [];
    const levels = [...bids,...asks];
    const empty = daily ? !points.length : interval ? !candles.length : !levels.length;
    const left = 6, right = empty ? w-6 : w - (w < 360 ? 64 : 83), top = 14, bottom = empty ? h-14 : h-32;
    const span = right - left;
    const rates = levels.map(r => r.rate);
    const min = daily && !empty ? Math.min(...points) : interval && !empty ? Math.min(...candles.map(c => c.low)) : 0;
    const max = empty ? 1 : daily ? Math.max(...points) : interval ? Math.max(...candles.map(c => c.high)) : Math.max(...levels.map(r => r.quantity));
    const pad = interval ? (max-min || max) * 0.07 : 0;
    const low = Math.max(0,min-pad), high = max+pad;
    const base = interval > 0 ? bottom - 43 : bottom;
    const y = value => base - (value-low)/(high-low) * (base-top);
    const columns = w < 400 ? 3 : 5;
    const grid = color("--line");
    if (empty) ctx.globalAlpha = .5;
    for (let i=0; i<=4; i++) {
      const value = low + (high-low) * i/4;
      line(left,y(value),right,y(value),grid);
      if (!empty) label(interval ? rate(value) : fmt(value),right+7,y(value)+4,"left",muted,w-right-9);
    }
    for (let i=0; i<=columns; i++) {
      const x = left + i * span / columns;
      line(x,top,x,bottom,grid);
    }
    dots = [];
    let readout = "";
    if (empty) {
      ctx.globalAlpha = 1;
      readout = daily ? "No recorded requests" :
        interval ? "No fills in this interval" : "Waiting for requests";
      info.textContent = daily ? days+" UTC days · Best requested prices" :
        interval ? "Price in BTC / QBQ" : "Cumulative depth in QBQ";
      const cx = w/2, cy = h/2-26;
      const halo = ctx.createRadialGradient(cx,cy,0,cx,cy,105);
      halo.addColorStop(0,color("--accent-soft"));
      halo.addColorStop(1,"transparent");
      ctx.fillStyle = halo;
      ctx.fillRect(0,0,w,h);
      ctx.fillStyle = color("--bg-card");
      ctx.beginPath(); ctx.arc(cx,cy,25,0,Math.PI*2);
      ctx.fill();
      ctx.strokeStyle=color("--accent-line"); ctx.stroke();
      ctx.lineWidth=2;
      for (const dir of [-1,1]) {
        const tx=cx+10*dir, ty=cy-5*dir;
        line(cx-10*dir,ty,tx,ty,red);
        line(tx,ty,tx-5*dir,ty-5*dir,red);
      }
      ctx.lineWidth=1;
      ctx.textAlign="center";
      ctx.fillStyle=fg;
      ctx.font="600 16px Inter, sans-serif";
      ctx.fillText(readout,cx,cy+54,w-12);
      ctx.fillStyle=muted;
      ctx.font="12px Inter, sans-serif";
      ctx.fillText(daily ? "Daily observations appear as the relay records them." :
        interval ? "Only reported settlements make a candle." : "Buy and sell levels will appear here.",cx,cy+75,w-12);
    } else if (daily) {
      const last = Math.floor(asOf / DAY)*DAY, first = last-(days-1)*DAY;
      const x = day => left+(day-first)/(last-first)*span;
      const latest = seen.at(-1);
      for (const [key,ink] of [["bid",green],["ask",red]]) {
        let previous = null;
        ctx.lineWidth = 2;
        for (const r of seen) {
          if (r[key] === null) continue;
          const px=x(r.day), py=y(r[key]);
          if (previous && r.day-previous.day===DAY) line(x(previous.day),y(previous[key]),px,py,ink);
          ctx.fillStyle=ink;
          ctx.beginPath(); ctx.arc(px,py,r===latest?4:2.6,0,2*Math.PI); ctx.fill();
          if(r===latest){
            ctx.globalAlpha=.15;
            ctx.beginPath(); ctx.arc(px,py,8,0,2*Math.PI); ctx.fill();
            ctx.globalAlpha=1;
          }
          previous=r;
        }
      }
      ctx.lineWidth=1;
      for(const r of seen){
        dots.push({x:x(r.day),y:y(r.ask??r.bid),label:clock(r.at)+" UTC · Bid "+shown(r.bid)+" · Ask "+shown(r.ask)});
      }
      for(const offset of [0, Math.floor((days-1)/2), days-1]){
        const day=first+offset*DAY;
        label(clock(day).slice(0,5),x(day),h-9,offset===0?"left":offset===days-1?"right":"center");
      }
      const bid="Bid "+shown(latest.bid), ask="Ask "+shown(latest.ask);
      info.replaceChildren(element("span","qx-bid",bid),element("span","qx-ask",ask));
      readout=dots.at(-1).label;

    } else if (!interval) {
      const lo = Math.min(...rates), hi = Math.max(...rates);
      const margin = (hi-lo || hi) * 0.12;
      const start = Math.max(0, lo-margin), end = hi+margin;
      const x = rate => left + (rate-start)/(end-start)*span;
      for (const group of [bids,asks]) {
        if (!group.length) continue;
        const ink = group === bids ? green : red;
        const path = new Path2D();
        let prev = bottom;
        path.moveTo(x(group[0].rate), prev);
        for (const r of group) {
          const px = x(r.rate), py = y(r.quantity);
          path.lineTo(px, prev); path.lineTo(px,py);
          prev = py;
          dots.push({x:px,y:py,label:(r.side === "buy" ? "Buy" : "Sell")+" · "+shown(r.rate)+" / QBQ · "+fmt(r.quantity)+" QBQ cumulative"});
        }
        const edge = group === bids ? left : right;
        path.lineTo(edge,prev);
        ctx.strokeStyle = ink; ctx.lineWidth = 2; ctx.stroke(path); ctx.lineWidth = 1;
        path.lineTo(edge,bottom); path.closePath();
        const gradient = ctx.createLinearGradient(0,top,0,bottom);
        gradient.addColorStop(0,ink); gradient.addColorStop(1,"transparent");
        ctx.fillStyle = gradient; ctx.globalAlpha = .24; ctx.fill(path); ctx.globalAlpha = 1;
        for (const r of group) {
          ctx.fillStyle = ink;
          ctx.beginPath();ctx.arc(x(r.rate),y(r.quantity),3,0,2*Math.PI);ctx.fill();
        }
      }
      for (let i=0; i<=2; i++) label(rate(start+(end-start)*i/2),left+span*i/2,h-9,["left","center","right"][i],muted,span/3-2);
      dots.sort((a,b)=>a.x-b.x);
      readout = "Buy "+fmt(bids.at(-1)?.quantity || 0)+" QBQ · Sell "+fmt(asks.at(-1)?.quantity || 0)+" QBQ";
      info.replaceChildren(element("span","qx-bid","Buy "+fmt(bids.at(-1)?.quantity || 0)+" QBQ"),
        element("span","qx-ask","Sell "+fmt(asks.at(-1)?.quantity || 0)+" QBQ"));
    } else {
      const first = Math.floor(asOf/interval)*interval - interval*47;
      const unitWidth = span/48, body = Math.max(1,unitWidth*.67);
      const volume = Math.max(...candles.map(c=>Number(c.volume)));
      for (const c of candles) {
        const x = left + ((c.at-first)/interval+.5)*unitWidth;
        const ink = c.close === c.open ? muted : c.close > c.open ? green : red;
        line(x,y(c.high),x,y(c.low),ink);
        ctx.fillStyle = ink;
        ctx.fillRect(x-body/2,y(Math.max(c.open,c.close)),body,Math.max(1,Math.abs(y(c.open)-y(c.close))));
        ctx.globalAlpha = .54;
        ctx.fillRect(x-body/2,bottom,body,-Math.max(1,Number(c.volume)/volume*32));
        ctx.globalAlpha = 1;
        dots.push({x,y:y(c.close),label:clock(c.at)+" UTC · O "+rate(c.open)+" H "+rate(c.high)+" L "+rate(c.low)+" C "+rate(c.close)+" BTC · "+fmt(Number(c.volume)/unit)+" QBQ"});
      }
      for (let i=0; i<=2; i++) {
        const at = first+interval*24*i;
        const stamp = interval >= 3600 ? clock(at) : clock(at).slice(-5);
        label(stamp,left+span*i/2,h-9,["left","center","right"][i],muted,span/3-2);
      }
      readout = dots.at(-1).label;
      info.textContent = readout;
    }
    if (dots[active]) {
      const d = dots[active];
      ctx.setLineDash([3,4]);
      line(d.x,top,d.x,bottom,muted); line(left,d.y,right,d.y,muted);
      ctx.setLineDash([]);
      info.textContent = d.label;
    }
    caption.textContent = daily ? seen.length+" of "+days+" days · Unfunded · "+currencyName+" / QBQ · UTC" :
      interval ? "Reported fills · BTC / QBQ · Volume in QBQ · UTC" :
      "Signed requests · "+currencyName+" / QBQ · Unfunded";
    canvas.setAttribute("aria-label", caption.textContent + ". " + (dots[active]?.label || readout));
  }

  function select(i) {
    if (active !== i) {active = i; paint();}
  }
  canvas.addEventListener("pointermove", e => {
    if (!dots.length) return;
    let closest=0;
    for(let i=1;i<dots.length;i++) if(Math.abs(dots[i].x-e.offsetX)<Math.abs(dots[closest].x-e.offsetX)) closest=i;
    select(closest);
  });
  for (const event of ["pointerleave","blur"]) canvas.addEventListener(event,()=>select(-1));
  canvas.addEventListener("keydown", e => {
    if (!dots.length || !["ArrowLeft","ArrowRight"].includes(e.key)) return;
    e.preventDefault();
    const n=e.key==="ArrowRight"?1:-1;
    select(active<0?(n===1?0:dots.length-1):Math.min(dots.length-1,Math.max(0,active+n)));
  });
  const resize = new ResizeObserver(paint);
  resize.observe(canvas);
  const theme = new MutationObserver(paint);
  theme.observe(document.documentElement,{attributes:true,attributeFilter:["data-theme","class"]});
  return {
    root,
    update(rows, trades, time, history = [], fxCents = null) {
      samples=history;
      // Callers pass the current validated quote and clear it at expiry.
      spotCents = Number.isSafeInteger(fxCents) && fxCents > 0 && fxCents < 100000000000 ? fxCents : null;
      for (const b of tabs.querySelectorAll("[data-candle]")) b.hidden=!trades.length;
      if (!trades.length && interval>0) {
        interval=0;
        for(const b of tabs.children) if(b!==currency)b.setAttribute("aria-pressed",String(b===tabs.firstElementChild));
      }
      const share=requestBalance(rows);
      demand.hidden=share===null;
      if(share!==null){
        weight.value=share;
        buy.textContent="Buy "+(share/10).toFixed(1)+"%";
        sell.textContent="Sell "+((1000-share)/10).toFixed(1)+"%";
        demand.title="Share of open requests by QBQ amount · Unfunded";
      }
      bids = requestDepth(rows,"buy");
      asks = requestDepth(rows,"sell");
      fills = trades;
      asOf = time;
      active = -1;
      paint();
    },
    dispose() { resize.disconnect(); theme.disconnect(); }
  };
}
