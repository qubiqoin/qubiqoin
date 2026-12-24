package org.qubiqoin.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.activity.compose.BackHandler
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import org.json.JSONObject

@Composable private fun Badge(number:Int, selected:Boolean) {
    Box(Modifier.size(39.dp).clip(RoundedCornerShape(13.dp))
        .background(if(selected) SignalButton else Accent.copy(alpha=.09f)),contentAlignment=Alignment.Center) {
        Text(number.toString().padStart(2,'0'),fontSize=14.sp,fontWeight=display,
            color=if(selected)Color.White else Accent)
    }
}

@Composable fun WalletStrip(a:MainActivity) {
    val number=a.profileList.indexOfFirst{it.id==a.profile.id}+1
    Row(Modifier.fillMaxWidth().clip(round).background(MaterialTheme.colorScheme.surface)
        .border(1.dp,Border,round).clickable(enabled=a.busy.isEmpty(),role=Role.Button) { a.open("Wallets") }
        .padding(horizontal=13.dp,vertical=11.dp),horizontalArrangement=Arrangement.spacedBy(11.dp),
        verticalAlignment=Alignment.CenterVertically) {
        Badge(number.coerceAtLeast(1),true)
        Column(Modifier.weight(1f)) {
            Text(if(a.ready)"ACTIVE WALLET" else "SELECTED WALLET",color=Muted,
                fontSize=10.sp,fontWeight=display,letterSpacing=1.sp)
            Text(a.walletName,fontWeight=display,fontSize=16.sp,maxLines=1,overflow=TextOverflow.Ellipsis,color=On)
        }
        Text("Switch  ›",color=Accent,fontSize=14.sp,fontWeight=display)
    }
}

@Composable fun Wallets(a:MainActivity) {
    var name by remember {mutableStateOf("")}
    var editing by remember {mutableStateOf(false)}
    val wallets=a.profileList
    Title("Wallets")
    Hint("Each wallet has its own balance, recovery phrase and biometric settings. Only the selected wallet syncs.")
    Panel {
        for((i,w) in wallets.withIndex()){
            val selected=w.id==a.profile.id
            val unlocked=w.id in a.unlockedIds
            if(i!=0)HorizontalDivider(color=Border)
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp))
                .clickable(enabled=a.busy.isEmpty(),role=Role.Button){a.switchWallet(w)}
                .padding(vertical=4.dp),horizontalArrangement=Arrangement.spacedBy(12.dp),
                verticalAlignment=Alignment.CenterVertically) {
                Badge(i+1,selected)
                Column(Modifier.weight(1f)){
                    Text(w.name,color=On,fontSize=16.sp,fontWeight=display)
                    Text(when{
                        w.missing->"File unavailable"
                        selected && a.ready->a.network.replaceFirstChar{it.uppercase()}+" · Unlocked"
                        unlocked->"Unlocked"
                        else->"Locked"
                    },color=if(w.missing)MaterialTheme.colorScheme.tertiary else Muted,fontSize=13.sp)
                }
                if(selected)Tag("ACTIVE") else Text("›",color=Accent,fontSize=26.sp)
            }
        }
    }
    Panel{
        if(!editing){
            Head("Add a wallet")
            Hint("Give it a name for this phone. Then create a wallet or restore a backup.")
        }else Head("Rename "+a.walletName)
        Entry("Wallet name",name){name=it}
        Action(if(editing)"Save name" else "Add wallet",enabled=name.isNotBlank()){
            if(editing){
                a.renameWallet(name)
                if(a.walletName==name.trim()){editing=false;name=""}
            } else a.addWallet(name)
        }
        if(a.ready)TextButton(onClick={
            editing=!editing;name=if(editing)a.walletName else ""
        }){Text(if(editing)"Cancel" else "Rename current wallet")}
    }
    if(a.ready)Panel{
        SwitchLine("Keep wallets unlocked",a.keepOpen){a.setKeepWallets(it)}
        Hint("Switch between up to four unlocked wallets while the app stays open. Each payment still needs approval. Locking or leaving the app locks all wallets.")
        if(a.keepOpen && a.unlockedIds.size>1)Action("Lock all wallets",false){a.lock()}
    } else if(a.unlockedIds.isNotEmpty()) Action("Lock all wallets",false){a.lock()}
}

private fun JSONObject.canReceive()=!optBoolean("change") && !optBoolean("invoice")
private fun JSONObject.hasFunds()=optString("available").toBigDecimalOrNull()?.signum()==1
private fun JSONObject.addressName():String {
    val type=when{
        optBoolean("change")->"Change"
        optBoolean("invoice")->"Invoice"
        else->"Receiving"
    }
    return "$type #"+(optInt("index")+1)
}
private fun String.previewAddress()=take(11)+"…"+takeLast(8)

@Composable fun Addresses(a:MainActivity, scroll:ScrollState) {
    val rows=remember(a.wallet){a.wallet.optJSONArray("addresses").objects()}
    val receive=a.receiving()
    var query by remember{mutableStateOf("")}
    var filter by remember{mutableStateOf("All")}
    var limit by remember{mutableIntStateOf(12)}
    var picked by remember{mutableStateOf("")}
    val matches=remember(rows,query,filter,receive,a.labelRevision){
        rows.filter { row ->
            val address=row.getString("address")
            val relevant=when(filter){
                "Funded"->row.hasFunds()
                "Receive"->row.canReceive()
                "Change"->row.optBoolean("change")
                "Invoices"->row.optBoolean("invoice")
                else->true
            }
            val term=query.trim()
            relevant && (address.contains(term,true) || row.addressName().contains(term,true) ||
                a.addressLabel(address).contains(term,true))
        }.sortedWith(compareByDescending<JSONObject>{it.getString("address")==receive}
            .thenByDescending{it.hasFunds()}.thenByDescending{it.optInt("index")})
    }
    LaunchedEffect(picked){scroll.scrollTo(0)}
    BackHandler(enabled=picked.isNotBlank() && a.busy.isEmpty()){picked=""}
    val item=rows.firstOrNull{it.optString("address")==picked}
    if(item!=null){
        AddressDetails(a,item){picked=""}
        return
    }
    Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
        Column(Modifier.weight(1f)){
            Text(a.walletName,color=On,fontWeight=display,fontSize=17.sp)
            Hint(rows.size.toString()+" addresses · "+rows.count{it.hasFunds()}+" funded")
        }
        Action("New address",false){
            a.engine("newAddress"){picked=a.receiving();filter="All";query=""}
        }
    }
    Entry("Find by address or label",query){query=it;limit=12}
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement=Arrangement.spacedBy(7.dp)){
        for(tab in listOf("All","Funded","Receive","Change","Invoices")){
            FilterChip(selected=tab==filter,onClick={filter=tab;limit=12},label={Text(tab)})
        }
    }
    if(matches.isEmpty())Hint("No matching addresses in this wallet.")
    else Panel {
        for((i,row) in matches.take(limit).withIndex()){
            if(i>0)HorizontalDivider(color=Border)
            val address=row.getString("address")
            val selected=address==receive
            val label=a.addressLabel(address)
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp))
                .clickable(enabled=a.busy.isEmpty(),role=Role.Button){picked=address}
                .padding(vertical=5.dp),verticalAlignment=Alignment.CenterVertically) {
                Column(Modifier.weight(1f),verticalArrangement=Arrangement.spacedBy(4.dp)){
                    Text(label.ifBlank{row.addressName()},color=On,fontWeight=display,fontSize=17.sp)
                    if(label.isNotBlank() || selected)Text(
                        listOfNotNull(row.addressName().takeIf{label.isNotBlank()},"Default for receiving".takeIf{selected}).joinToString(" · "),
                        color=if(selected)Accent else Muted,fontSize=13.sp)
                    Address(address.previewAddress())
                    Text(if(a.wallet.optLong("height",-1)<0)"Waiting for sync" else row.optString("available")+" QBQ available",
                        fontSize=14.sp,color=if(row.hasFunds())Accent else Muted,fontWeight=display)
                }
                Text("›",color=Accent,fontSize=24.sp)
            }
        }
    }
    if(matches.size>limit)Action("Show more addresses",false){limit+=12}
    Hint("Select an address to inspect its balance, add a label or pay from it. Change is the amount returned to this wallet after a payment.")
}

@Composable private fun AddressDetails(a:MainActivity,row:JSONObject,back:()->Unit) {
    val address=row.getString("address")
    var label by remember(address){mutableStateOf(a.addressLabel(address))}
    TextButton(onClick=back){Text("‹  All addresses")}
    Panel{
        Tag(a.network.uppercase()+"   /   "+row.addressName().uppercase())
        Head(a.walletName)
        Address(address)
        Action("Copy address",false){a.copyPublic(address)}
        HorizontalDivider(color=Border)
        Hint("Available to spend")
        Head(if(a.wallet.optLong("height",-1)<0)"Waiting for sync" else row.optString("available")+" QBQ")
        if(row.optString("pending").toBigDecimalOrNull()?.signum()==1) {
            Hint(row.optString("pending")+" QBQ pending change · "+row.optString("spendableChange")+" QBQ already available")
        }
        if(row.hasFunds())Action("Pay from here"){a.sourceAddress=address;a.open("Send")}
        if(row.canReceive())Action(if(address==a.receiving())"Show receiving QR" else "Use for receiving",false){
            a.useReceiving(address);a.open("Receive")
        }
        else Hint(if(row.optBoolean("invoice"))"Reserved for an invoice. Use a fresh address for new requests."
            else "This address holds change from a payment. Use a receiving address for new deposits.")
    }
    Panel{
        Head("Local label")
        Entry("Address label",label){label=it}
        Hint("Saved only on this phone. Leave blank to remove it.")
        Action("Save label",enabled=label.trim()!=a.addressLabel(address)){a.saveLabel(address,label)}
    }
}
