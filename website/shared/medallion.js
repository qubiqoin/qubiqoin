/* QCoin's front face, cylinder wall and orbital tracks use the same projection.
   The static vector is the fallback for reduced motion and low power mode. */
const art = document.querySelector(".qcoin-art");
if (art) animate(art);

function animate(root) {
  const $ = selector => root.querySelector(selector);
  const scene = $(".qc-scene"), control = $(".qc-motion");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const pointer = matchMedia("(hover: hover) and (pointer: fine)");
  const body = $(".qc-body"), projection = $(".qc-projection"), edge = $(".qc-side");
  const grooves = edge.lastElementChild.getAttribute("d").split("v21");
  const symbol = $(".qc-symbol"), glint = $(".qc-glint"), dial = $(".qc-dial");
  const plane = $(".qc-plane"), front = $(".qc-front"), dots = $(".qc-stars"), lines = $(".qc-filaments");
  const behind = $(".qc-behind"), ahead = $(".qc-ahead");
  const svg = (tag, attrs) => {
    const el = document.createElementNS(scene.namespaceURI, tag);
    for (const [key, value] of Object.entries(attrs)) el.setAttribute(key, value);
    return el;
  };
  const tracks = [[326,101,7.8,0.6],[345,131,11,3.7],[296,204,15,2.2]].map(([rx, ry, period, phase]) => {
    const g = svg("g", {});
    const tail = svg("path", {stroke:"#ff5772","stroke-width":1.7,fill:"none","stroke-linecap":"round"});
    g.append(tail, svg("circle", {r:14,fill:"url(#qc-flare)"}),svg("circle", {r:3.1,fill:"#fff"}));
    return {rx,ry,period,phase,g,tail};
  });
  let visible = false, playing = true, frame = 0, previous = 0, t = 0;
  let goalX = 0, goalY = 0, x = 0, y = 0;
  const move = (el, transform) => el.setAttribute("transform", transform);
  function paint(dt) {
    const k = 1 - Math.exp(-dt * 5);
    x += (goalX - x) * k;
    y += (goalY - y) * k;
    const tilt = .54 + .21*Math.sin(t*.98) + .105*y;
    const roll = 16*Math.sin(.69*t) - 14*x;
    // A cylinder of radius 173 and thickness 39 viewed orthographically.
    // Stretch only the grooves, so the far face retains the correct radius.
    const depth = 39 * Math.tan(tilt);
    move(body, 'translate('+(x*10)+' '+(9*Math.sin(1.26*t)+y*7)+') rotate('+roll+')');
    move(projection, 'scale(1 '+Math.cos(tilt)+')');
    edge.firstElementChild.setAttribute("cy",depth);
    edge.lastElementChild.setAttribute("d",grooves.join("v"+depth.toFixed(2)));
    move(symbol, 'rotate('+(11-roll*.62+4*Math.sin(.88*t))+') scale(3.3) translate(-32 -32)');
    move(dial,'rotate('+(t*3)+')');
    move(glint,'rotate(20) translate('+(-315+630*Math.min((t%6.4)/2.25,1))+ ' 0)');
    const spin = 8*Math.sin(t*.56)+x*4;
    move(plane,'rotate('+spin+')');
    move(front,'rotate('+spin+')');
    move(dots,'translate('+(-x*14)+' '+(-y*10)+')');
    move(lines,'translate(0 '+(14*Math.sin(t*.8)-y*6)+')');
    for (const {rx,ry,period,phase,g,tail} of tracks) {
      const a = phase - t*2*Math.PI/period;
      const sin = Math.sin(a), cos = Math.cos(a);
      const parent = sin < 0 ? behind : ahead;
      if (g.parentNode !== parent) parent.append(g);
      move(g,'rotate('+spin+') translate('+(rx*cos)+' '+(ry*sin)+')');
      const end = a+.18;
      tail.setAttribute("d",'M0 0 A'+rx+' '+ry+' 0 0 1 '+(rx*(Math.cos(end)-cos))+' '+(ry*(Math.sin(end)-sin)));
      g.setAttribute("opacity",.77+.22*sin);
    }
  }
  function tick(now) {
    const elapsed = previous ? (now-previous)/1000 : 0;
    if (!previous || elapsed >= .025) {
      const dt = Math.min(.075,elapsed);
      previous=now;
      t+=dt;
      paint(dt);
    }
    frame=requestAnimationFrame(tick);
  }
  function sync() {
    cancelAnimationFrame(frame);
    previous=0;
    const enabled = !still.matches && document.documentElement.dataset.fx !== "low";
    control.hidden = !enabled;
    const run = enabled && playing && !document.hidden && visible;
    root.classList.toggle("qc-running", run);
    root.classList.toggle("qc-paused", !playing);
    const label = playing ? "Pause coin animation" : "Play coin animation";
    control.title=label;
    control.setAttribute("aria-label",label);
    if (run) frame=requestAnimationFrame(tick);
  }
  control.addEventListener("click",()=>{playing=!playing; sync();});
  const area=root.closest(".hero-top");
  area.addEventListener("pointermove", e=>{
    if (!pointer.matches || !playing || control.hidden) return;
    const r=scene.getBoundingClientRect();
    goalX=Math.max(-1,Math.min(1,(e.clientX-r.left)*2/r.width-1));
    goalY=Math.max(-1,Math.min(1,(e.clientY-r.top)*2/r.height-1));
  },{passive:true});
  area.addEventListener("pointerleave",()=>{goalX=goalY=0;});
  still.addEventListener("change",sync);
  document.addEventListener("visibilitychange",sync);
  if ("IntersectionObserver" in window) {
    new IntersectionObserver(([entry])=>{ visible=entry.isIntersecting; sync(); }).observe(root);
  } else visible=true;
  sync();
}
