package org.qubiqoin.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

private const val SOURCES_PER_PAGE=4

@Composable private fun SourceBalance(source:PaymentSource) {
    val available=source.available
    Text(if(available==null)"Balance unavailable" else coins(available)+" QBQ available",
        color=if((available?:0)>0)Accent else Muted,fontWeight=display,fontSize=15.sp)
    val pending=source.pending?:0
    val eligible=source.spendableChange?:0
    if(eligible>0)Hint("Includes "+coins(eligible)+" QBQ of pending change.")
    if(pending>eligible)Hint(coins(pending-eligible)+" QBQ of change awaits verification or confirmation.")
}

@Composable private fun SourceOption(source:PaymentSource, selected:String, busy:Boolean, choose:(String)->Unit) {
    val checked=source.address==selected
    val enabled=!busy && (source.address.isEmpty() || (source.available?:0)>0)
    val shape=RoundedCornerShape(14.dp)
    Row(Modifier.fillMaxWidth().clip(shape)
        .background(if(checked) Accent.copy(alpha=.09f) else MaterialTheme.colorScheme.surface)
        .selectable(selected=checked,enabled=enabled,role=Role.RadioButton,onClick={choose(source.address)})
        .padding(end=10.dp,top=10.dp,bottom=10.dp),verticalAlignment=Alignment.Top) {
        RadioButton(selected=checked,onClick=null,enabled=enabled,modifier=Modifier.padding(12.dp,4.dp))
        Column(Modifier.weight(1f),verticalArrangement=Arrangement.spacedBy(4.dp)) {
            Text(source.title,color=if(enabled)On else Muted,fontWeight=display,fontSize=15.sp)
            if(source.address.isEmpty())Hint("Choose inputs across this wallet.")
            else Address(source.address)
            SourceBalance(source)
        }
    }
}

/** Keep the selection inline, inside the secure wallet window. Pagination
 * bounds layout work even for wallets with many used invoice addresses. */
@Composable internal fun FundingAddress(a:MainActivity):Boolean {
    val wallet=a.wallet
    val rows=remember(wallet,a.sessionId){wallet.paymentSources(a::addressLabel)}
    val selected=a.sourceAddress
    val source=wallet.paymentSource(selected,rows)
    val auto=selected.isEmpty()
    val hasSync=wallet.optLong("height",-1)>=0
    val funded=hasSync && (source?.available?:0)>0
    var expanded by remember{mutableStateOf(false)}
    var query by remember{mutableStateOf("")}
    var page by remember{mutableIntStateOf(0)}
    fun choose(address:String){
        a.sourceAddress=address
        query=""
        page=0
        expanded=false
    }
    Panel {
        Tag("SEND FROM   /   "+a.network.uppercase())
        Head(a.walletName)
        if(auto) {
            Hint("Auto · The wallet can combine addresses to cover the payment and fee.")
        } else {
            source?.let{Text(it.title,color=On,fontWeight=display)}
            Address(selected)
        }
        if(hasSync && source!=null)SourceBalance(source)
        when {
            !hasSync -> Warn("Sync this wallet to check which funds are available.")
            source==null -> Warn("This address is unavailable in the active wallet. Choose another source.")
            source.available==null -> Warn("Sync to refresh this balance before paying.")
            source.available==0L && auto -> Warn("No funds are available to spend in this wallet.")
            source.available==0L -> Warn("This address has no spendable funds. Choose another source or wait for confirmation.")
            !auto -> Hint("Only this address will fund every recipient and the network fee.")
        }
        if(!funded && (auto || !hasSync || source?.available==null))
            Action("Refresh balance",false){a.engine("sync")}
        Action(if(expanded)"Close selector" else if(auto)"Choose address" else "Change source",false){
            expanded=!expanded
            query=""
            page=0
        }
        if(expanded) {
            HorizontalDivider(color=Border)
            if(rows.size>SOURCES_PER_PAGE)
                Entry("Find a label or address",query){query=it.take(128);page=0}
            val matches=remember(rows,query) {
                val term=query.trim()
                rows.filter{it.address.contains(term,true) || it.title.contains(term,true)}
            }
            val last=((matches.size-1)/SOURCES_PER_PAGE).coerceAtLeast(0)
            val visible=page.coerceAtMost(last)
            Column(Modifier.fillMaxWidth().selectableGroup()) {
                SourceOption(checkNotNull(wallet.paymentSource("",rows)),selected,a.busy.isNotEmpty(),::choose)
                for(item in matches.drop(visible*SOURCES_PER_PAGE).take(SOURCES_PER_PAGE)) {
                    HorizontalDivider(color=Border)
                    SourceOption(item,selected,a.busy.isNotEmpty(),::choose)
                }
            }
            if(matches.isEmpty())Hint(if(query.isBlank())"No individual addresses are available yet." else "No matching addresses.")
            if(last>0) {
                Hint("Page "+(visible+1)+" of "+(last+1)+" · "+matches.size+" addresses")
                Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(8.dp)) {
                    TextButton({page=visible-1},Modifier.weight(1f),enabled=visible>0){Text("Previous")}
                    TextButton({page=visible+1},Modifier.weight(1f),enabled=visible<last){Text("Next")}
                }
            }
        }
    }
    return funded
}

@Composable internal fun ReviewFunding(a:MainActivity,review:JSONObject):Boolean {
    val actual=review.reviewedSources(a.sourceAddress)
    val wallet=a.wallet
    val titles=remember(wallet,a.sessionId){wallet.paymentSources(a::addressLabel).associate{it.address to it.title}}
    Tag("PAYING FROM")
    Head(a.walletName)
    if(actual==null) {
        Warn("The input addresses do not match the selected source. Cancel and review the payment again.")
        return false
    }
    val mode=if(a.sourceAddress.isEmpty())"Auto" else "Selected address"
    Hint(mode+" · "+actual.size+if(actual.size==1)" spending address" else " spending addresses")
    for(address in actual) {
        Column(verticalArrangement=Arrangement.spacedBy(4.dp)) {
            val title=titles[address]?:a.addressLabel(address)
            if(title.isNotBlank())Text(title,color=Accent,fontWeight=display,fontSize=14.sp)
            Address(address)
        }
    }
    if(actual.size>1)Hint("This transaction links these addresses on the public ledger.")
    return true
}
