/* Rolling market observations. The two charts never share a scale or a price. */
import { get, config, fmtQBQ } from "./api.js";
import { readFx, dollarEstimate } from "./market-quote.js";

const DAY=86400, $=id=>document.getElementById("mw-"+id);
const now=()=>Math.floor(Date.now()/1000);
const day=t=>t-t%DAY;
const usd=new Intl.NumberFormat("en-US",{style:"currency",currency:"USD"});
const date=new Intl.DateTimeFormat("en-GB",{month:"short",day:"numeric",timeZone:"UTC"});
const stamp=t=>date.format(t*1000);
const units=(v,min)=>Number.isSafeInteger(v)&&v>=min&&v<=2100000000000000;
const valid=r=>units(r?.qbq_qubits,100000)&&units(r?.btc_sats,2000);
const compare=(a,b)=>BigInt(a.btc_sats)*BigInt(b.qbq_qubits)-BigInt(b.btc_sats)*BigInt(a.qbq_qubits);
const cents=n=>Number.isSafeInteger(n)&&n>0&&n<100000000000?n/100:null;
const put=(key,text)=>{if($(key).textContent!==text)$(key).textContent=text;};
const root=globalThis.document?.getElementById("prices"), area=root?$("plot"):null;
let mode="btc", period=30, current=null, model=null, next=0, busy=false, chosen=false;
let cursor=null, lastDraw="", nextExpiry=0, series=null;

/* The two assets have the same number of decimal places. Round the rational
   price once, for display only. Order comparisons retain the original integers. */
export function bitcoinPerQBQ(terms) {
  if(!valid(terms))return "—";
  const q=BigInt(terms.qbq_qubits);
  const rounded=(BigInt(terms.btc_sats)*100000000n+q/2n)/q;
  return rounded ? fmtQBQ(rounded,{minDecimals:8})+" BTC" : "<0.00000001 BTC";
}
const dollars=(r,fx)=>dollarEstimate(fx,BigInt(r.btc_sats),BigInt(r.qbq_qubits));

export function readMarketWindow(data,t) {
  if(data?.network!=="mainnet" || data.version!==1 || data.pair!=="QBQ/BTC" ||
     data.settlement!==false || !Number.isSafeInteger(data.time) || data.time>t+15 ||
     data.time<t-90 || !Array.isArray(data.requests) || data.requests.length>1024) return null;
  const fx=readFx(data.fx,t);
  const start=day(t)-29*DAY;
  const rows=Array.from({length:30},(_,i)=>({day:start+i*DAY,btc:null,ask:null,bid:null,fx:null}));
  const index=new Map(rows.map(r=>[r.day,r]));
  for(const x of (Array.isArray(data.btc_usd_days)?data.btc_usd_days.slice(-29):[])) {
    if(x?.day<day(t) && index.has(x.day)) index.get(x.day).btc=cents(x.cents);
  }
  for(const x of (Array.isArray(data.history)?data.history.slice(-30):[])) {
    if(x?.day>=day(t) || !index.has(x?.day) || !Number.isSafeInteger(x.at) || day(x.at)!==x.day) continue;
    // Historical samples carry the observation-time quote (history.rs), which
    // expires 120 seconds after fx_at. A daily close is a different observation.
    const quoted=cents(x.fx_cents)!==null && Number.isSafeInteger(x.fx_at) &&
      x.fx_at>0 && x.fx_at<=x.at && x.at-x.fx_at<120;
    Object.assign(index.get(x.day),{
      ask:valid(x.ask)?x.ask:null, bid:valid(x.bid)?x.bid:null,
      fx:quoted?{cents:x.fx_cents}:null
    });
  }
  let ask=null,bid=null,expires=Math.min(day(t)+DAY,data.time+91,fx?fx.at+120:Infinity);
  for(const r of data.requests) {
    if(r?.state!=="open" || r.taker!==null || !valid(r) || !Number.isSafeInteger(r.expires) ||
       !Number.isSafeInteger(r.created) || r.expires<=t || r.created>data.time+90 ||
       r.expires-r.created>30*DAY || r.expires<=r.created)continue;
    expires=Math.min(expires,r.expires);
    if(r.side==="sell" && (!ask || compare(r,ask)<0n))ask=r;
    if(r.side==="buy" && (!bid || compare(r,bid)>0n))bid=r;
  }
  Object.assign(rows[29],{btc:fx?cents(fx.cents):null,ask,bid,fx});
  return {ask,bid,rows,fx,expires,time:data.time};
}

/* Keep a single unit across the selected window. A missing quote switches
   all visible requests to BTC. Missing days remain gaps in both charts. */
export function chartWindow(model,period,book) {
  const selected=model.rows.slice(-period);
  if(!book)return {unit:"USD",rows:selected.map(({day,btc})=>({day,btc}))};
  const observed=selected.filter(r=>r.ask||r.bid);
  const inUSD=observed.length>0 && observed.every(r=>r.fx);
  const rows=selected.map(row=>{
    const point={day:row.day,ask:null,bid:null};
    for(const side of ["ask","bid"]) {
      const terms=row[side];
      if(!terms)continue;
      // Floating point is for plotting only. Labels use exact integer arithmetic.
      point[side]=terms.btc_sats/terms.qbq_qubits*(inUSD?row.fx.cents/100:1);
      point[side+"Label"]=inUSD?dollars(terms,row.fx):bitcoinPerQBQ(terms);
    }
    return point;
  });
  return {unit:inUSD?"USD":"BTC",rows};
}

function update() {
  const t=now();
  model=readMarketWindow(current,t);
  nextExpiry=model?.expires??Infinity;
  put("status",model?"Live":"Offline");
  $("status").classList.toggle("online",!!model);
  for(const side of ["ask","bid"]) {
    const r=model?.[side], price=model?.fx;
    put(side,r?(price?dollars(r,price):bitcoinPerQBQ(r)):"—");
    put(side+"-btc",r?(price?bitcoinPerQBQ(r):"USD unavailable"):model?"No open requests":"Unavailable");
  }
  put("note",model?((model.fx?"USD estimates":"BTC amounts")+" per QBQ from unfunded requests. No verified trade price."):"Market data unavailable. Retrying automatically.");
  // Prefer the request chart once there are two days to compare.
  if(!chosen && model)mode=model.rows.filter(r=>r.ask || r.bid).length>=2?"book":"btc";
  draw();
}

function svg(tag,attrs,parent,text) {
  const el=document.createElementNS("http://www.w3.org/2000/svg",tag);
  for(const [name,v] of Object.entries(attrs))el.setAttribute(name,String(v));
  if(text)el.textContent=text;
  parent.append(el);
  return el;
}
function show(i) {
  if(!series)return;
  const j=i==null?period-1:Math.max(0,Math.min(period-1,i));
  cursor=i===null?null:j;
  const row=series.rows[j], today=j===period-1;
  const value=mode==="btc"?(row.btc?usd.format(row.btc):"No observation"):
    row.ask||row.bid?["ask","bid"].filter(k=>row[k]).map(k=>(k==="ask"?"Ask ":"Bid ")+row[k+"Label"]).join("  ·  "):"No request observed";
  const label=stamp(row.day)+(today?" · Today":"")+" UTC";
  put("value",value); put("at",label);
  area.setAttribute("aria-valuenow",String(j+1));
  area.setAttribute("aria-valuetext",label+", "+value);
  const marker=area.querySelector(".mw-cursor");
  if(marker){
    marker.setAttribute("transform","translate("+area.dataset.step*j+" 0)");
    marker.setAttribute("opacity",cursor===null?"0":"1");
  }
}
function draw() {
  for(const b of root.querySelectorAll("button"))b.setAttribute("aria-pressed",String(b.dataset.chart===mode || Number(b.dataset.days)===period));
  area.setAttribute("aria-valuemax",String(period));
  if(!model) {
    series=null; lastDraw=""; $("change").hidden=true; area.replaceChildren(); area.removeAttribute("aria-valuetext");
    area.setAttribute("aria-valuenow",String(period));
    put("at","Last "+period+" days · UTC"); put("value","—"); put("caption","Waiting for a fresh price feed");
    return;
  }
  const book=mode==="book";
  series=chartWindow(model,period,book);
  const {rows,unit}=series;
  const width=Math.max(200,area.clientWidth), H=105, left=6, right=width-6;
  const fields=book?["ask","bid"]:["btc"];
  const count=rows.filter(r=>fields.some(k=>r[k])).length;
  const first=rows[0].btc,last=rows[period-1].btc;
  $("change").hidden=book || !first || !last;
  if(!book && first && last) {
    const change=(last/first-1)*100;
    $("change").classList.toggle("rise",change>0);
    put("change",(change>0?"+":"")+change.toFixed(2)+"% · "+period+"D");
    $("change").title="First close to current BTC/USD in the selected window";
  }
  const scale=book?unit+" per QBQ":"USD per BTC";
  area.setAttribute("aria-label",scale+", daily observations in UTC");
  put("caption",book?(scale+" · Ask / bid · "+count+" of "+period+" days with requests"):(model.fx?"Bitcoin · Daily closes + live USD":"Bitcoin · Completed daily closes"));
  const key=JSON.stringify([width,mode,period,rows]);
  if(lastDraw===key){show(cursor);return}
  lastDraw=key;
  const step=(right-left)/(period-1), x=i=>left+i*step;
  area.dataset.step=String(step);
  const g=svg("svg",{viewBox:"0 0 "+width+" 144","aria-hidden":true},document.createDocumentFragment());
  const range=rows.flatMap(r=>fields.map(k=>r[k])).filter(n=>n!=null);
  const max=range.length?Math.max(...range):1, min=range.length?Math.min(...range):0;
  const y=n=>max===min?56:16+(H-25)*(max-n)/(max-min);
  for(let i=0;i<=3;i++)svg("path",{d:"M"+left+" "+(10+i*32)+"H"+right,class:"mw-grid"},g);
  const ticks=width<400?3:6;
  for(let n=0;n<ticks;n++){
    const i=Math.round(n*(period-1)/(ticks-1));
    svg("text",{x:x(i),y:135,"text-anchor":n===0?"start":n===ticks-1?"end":"middle"},g,stamp(rows[i].day));
  }
  const defs=svg("defs",{},g);
  for(const k of fields){
    const layer=svg("g",{class:"mw-"+k},g);
    const gradient=svg("linearGradient",{id:"mw-fill-"+k,x2:"0",y2:"1",class:"mw-"+k},defs);
    for(const [pos,alpha] of [[0,.32],[1,0]])svg("stop",{offset:pos,"stop-color":"currentColor","stop-opacity":alpha},gradient);
    let path="",first=0;
    rows.forEach((r,i)=>{
      if(r[k]===null)return;
      if(!path)first=i;
      path+=(path?" L":"M")+x(i)+" "+y(r[k]);
      if(rows[i+1]?.[k]!=null)return;
      if(first!==i){
        svg("path",{d:path+" V113 H"+x(first)+"Z",fill:"url(#mw-fill-"+k+")"},layer);
        svg("path",{d:path,class:"mw-stroke",pathLength:1},layer);
      }
      path="";
      const cx=x(i),cy=y(r[k]);
      if(i===period-1)svg("circle",{cx,cy,r:6,class:"mw-halo"},layer);
      svg("circle",{cx,cy,r:3.5,fill:"currentColor"},layer);
    });
  }
  if(!range.length)svg("text",{x:width/2,y:61,"text-anchor":"middle"},g,"No observations in this period");
  if(range.length>1 && max!==min && width>=312){
    for(const high of [true,false]){
      const price=high?max:min;
      const i=rows.findIndex(r=>fields.some(k=>r[k]===price));
      const anchor=i<(period-1)/2?"start":"end";
      const label=book?rows[i][fields.find(k=>rows[i][k]===price)+"Label"]:usd.format(price);
      const node=svg("text",{x:x(i),y:high?0:115,class:"mw-extreme","text-anchor":anchor},g,label);
      node.setAttribute("dy",high?"2":"0");
    }
  }
  const track=svg("g",{class:"mw-cursor",opacity:0},g);
  svg("path",{d:"M6 1V114"},track);
  svg("circle",{cx:6,cy:114,r:3},track);
  area.replaceChildren(g);
  show(cursor);
}
async function refresh(){
  if(document.hidden||busy)return;
  if(now()>=nextExpiry && model)update();
  if(now()<next)return;
  busy=true;
  try{
    const res=await get("/v1/market",{maxAge:0});
    current=res.state==="ok"?res.data:null;
  }catch{current=null}
  finally{busy=false;next=now()+30;update()}
}
if(root && config.launched) {
  for(const b of root.querySelectorAll("button"))b.addEventListener("click",()=>{
    if(b.dataset.chart){mode=b.dataset.chart;chosen=true}
    else period=Number(b.dataset.days);
    cursor=null;draw();
  });
  const inspect=e=>show(Math.round((e.clientX-area.getBoundingClientRect().left-6)/Number(area.dataset.step||1)));
  area.addEventListener("pointermove",inspect);
  area.addEventListener("pointerdown",inspect);
  area.addEventListener("pointerleave",()=>show(null));
  area.addEventListener("blur",()=>show(null));
  area.addEventListener("keydown",e=>{
    const i=cursor??period-1;
    const dest={ArrowLeft:i-1,ArrowRight:i+1,Home:0,End:period-1};
    if(!Object.hasOwn(dest,e.key))return;
    e.preventDefault(); show(dest[e.key]);
  });
  if("ResizeObserver" in window)new ResizeObserver(()=>draw()).observe(area);
  document.addEventListener("visibilitychange",()=>{next=0;refresh()});
  refresh();setInterval(refresh,1000);
}else if(root)root.hidden=true;
