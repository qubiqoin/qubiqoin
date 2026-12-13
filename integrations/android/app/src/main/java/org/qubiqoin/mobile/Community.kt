package org.qubiqoin.mobile

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.*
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
import java.util.Locale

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
                runCatching {networkReport()}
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
