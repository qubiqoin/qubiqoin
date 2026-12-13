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

@Composable fun ExpressOption(enabled:Boolean,change:(Boolean)->Unit){
    Panel{
        SwitchLine("Q-Express",enabled,change)
        Hint(if(enabled)"Adds 25–100% to the standard fee rate, capped at 10,000 qubits per kB. Check the exact fee before signing. Block timing is never guaranteed."
            else "Standard rate. For higher priority, turn on Q-Express. Both options require a block for confirmation.")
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
