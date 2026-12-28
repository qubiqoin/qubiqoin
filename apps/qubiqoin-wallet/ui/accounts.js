import { bitcoinAccount } from "/ui/bitcoin.mjs";
import { fundingPanel } from "/ui/funding.mjs";

const sats = n => (n/100000000).toFixed(8);

export function buildAccounts(c) {
  const {h,api,button,icon,notice,field,hashbox,openModal,state,paired}=c;
  const bitcoin=(op,data={})=>api("/api/bitcoin/"+op,data);
  const view=(id,...kids)=>({id,root:h("section",{id:"view-"+id,class:"view",hidden:true},kids),update:()=>{}});
  const text=s=>h("p",{class:"muted",text:s});
  const input=(placeholder,attrs={})=>h("input",{type:"text",autocomplete:"off",spellcheck:"false",placeholder,...attrs});
  const action=(label,on,ic,primary=true)=>button(label,{icon:ic,on,kind:primary?"btn-primary":""});
  const metric=(label,value,desc)=>h("div",{class:"account-metric"},h("small",null,label),h("strong",null,value),h("small",null,desc));
  let owner=null,balance=null,external=false,account=null,network=null,generation=0;
  const coreMode=()=>external||!!state()?.app.devnet||paired;
  const btcPanel=h("div",{class:"stack"}),btcView=view("bitcoin",btcPanel);
  const recovery=view("recovery");
  function psbt(r){
    openModal({title:"Unsigned Bitcoin payment",body:[text(sats(r.sats)+" BTC · fee "+r.fee+" sat"),hashbox(r.address,"Address"),text("Verify outputs and fees independently, then sign and broadcast in Bitcoin Core. This unsigned file can reveal account information."),hashbox(r.psbt,"Copy PSBT")],actions:[button("Done",{on:c.closeModal})]});
  }
  function showBitcoinReview(plan,wallet){
    const source=account;
    const pass=input("Wallet password",{type:"password",maxlength:1024});
    let submitted=false;
    const request={wallet,review:plan.review};
    openModal({title:"Review Bitcoin payment",body:[
      notice("warn","Bitcoin mainnet","Check the full address and total. You have two minutes to confirm. Bitcoin payments are irreversible."),
      field("Recipient",hashbox(plan.address,"Copy")),
      metric("Send",sats(plan.sats)+" BTC",plan.inputs+" input(s) · "+plan.rate+" sat/vB requested"),
      metric("Network fee",sats(plan.fee)+" BTC",sats(plan.change)+" BTC returns to your account"),
      metric("Total",sats(plan.sats+plan.fee)+" BTC","Exact debit including the fee"),
      field("Wallet password",pass)
    ],actions:[button("Cancel",{on:c.closeModal}),action("Sign and send Bitcoin",async()=>{
      if(!pass.value)throw new Error("Enter your wallet password.");
      if(submitted||!source.current())throw new Error("Review the payment again.");
      submitted=true;
      const job=bitcoin("account-send",{...request,confirmed:true,password:pass.value});
      pass.value="";
      openModal({title:"Sending Bitcoin",locked:true,body:[text("Checking the payment and broadcasting. Keep this window open."),hashbox(plan.txid,"Copy ID")]});
      let result;
      try{result=await job;}
      catch(e){
        if(e.status===400){if(source.current())c.closeModal();throw e;}
      }
      if(!source.current())return;
      source.afterSend();
      const accepted=result?.accepted===true&&result.txid===plan.txid;
      if(accepted)c.tone("sent");
      openModal({title:accepted?"Broadcast accepted":"Broadcast unconfirmed",body:[
        notice(accepted?"ok":"warn",accepted?"Waiting for confirmations":"Check this transaction before sending again",
          accepted?"The provider accepted your signed transaction. Check the balance for change after confirmation.":"The network may have received your payment. Save this ID and verify its status independently before retrying."),
        hashbox(plan.txid,"Copy ID")
      ],actions:[button("Done",{on:c.closeModal})]});
    },"send")],onClose:()=>{
      pass.value="";
      if(!submitted)bitcoin("account-discard",request).catch(()=>{});
    }});
  }
  function announceBitcoin(){
    if(!owner||paired||network!=="mainnet")return;
    const sats=balance&&!balance.stale?balance.sats:null;
    window.dispatchEvent(new CustomEvent("wallet-bitcoin-balance",{
      detail:{wallet:owner,sats,usd:null}
    }));
  }
  function renderBitcoin(){
    account?.dispose();
    account=bitcoinAccount(c,btcPanel,{
      core:coreMode(),wallet:owner,network,
      onBalance(result){balance=result;announceBitcoin();},
      toggle(){external=!external;balance=null;announceBitcoin();renderBitcoin();account.tick();},
      showBitcoinReview,psbt
    });
  }

  let next=0, updateRecovery=()=>{};
  btcView.shown=()=>account?.tick();
  recovery.shown=()=>updateRecovery();
  function track(wallet,seq) {
    const alive=()=>seq===generation&&state()?.active===wallet&&state()?.unlocked;
    const warning=h("div");
    const panel=fundingPanel(c,wallet,alive,refresh);
    recovery.root.append(warning,panel.root);
    let request=0;
    async function refresh(){
      if(!alive())return;
      const current=++request;
      next=Date.now()+15000;
      try {
        const status=await api("/api/recovery",{op:"status",wallet});
        if(!alive()||request!==current)return;
        panel.update(status.jobs);
        warning.replaceChildren();
        if(status.unreadable)warning.append(notice("warn","Some returns could not be read","Keep your backups and use Find my returns."));
      } catch {
        if(alive()&&request===current)warning.replaceChildren(notice("warn","Return status unavailable","Check your wallet and connection. Trying again shortly."));
      }
    }
    updateRecovery=refresh;
    if(!recovery.root.hidden)refresh();
  }
  function tick(){
    if(owner&&!document.hidden){
      account?.tick();
      if(!recovery.root.hidden&&Date.now()>next)updateRecovery();
    }
  }
  c.onState(s=>{
    if(!s.unlocked||s.active!==owner||network!==s.app.network){
      ++generation;
      account?.dispose();account=null;network=s.app.network;
      owner=s.unlocked?s.active:null;balance=null;external=false;
      btcPanel.replaceChildren();recovery.root.replaceChildren();updateRecovery=()=>{};
      if(owner){
        renderBitcoin();
        if(network==="mainnet"&&!paired)track(owner,generation);
      }
    }
    tick();
  });
  document.addEventListener("visibilitychange",tick);
  return {bitcoin:btcView,recovery};
}
