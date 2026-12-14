package org.qubiqoin.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import kotlinx.coroutines.delay
import org.json.*
import kotlin.math.*
import java.util.Locale

private data class Place(val code:String,val lat:Double,val lon:Double,val count:Int){
    val flag=code.map{String(Character.toChars(0x1f1e6+it.code-65))}.joinToString("")
    val name=Locale.Builder().setRegion(code).build().getDisplayCountry(Locale.ENGLISH).ifBlank{code}
}

@Composable fun Globe(a:MainActivity){
    val land=remember{
        a.resources.openRawResource(R.raw.land).bufferedReader().use{it.readText()}.trim().split(" ")
            .map{it.toDouble()}.chunked(2).map{Pair(it[0]-180.0,it[1]-90.0)}
    }
    var countries by remember{mutableStateOf(listOf<Place>())}
    var total by remember{mutableIntStateOf(0)}
    var rotation by remember{mutableDoubleStateOf(15.0)}
    var tilt by remember{mutableDoubleStateOf(24.0)}
    var chosen by remember{mutableStateOf("")}
    var status by remember{mutableStateOf("CHECKING")}
    var expanded by remember{mutableStateOf(false)}
    LaunchedEffect(Unit){
        while(true){
            val report=kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO){
                runCatching {networkReport().also{check(it.optString("network")=="mainnet" && it.optInt("nodes_total",-1)>=0 && it.has("countries"))}}
            }
            report.onSuccess{data->
                val n=data.getInt("nodes_total")
                if(status=="LIVE" && n!=total && a.alerts)a.notifyEvent("Network node count changed.")
                total=n
                countries=data.optJSONArray("countries").objects().mapNotNull{
                    val code=it.optString("country")
                    if(!Regex("[A-Z]{2}").matches(code))return@mapNotNull null
                    val p=Place(code,it.optDouble("lat"),it.optDouble("lon"),it.optInt("nodes"))
                    p.takeIf{p.lat in -90.0..90.0 && p.lon in -180.0..180.0 && p.count in 1..total}
                }.sortedByDescending{it.count}
                status="LIVE"
            }.onFailure{status="OFFLINE"}
            delay(30000)
        }
    }
    val selected=countries.firstOrNull{it.code==chosen}?:countries.firstOrNull()
    val height=(LocalConfiguration.current.screenHeightDp*.30f).coerceIn(165f,285f).dp
    val dark=a.dark
    val backdrop=if(dark)listOf(NightRaised,NightPanel,NightBase)
        else listOf(Color(0xff103c31),Color(0xff071d19),Color(0xff09261e))
    val sphere=if(dark)listOf(Color(0xff494c55),NightRaised,NightBase)
        else listOf(Color(0xff246a56),Color(0xff092e25),Color(0xff041d18))
    val highlight=if(dark)Mint else Gold
    val offline=if(dark)NightMuted else Gold
    Column(Modifier.fillMaxWidth().clip(round).background(Brush.linearGradient(backdrop))
        .border(1.dp,if(dark)NightBorder else Color(0xff285447),round).padding(horizontal=16.dp,vertical=14.dp)){
        Row(verticalAlignment=Alignment.CenterVertically){
            Text("DNA NETWORK",Modifier.weight(1f),color=Mint,fontSize=12.sp,letterSpacing=1.4.sp,fontWeight=display)
            Text(status,color=if(status=="OFFLINE")offline else Mint,fontSize=11.sp,fontWeight=display)
        }
        Spacer(Modifier.height(5.dp))
        Text(if(status!="LIVE" && countries.isEmpty())"Mainnet" else "$total nodes · "+countries.size+" countries",
            color=Color.White,fontWeight=display,fontSize=21.sp,lineHeight=26.sp)
        Canvas(Modifier.fillMaxWidth().height(height)
            .semantics { contentDescription="Mainnet globe. Select a country below to centre the map." }
            .pointerInput(Unit){
                detectHorizontalDragGestures{_,delta->rotation=(rotation-230*delta/size.width)%360}
            }){
            val r=size.minDimension*.446f
            val k=Math.toRadians(tilt)
            fun project(lon:Double,lat:Double):Offset?{
                val u=Math.toRadians(lon-rotation)
                val v=Math.toRadians(lat)
                val z=cos(v)*cos(u)
                val y=sin(v)
                if(z*cos(k)+y*sin(k)<0)return null
                return center+Offset((r*cos(v)*sin(u)).toFloat(),(r*(z*sin(k)-y*cos(k))).toFloat())
            }
            drawCircle(Brush.radialGradient(listOf(if(dark)NightMuted.copy(.19f) else Mint.copy(.28f),Color.Transparent),radius=r*1.19f),r*1.19f)
            drawCircle(Brush.radialGradient(sphere,
                center=center-Offset(r*.36f,r*.5f),radius=r*1.6f),r)
            val grid=Path()
            fun trace(point:(Int)->Offset?){
                var pen=false
                for(i in -180..180 step 4){
                    val xy=point(i)
                    if(xy==null){pen=false;continue}
                    if(pen)grid.lineTo(xy.x,xy.y) else grid.moveTo(xy.x,xy.y)
                    pen=true
                }
            }
            for(lon in -180 until 180 step 30)trace{project(lon.toDouble(),it*.5)}
            for(lat in -60..60 step 30)trace{project(it.toDouble(),lat.toDouble())}
            drawPath(grid,Mint.copy(alpha=.14f),style=Stroke(.55.dp.toPx()))
            for((lon,lat) in land)project(lon,lat)?.let{drawCircle(Mint.copy(alpha=.55f),r*.012f,it)}
            drawCircle(Mint.copy(alpha=.53f),r,style=Stroke(.85.dp.toPx()))
            drawCircle(Mint.copy(alpha=.14f),r*1.055f,style=Stroke(.6.dp.toPx()))
            for(p in countries.asReversed())project(p.lon,p.lat)?.let{at->
                val dot=r*(.020f+min(.026f,.008f*sqrt(p.count.toFloat())))
                drawCircle(Mint.copy(alpha=.2f),dot*2.6f,at)
                drawCircle(if(dark)NightBase else Ink,dot*1.4f,at)
                drawCircle(Mint,dot,at)
            }
            if(selected!=null)project(selected.lon,selected.lat)?.let{
                drawCircle(highlight.copy(.28f),r*.11f,it)
                drawCircle(highlight,r*.076f,it,style=Stroke(1.3.dp.toPx()))
                drawCircle(if(dark)NightText else Gold,r*.035f,it)
            }
        }
        if(selected!=null)Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(13.dp)).background(Color.White.copy(.065f))
            .clickable{rotation=selected.lon;tilt=selected.lat}.padding(12.dp),verticalAlignment=Alignment.CenterVertically){
            Text(selected.flag+"  "+selected.name,Modifier.weight(1f),maxLines=1,overflow=TextOverflow.Ellipsis,color=Color.White,fontWeight=display)
            Text(selected.count.toString()+" DNA",fontSize=14.sp,fontWeight=display,color=Mint)
        }
        if(status=="OFFLINE")Text("Retrying · Previous observations may be out of date.",color=offline,fontSize=13.sp)
    }
    if(countries.isNotEmpty())Panel {
        Row(verticalAlignment=Alignment.CenterVertically){
            Head("Countries")
            Spacer(Modifier.weight(1f))
            if(countries.size>4)TextButton(onClick={expanded=!expanded}){Text(if(expanded)"Show less" else "All "+countries.size)}
        }
        for(p in countries.take(if(expanded)countries.size else 4)){
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).clickable{chosen=p.code;tilt=p.lat;rotation=p.lon}
                .heightIn(min=43.dp).padding(horizontal=3.dp),verticalAlignment=Alignment.CenterVertically){
                Text(p.flag,fontSize=22.sp)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)){
                    Text(p.name,color=if(p==selected)Accent else On,fontSize=15.sp,fontWeight=display)
                    Spacer(Modifier.height(5.dp))
                    Box(Modifier.fillMaxWidth().height(3.dp).clip(CircleShape).background(Border)){
                        Box(Modifier.fillMaxHeight().fillMaxWidth(p.count.toFloat()/countries.first().count).background(Accent))
                    }
                }
                Text(p.count.toString(),Modifier.padding(start=18.dp),color=On,fontWeight=display)
            }
        }
    }
    Hint("Swipe to rotate or select a country. Mainnet observations show country totals, never exact locations. Geography by DB-IP.")
}
