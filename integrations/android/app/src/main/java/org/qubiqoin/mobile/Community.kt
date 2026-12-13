package org.qubiqoin.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import kotlinx.coroutines.delay
import org.json.*
import kotlin.math.*
import java.math.RoundingMode
import java.util.Locale

private const val chat="https://qubiqoin.com/api/talks/"
@Composable fun Talks(a:MainActivity){
    var feed by remember {mutableStateOf(listOf<JSONObject>())}
    var compose by remember {mutableStateOf("")}
    var pair by remember {mutableStateOf(false)}
    var reply by remember {mutableStateOf<JSONObject?>(null)}
    var pairCode by remember {mutableStateOf("")}
    var loading by remember{mutableStateOf(true)}
    var failed by remember{mutableStateOf(false)}
    var refresh by remember{mutableIntStateOf(0)}
    val state=rememberLazyListState()
    LaunchedEffect(refresh){
        while(true){
            val result=kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO){
                runCatching{remote(chat+"messages").getJSONArray("messages").objects().filter{it.optLong("id")>0}.distinctBy{it.optLong("id")}.reversed()}
            }
            failed=result.isFailure
            result.onSuccess{next->
                if(!loading && feed.isNotEmpty() && next.isNotEmpty() && next.first().optLong("id")>feed.first().optLong("id")&&a.alerts&&next.first().optString("username")!=a.chatUser)
                    a.notifyEvent("New message in Talks.")
                feed=next
            }
            loading=false;delay(15000)
        }
    }
    fun post(route:String,body:JSONObject){
        val token=a.chatToken
        a.task("Updating Talks",{remote(chat+route,body,token)}){
            if(route=="messages"){compose="";reply=null}
            if(route=="logout"){a.chatToken="";a.chatUser="";compose="";reply=null}
            refresh++
        }
    }
    Column(Modifier.fillMaxSize().padding(horizontal=13.dp),verticalArrangement=Arrangement.spacedBy(6.dp)){
        Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
            Title("Talks")
            Spacer(Modifier.weight(1f))
            Action(if(a.chatUser.isEmpty())"Link account" else "@"+a.chatUser,false){pair=!pair}
        }
        Hint(if(failed)"Offline · last loaded conversation" else if(loading)"Loading conversation…" else "Public chat  ·  Never share recovery words or codes.")
        if(pair)Panel {
            if(a.chatUser.isBlank()){
                Hint("Generate a temporary code on the Talks website using Link wallet. Linking replaces your previous wallet connection.")
                Entry("Pairing code",pairCode,true){pairCode=it.take(15)}
                Action("Link to Talks",enabled=pairCode.isNotBlank()){
                    val raw=pairCode.replace("-","").trim().uppercase()
                    pairCode=""
                    if(!Regex("[A-Z0-9]{12}").matches(raw)){a.notice="Enter the 12-character wallet code.";return@Action}
                    a.task("Linking",{remote(chat+"pair",json("code" to raw))}){
                        val token=it.getString("token")
                        val name=it.getJSONObject("user").getString("username")
                        check(Regex("[A-Za-z0-9_-]{43}").matches(token)&&Regex("[a-z0-9_]{3,24}").matches(name))
                        a.chatToken=token;a.chatUser=name;pair=false
                    }
                }
                Action("Open Talks website",false){a.browse("https://qubiqoin.com/talks/")}
            }else Action("Unlink wallet",false){post("logout",JSONObject());pair=false}
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth(),state=state,reverseLayout=true,verticalArrangement=Arrangement.spacedBy(10.dp)){
            items(feed,key={it.getLong("id")}){m->
                Column(Modifier.fillMaxWidth().padding(vertical=8.dp),verticalArrangement=Arrangement.spacedBy(5.dp)){
                    val name=m.optString("username")
                    Text("@"+name+if(name=="zarazi"&&m.optBoolean("founder"))"    ·    FOUNDER" else "",fontWeight=FontWeight.Bold,color=Accent)
                    m.optJSONObject("replyTo")?.let {Hint("↳ "+it.optString("text").take(96))}
                    Text(m.optString("text"),color=On,fontSize=16.sp,lineHeight=22.sp)
                    val reactions=m.optJSONArray("reactions").objects()
                    if(reactions.isNotEmpty())Hint(reactions.joinToString("  "){it.optString("emoji")+" "+it.optInt("count")})
                    if(a.chatUser.isNotEmpty())Row {
                        TextButton(onClick={reply=m}){Text("Reply")}
                        TextButton(onClick={post("react",json("id" to m.getLong("id"),"emoji" to "👍"))}){Text("👍")}
                    }
                }
                HorizontalDivider(color=Border)
            }
        }
        if(a.chatUser.isNotEmpty()){
            reply?.let{Text("Reply to @"+it.optString("username")+"    ×",color=Accent,modifier=Modifier.clickable{reply=null})}
            Row(verticalAlignment=Alignment.CenterVertically){
                Box(Modifier.weight(1f)){Entry("Public message",compose){compose=it.take(1000)}}
                TextButton(enabled=compose.isNotBlank()&&a.busy.isEmpty(),onClick={
                    val body=json("text" to compose.trim())
                    reply?.let{body.put("replyTo",it.getLong("id"))}
                    post("messages",body)
                }){Text("Post")}
            }
        }
    }
}
private data class Place(val code:String,val lat:Double,val lon:Double,val count:Int)
private fun flag(code:String)=code.map{String(Character.toChars(0x1f1e6+it.code-65))}.joinToString("")
@Composable fun Globe(a:MainActivity){
    val land=remember{
        a.resources.openRawResource(R.raw.land).bufferedReader().use{it.readText()}.trim().split(" ")
            .map{it.toDouble()}.chunked(2).map{Pair(it[0]-180.0,it[1]-90.0)}
    }
    var countries by remember{mutableStateOf(listOf<Place>())}
    var total by remember{mutableIntStateOf(0)}
    var rotation by remember{mutableDoubleStateOf(15.0)}
    var title by remember{mutableStateOf("Checking live data…")}
    var last by remember{mutableLongStateOf(0)}
    LaunchedEffect(Unit){
        while(true){
            val report=kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO){
                runCatching {remote("https://api.qubiqoin.com/v1/netmap")}
            }
            report.onSuccess{data->
                total=data.optInt("nodes_total",data.optJSONArray("nodes")?.length()?:0)
                countries=data.optJSONArray("countries").objects().mapNotNull {
                    val p=Place(it.optString("country"),it.optDouble("lat"),it.optDouble("lon"),it.optInt("nodes"))
                    p.takeIf{p.lat in -90.0..90.0&&p.lon in -180.0..180.0&&p.count>0&&Regex("[A-Z]{2}").matches(p.code)}
                }.sortedByDescending{it.count}
                title="$total nodes · "+countries.size+" countries"
                if(last!=0L&&last!=total.toLong()&&a.alerts)a.notifyEvent("Network node count changed.")
                last=total.toLong()
            }.onFailure{title="Network unavailable · retrying";countries=emptyList()}
            delay(30000)
        }
    }
    Panel{
        Tag("MAINNET   /   DNA")
        Head(title)
        Canvas(Modifier.fillMaxWidth().aspectRatio(1f).pointerInput(Unit){
            detectDragGestures{_,delta->rotation=(rotation-220.0*delta.x/size.width)%360}
        }){
            val radius=size.minDimension*.465f
            fun point(lon:Double,lat:Double):Offset?{
                val u=Math.toRadians(lon-rotation)
                val v=Math.toRadians(lat)
                val z=cos(v)*cos(u)
                val y=sin(v)
                if(z*.906+y*.423<0)return null
                return center+Offset((radius*cos(v)*sin(u)).toFloat(),(radius*(z*.423-y*.906)).toFloat())
            }
            drawCircle(Brush.radialGradient(listOf(Color(0xff154c3f),Ink),radius=radius),radius)
            drawCircle(Mint.copy(alpha=.5f),radius,style=Stroke(1.dp.toPx()))
            for((lon,lat) in land)point(lon,lat)?.let{drawCircle(Mint.copy(alpha=.43f),radius*.009f,it)}
            for(p in countries)point(p.lon,p.lat)?.let{
                drawCircle(Mint.copy(alpha=.18f),radius*.065f,it)
                drawCircle(Mint,radius*.024f,it)
            }
        }
        Hint("Drag to rotate. Points show country totals from the mainnet observer. Country data by DB-IP.")
    }
    Panel{
        if(countries.isEmpty())Hint("No country data available.")
        for(p in countries) Row(Modifier.fillMaxWidth().clickable{rotation=p.lon}.padding(vertical=4.dp)){
            Text(flag(p.code)+"    "+Locale.Builder().setRegion(p.code).build().getDisplayCountry(Locale.ENGLISH),Modifier.weight(1f),color=On)
            Text(p.count.toString(),color=Accent,fontWeight=display)
        }
    }
}

@Composable fun Exchange(a:MainActivity){
    var ticket by remember{mutableStateOf("")}
    var offers by remember{mutableStateOf(listOf<JSONObject>())}
    val storage="swap-tests"
    fun add(result:JSONObject,input:String){
        val entry=json("terms" to result.getJSONObject("terms"),"swap" to result.getJSONObject("swap"),"side" to result.getString("side"),"ticket" to input)
        val id=entry.getJSONObject("terms").getString("hashlock")
        offers=(listOf(entry)+offers.filterNot { it.getJSONObject("terms").getString("hashlock")==id }).take(24)
        a.prefs.edit().putString(storage,JSONArray(offers).toString()).apply()
    }
    LaunchedEffect(Unit){
        offers=runCatching{JSONArray(a.prefs.getString(storage,"[]")).objects()}.getOrDefault(emptyList())
    }
    Panel{
        Tag("QBQ DEVNET   /   BTC REGTEST")
        Warn("Desktop settlement only. A ticket does not prove either deposit. Mainnet trading is disabled.")
        Row(horizontalArrangement=Arrangement.spacedBy(6.dp)){
            for(t in listOf("Exchange","Quick Swap","Refunds"))if(t!=a.page)Action(t,false){a.open(t)}
        }
    }
    if(a.page=="Exchange"){
        Panel{
            Head("Inspect a public ticket")
            Hint("Use the JSON ticket from your desktop exchange. Keep recovery words and secret preimages private.")
            Entry("Public ticket",ticket,lines=3){ticket=it.take(4096)}
            Action("Check both scripts",enabled=ticket.isNotBlank()&&a.network=="devnet"){
                val input=ticket.trim()
                a.engine("inspectSwap",json("ticket" to input)){add(it,input);ticket=""}
            }
        }
    }
    if(a.page=="Quick Swap")Hint("Compare stored tickets by BTC per QBQ. Check deposits and select the offer on desktop.")
    if(a.page=="Refunds")Warn("These deadlines come from the terms. Only verified chain time and unspent deposits permit settlement. The seller can race the buyer after day 50.")
    if(offers.isEmpty())Panel{Hint("No imported test tickets on this device.")}
    fun price(t:JSONObject)=t.getLong("btc_sats").toBigDecimal().divide(t.getLong("qbq_qubits").toBigDecimal(),12,RoundingMode.HALF_UP)
    for(o in offers.sortedBy{price(it.getJSONObject("terms"))}){
        val t=o.getJSONObject("terms");val p=o.getJSONObject("swap")
        Panel{
            Tag("UNVERIFIED FUNDING   ·   "+o.getString("side").uppercase())
            Head(coins(t.getLong("qbq_qubits"))+" QBQ  /  "+coins(t.getLong("btc_sats"))+" BTC")
            Hint(price(t).stripTrailingZeros().toPlainString()+" BTC per QBQ")
            if(a.page=="Refunds"){
                for((field,title) in listOf("btc_refund_at" to "Bitcoin refund", "qbq_claim_at" to "QBQ claim opens","qbq_refund_at" to "QBQ refund opens"))
                    Hint(title+" · "+timeText(p.getLong(field)))
            }else{
                Address(p.getString("qbq_address"));Address(p.getString("btc_address"))
                Action("Copy for desktop review",false){a.copyPublic(o.getString("ticket"))}
            }
        }
    }
}
