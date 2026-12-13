package org.qubiqoin.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.*
import org.json.JSONObject
import kotlin.math.*

@Composable
fun ThemeSwitch(a:MainActivity){
    val active=Accent
    val idle=Muted
    val dark=a.dark
    IconButton(onClick={a.theme();a.beep()},modifier=Modifier.semantics{
        contentDescription=if(dark)"Switch to light theme" else "Switch to dark theme"
    }){
        Canvas(Modifier.size(37.dp).background(active.copy(alpha=.10f),CircleShape)
            .border(1.dp,active.copy(alpha=.23f),CircleShape).padding(8.dp)){
            val d=size.width/24
            val pen=Stroke(1.85f*d,cap=StrokeCap.Round)
            if(dark){
                drawCircle(active,4.4f*d,style=pen)
                repeat(8){
                    val t=it*PI/4
                    val q=Offset(cos(t).toFloat(),sin(t).toFloat())
                    drawLine(active,center+q*(8*d),center+q*(10.2f*d),pen.width,StrokeCap.Round)
                }
            }else{
                drawPath(Path().apply {
                    moveTo(10*d,2.8f*d)
                    cubicTo(-3*d,7*d,4*d,27*d,17*d,20*d)
                    quadraticTo(19*d,19*d,21*d,15*d)
                    cubicTo(13*d,17*d,7*d,11*d,10*d,2.8f*d)
                    close()
                },active,style=pen)
                drawCircle(idle,1.6f*d,Offset(d*17,d*6))
            }
        }
    }
}

fun explorerUrl(network:String,row:JSONObject):String? {
    if(network!="mainnet")return null
    val id=row.optString("txid")
    val height=row.optLong("height",-1)
    val path=when{
        row.optString("kind") in setOf("mined","reward") -> if(height>=0)"block/$height" else return null
        Regex("[0-9a-fA-F]{64}").matches(id)->"tx/"+id.lowercase()
        else->return null
    }
    return "https://qubiqoin.com/explorer/#/$path"
}

@Composable private fun HistoryButton(label:String,link:Boolean=false,act:()->Unit){
    val ink=Accent
    TextButton(onClick=act,contentPadding=PaddingValues(horizontal=9.dp),
        shape=RoundedCornerShape(12.dp),colors=ButtonDefaults.textButtonColors(containerColor=ink.copy(.09f))){
        Canvas(Modifier.size(17.dp)){
            val d=size.width/24f
            val pen=Stroke(1.9f*d,cap=StrokeCap.Round,join=StrokeJoin.Round)
            if(link){
                val line=Path().apply{
                    moveTo(10*d,5*d);lineTo(4*d,5*d);lineTo(4*d,20*d);lineTo(19*d,20*d);lineTo(19*d,14*d)
                    moveTo(10*d,14*d);lineTo(21*d,3*d);lineTo(14*d,3*d)
                    moveTo(21*d,3*d);lineTo(21*d,10*d)
                }
                drawPath(line,ink,style=pen)
            }else {
                drawRoundRect(ink,Offset(8*d,8*d),Size(13*d,13*d),CornerRadius(3*d),style=pen)
                drawPath(Path().apply{moveTo(4*d,16*d);lineTo(3*d,16*d);lineTo(3*d,3*d);lineTo(16*d,3*d);lineTo(16*d,4*d)},ink,style=pen)
            }
        }
        Spacer(Modifier.width(6.dp))
        Text(label,color=ink,fontSize=13.sp,fontWeight=display)
    }
}
@Composable fun History(a:MainActivity){
    val rows=a.wallet.timeline()
    var limit by remember{mutableIntStateOf(12)}
    if(rows.isEmpty())Panel{
        Hint("No recent transactions in your wallet.")
        Action("Sync wallet"){a.engine("sync")}
    }
    if(rows.isNotEmpty() && a.mainnet)Hint("Explorer opens qubiqoin.com and shares the selected transaction or block. Pending entries may take time to appear.")
    for(row in rows.take(limit)){
        val id=row.optString("txid")
        val incoming=row.optString("kind")=="received"
        val reward=row.optString("kind") in setOf("mined","reward")
        val waiting=row.optString("status")!="confirmed" || row.optLong("height",-1)<0
        val url=explorerUrl(a.network,row)
        key(id){
            var expanded by remember{mutableStateOf(false)}
            Panel{
                Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
                    Tag(when{
                        incoming && waiting -> if(a.watchOk)"INCOMING · PENDING" else "INCOMING · CHECKING"
                        reward -> "MINING PAYOUT"
                        incoming -> "RECEIVED"
                        else -> row.optString("status").uppercase()
                    })
                    Spacer(Modifier.weight(1f))
                    if(!waiting)Hint("#"+row.getLong("height"))
                }
                Text((if(incoming)"+" else "")+row.optString("amount")+" QBQ",
                    fontSize=22.sp,color=if(incoming)Accent else On,fontWeight=display)
                if(waiting)Hint("Awaiting confirmation")
                else Hint((a.wallet.optLong("height")-row.getLong("height")+1).coerceAtLeast(0).let{
                    "$it confirmation"+if(it==1L)"" else "s"
                })
                Text(if(expanded)id else id.take(12)+"…"+id.takeLast(12),
                    modifier=Modifier.fillMaxWidth().clickable{expanded=!expanded}.padding(vertical=4.dp),
                    color=Muted,fontSize=13.sp,fontFamily=FontFamily.Monospace)
                Row(horizontalArrangement=Arrangement.spacedBy(8.dp)){
                    HistoryButton("Copy ID"){a.copyPublic(id)}
                    if(url!=null)HistoryButton("Explorer",true){a.browse(url)}
                }
                if(url!=null)TextButton(onClick={a.copyPublic(url)},contentPadding=PaddingValues(0.dp)){
                    Text("Copy explorer link",color=Accent,fontSize=13.sp)
                }
            }
        }
    }
    if(rows.size>limit)Action("Show more activity",false){limit+=12}
}
