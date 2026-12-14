package org.qubiqoin.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.*
import java.util.Locale
import org.json.JSONObject

private const val BULK_LIMIT=1000
private const val PAGE_SIZE=8

/** Each nonblank line is one complete payment. No truncation, headers or
 * automatic rounding. The native engine rechecks the network and addresses. */
fun parseBatch(text:String):List<Pair<String,String>> {
    require(text.length<=128_000){"The list is too long."}
    val result=ArrayList<Pair<String,String>>()
    val seen=HashSet<String>()
    var names=0
    val fields=Regex("""([^\s,]+)(?:[ \t]*,[ \t]*|[ \t]+)([0-9.]+)""")
    text.lineSequence().forEachIndexed { index,raw->
        if(raw.isBlank())return@forEachIndexed
        val line=index+1
        require(result.size<BULK_LIMIT){"A batch supports at most 1,000 recipients."}
        val match=fields.matchEntire(raw.trim())?:error("Line $line needs an address and amount.")
        val (target,amount)=match.destructured
        require(target.length<=90 && target.all{it.code in 33..126}){"Check the destination on line $line."}
        if(target.endsWith(".q",true))names++
        require(names<=32){"Use at most 32 Q-ID names. Use addresses for larger batches."}
        require(seen.add(target.lowercase(Locale.ROOT))){"Duplicate destination on line $line."}
        val value=runCatching{qubits(amount)}.getOrNull()?:error("Check the amount on line $line.")
        result.add(target to coins(value))
    }
    require(result.size>=2){"Enter at least two recipients, one per line."}
    return result
}

private val tiers = listOf(
    Triple("economy","Economy","1 qubit"),
    Triple("standard","Standard","10 qubits"),
    Triple("compatible","Compatible","1,000 qubits")
)

@Composable fun NetworkFee(tier:String, change:(String)->Unit) {
    Panel {
        Head("Network fee")
        Hint("Rate per 1,000 signed bytes")
        for ((id, title, rate) in tiers) {
            Row(Modifier.fillMaxWidth().heightIn(min=48.dp)
                .clickable { change(id) }, verticalAlignment=Alignment.CenterVertically) {
                RadioButton(selected=id==tier,onClick=null)
                Spacer(Modifier.width(10.dp))
                Text(title,modifier=Modifier.weight(1f),color=On)
                Hint(rate)
            }
        }
        Hint(when(tier) {
            "compatible" -> "Older nodes accept this rate. If you use pending change, they also need the earlier payment. Check the full cost."
            "standard" -> "Available while the queue fits in one block. Requires upgraded nodes and miners."
            else -> "Lowest rate while space is available. Requires upgraded nodes and miners. Confirmation may take longer."
        })
        Hint("The wallet checks your rate again before signing. It will never raise the rate automatically.")
    }
}

/** Keep the UI responsive for 1,000 destinations while requiring every
 * page of the final, resolved list to be opened before authorization. */
@Composable fun RecipientPages(id:String,rows:List<JSONObject>):Boolean {
    var page by remember(id){mutableIntStateOf(0)}
    var reached by remember(id){mutableIntStateOf(0)}
    val pages=(rows.size+PAGE_SIZE-1)/PAGE_SIZE
    if(rows.size>1){
        Tag(rows.size.toString()+" RECIPIENTS   /   ONE PAYMENT")
        if(pages>1)Hint("Page "+(page+1)+" of "+pages+" · Check every page before approving.")
    }
    rows.drop(page*PAGE_SIZE).take(PAGE_SIZE).forEachIndexed{i,r->
        if(i>0) HorizontalDivider(color=Border)
        Head((if(rows.size>1)"#"+(page*PAGE_SIZE+i+1)+"   " else "")+r.getString("amount")+" QBQ")
        if(r.optString("name").isNotBlank())Hint(r.getString("name")+".q")
        Address(r.getString("address"))
    }
    if(pages>1)Row(horizontalArrangement=Arrangement.spacedBy(12.dp)){
        Action("Previous",false,page>0){page--}
        Action("Next",false,page+1<pages){page++;reached=maxOf(page,reached)}
    }
    return pages>0 && reached+1==pages
}
