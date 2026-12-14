import test from "node:test";
import assert from "node:assert/strict";
import { suggest } from "../../../integrations/chrome/market.mjs";

const clock=1800000000;
const row=(i,q,b,side="sell")=>({id:String(i),maker:"other"+i,taker:null,state:"open",side,
  created:clock-i,expires:clock+60,qbq_qubits:q*100000,btc_sats:b*2000});

test("Quick Swap excludes own, expired, matched and wrong-side requests",()=>{
  const a=row(1,10,7),b=row(2,8,4),large=row(3,22,5);
  const result=suggest([a,b,large,{...a,maker:"me"}, {...b,state:"matched"}, {...b,expires:clock},
    row(8,18,1,"buy")],"me","buy","QBQ",1800000,clock);
  assert.deepEqual(result.items,[b,a]);
  assert.equal(result.total,1800000);
  assert.equal(result.other,22000);
  assert.equal(result.available,4000000);
  assert.equal(result.closest,large);
  assert.equal(result.exact,true);
  assert.equal(suggest([a,b,large],null,"sell","QBQ",null,clock).available,0);
  for (const amount of [0,-1,0.1,Infinity,NaN,Number.MAX_SAFE_INTEGER])
    assert.throws(()=>suggest([a,b],null,"buy","BTC",amount,clock));
});

test("Integer planner agrees with exhaustive selection across both sides and currencies",()=>{
  let seed=125;
  const random=n=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return 1+seed%n;};
  for(const side of ["buy","sell"])for(const unit of ["QBQ","BTC"])for(let k=0;k<300;k++){
    const book=Array.from({length:9},(_,i)=>row(i,random(12),random(12),side==="sell"?"buy":"sell"));
    const q=unit==="QBQ"?"qbq_qubits":"btc_sats",p=q==="btc_sats"?"qbq_qubits":"btc_sats";
    const target=random(37)*(unit==="QBQ"?100000:2000);
    const factor=(unit==="BTC")===(side==="buy")?-1:1;
    const possible=[];
    function add(start,count,total,other){
      if(total>target)return;
      possible.push({single:total===target&&count===1?1:0,total,other,count});
      if(count<3)for(let i=start;i<book.length;i++)add(i+1,count+1,total+book[i][q],other+book[i][p]);
    }
    add(0,0,0,0);
    const best=possible.sort((a,b)=>b.single-a.single||b.total-a.total||factor*(a.other-b.other)||a.count-b.count)[0];
    const result=suggest(book,"me",side,unit,target,clock);
    assert.deepEqual([result.total,result.other,result.items.length],[best.total,best.other,best.count]);
    assert.equal(new Set(result.items).size,result.items.length);
    assert.equal(result.exact,best.total===target);
  }
});
