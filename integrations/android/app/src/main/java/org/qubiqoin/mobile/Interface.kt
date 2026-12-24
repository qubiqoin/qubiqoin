package org.qubiqoin.mobile

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.activity.compose.LocalActivity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import java.util.Locale
import kotlin.math.*
import org.json.JSONObject

// The brighter tint stays legible for small text on dark surfaces.
val Signal=Color(0xffff3046)
val SignalText=Color(0xffff7180)
val SignalButton=Color(0xffd90927)
val Ink=Color(0xff18181a)
val Gold=Color(0xffffcd83)
val NightBase=Color(0xff0b0b0d)
val NightPanel=Color(0xff161618)
val NightRaised=Color(0xff212124)
val NightBorder=Color(0xff303034)
val NightText=Color(0xfffafafa)
val NightMuted=Color(0xffb2b2ba)
val Night @Composable get()=MaterialTheme.colorScheme.background==NightBase
val Accent @Composable get()=MaterialTheme.colorScheme.primary
val Muted @Composable get()=MaterialTheme.colorScheme.onSurfaceVariant
val On @Composable get()=MaterialTheme.colorScheme.onSurface
val Border @Composable get()=MaterialTheme.colorScheme.outlineVariant
val display=FontWeight.Bold
val round=RoundedCornerShape(16.dp)

@Composable fun Mobile(a:MainActivity){
    val colors=if(a.dark) darkColorScheme(
        primary=SignalText,onPrimary=NightBase,primaryContainer=Color(0xff401a21),onPrimaryContainer=NightText,
        secondary=SignalText,onSecondary=NightBase,secondaryContainer=Color(0xff32171d),onSecondaryContainer=NightText,
        tertiary=Gold,onTertiary=NightBase,tertiaryContainer=NightRaised,onTertiaryContainer=NightText,
        background=NightBase,onBackground=NightText,surface=NightPanel,onSurface=NightText,
        surfaceVariant=NightRaised,onSurfaceVariant=NightMuted,surfaceTint=NightPanel,
        surfaceContainerLowest=NightBase,surfaceContainerLow=NightPanel,surfaceContainer=NightPanel,
        surfaceContainerHigh=NightRaised,surfaceContainerHighest=NightBorder,
        surfaceBright=NightRaised,surfaceDim=NightBase,outline=Color(0xff85858d),outlineVariant=NightBorder)
    else lightColorScheme(
        primary=Color(0xffbc0922),onPrimary=Color.White,primaryContainer=Color(0xffffe6e9),onPrimaryContainer=Ink,
        secondary=Color(0xffb20d22),onSecondary=Color.White,secondaryContainer=Color(0xffffeaed),onSecondaryContainer=Ink,
        background=Color(0xfff5f5f6),surface=Color.White,surfaceTint=Color.White,
        surfaceVariant=Color(0xffefeff1),onSurface=Ink,onBackground=Ink,onSurfaceVariant=Color(0xff595960),
        outline=Color(0xff82828b),outlineVariant=Color(0xffdfdfe3),tertiary=Color(0xff8b4d07))
    MaterialTheme(colorScheme=colors) {
        val page=a.page
        val tabs=listOf("Wallet","Pay","Network","More")
        // Keep the display awake for a bounded first scan. Backgrounding
        // still locks immediately and cancels the worker's session lease.
        LaunchedEffect(a.busy, a.ready) {
            if(a.ready && a.mainnet && a.busy=="Syncing wallet"){
                val window=a.window
                val flag=android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
                window.addFlags(flag)
                try { kotlinx.coroutines.delay(180_000) }
                finally { window.clearFlags(flag) }
            }
        }
        if(a.showIntro){
            Opening(a)
            return@MaterialTheme
        }
        LaunchedEffect(a.wallet.optBoolean("exists"),a.sessionId,a.busy,a.linked){
            if(a.busy.isEmpty() && a.linked && !a.wallet.optBoolean("unlocked"))a.promptUnlock(true)
        }
        LaunchedEffect(a.sessionId,a.ready){
            while(a.ready){
                a.tick()
                kotlinx.coroutines.delay(1000)
            }
        }
        val message=a.notice
        LaunchedEffect(a.sessionId,message){
            if(message in paymentNotices){
                kotlinx.coroutines.delay(4500)
                if(a.notice==message)a.notice=""
            }
        }
        LaunchedEffect(a.wallet,message){
            if(message in paymentNotices && !a.wallet.showPaymentNotice(message) && a.notice==message)a.notice=""
        }
        BackHandler(enabled=page!="Wallet" && a.busy.isEmpty()){
            a.open(if(page=="Review")"Send" else "Wallet")
        }
        Column(Modifier.fillMaxSize().background(colors.background).safeDrawingPadding().imePadding()) {
            Row(Modifier.fillMaxWidth().padding(horizontal=18.dp,vertical=9.dp),verticalAlignment=Alignment.CenterVertically) {
                if(page !in tabs) Action("Back",false){a.open("Wallet")}
                else {
                    Image(painterResource(R.drawable.qcoin_mark),null,Modifier.size(34.dp)
                        .background(NightBase,RoundedCornerShape(10.dp)).padding(if(Night)2.dp else 5.dp))
                    Spacer(Modifier.width(8.dp))
                    Text("QCoin",fontSize=23.sp,fontWeight=FontWeight.Black,letterSpacing=(-0.6).sp,color=On)
                }
                Spacer(Modifier.weight(1f))
                if(a.wallet.optBoolean("unlocked") || a.unlockedIds.isNotEmpty()){
                    if(a.network=="devnet")Tag("TEST")
                    TextButton(onClick={a.lock()}){ Text(if(a.unlockedIds.size>1 || (!a.ready && a.unlockedIds.isNotEmpty()))"Lock all" else "Lock") }
                }
                ThemeSwitch(a)
            }
            if(a.busy.isNotEmpty()){
                LinearProgressIndicator(Modifier.fillMaxWidth())
                Text(a.busy+"…",Modifier.padding(14.dp,5.dp),fontSize=13.sp,color=Accent)
            }
            if(a.notice.isNotEmpty()) Row(Modifier.padding(horizontal=15.dp).fillMaxWidth().clip(RoundedCornerShape(12.dp))
                .background(colors.secondaryContainer).clickable{a.notice=""}.padding(13.dp)){
                Text(a.notice,color=On,fontSize=14.sp,modifier=Modifier.weight(1f)); Text(" ×",color=Accent)
            }
            Box(Modifier.weight(1f).widthIn(max=680.dp).align(Alignment.CenterHorizontally).fillMaxWidth()){
                key(page,a.ready,a.wallet.optBoolean("unlocked"),a.sessionId){
                    val scroll=rememberScrollState()
                    Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(16.dp,6.dp,16.dp,24.dp),
                        verticalArrangement=Arrangement.spacedBy(12.dp)) {
                        when {
                            a.profileError->Panel{
                                Head("Wallet storage unavailable")
                                Hint("Keep your wallet files and backups. Check available storage and try again.")
                                Action("Retry"){a.reloadProfiles()}
                            }
                            !a.wallet.has("exists")->Hint("Opening your local wallet…")
                            page=="Wallets"->Wallets(a)
                            !a.wallet.optBoolean("unlocked")->Welcome(a)
                            !a.ready->Backup(a)
                            else->{
                                if(page !in listOf("Wallet","Pay","Network"))Title(screenName(page))
                                when(page) {
                                    "Wallet"->Home(a)
                                    "Pay"->PayHub(a)
                                    "More"->More(a)
                                    "Settings"->Settings(a)
                                    "Addresses"->Addresses(a,scroll)
                                    "History"->History(a)
                                    "Receive","Q-ID"->Receive(a,page)
                                    "Q-Pay","Q-Verify"->Invoices(a)
                                    "Scan"->Scanner(a)
                                    "Send","Q-Split"->Send(a)
                                    "Review"->Review(a)
                                    "Network"->Globe(a)
                                }
                            }
                        }
                    }
                }
            }
            if(a.ready&&page!="Review") {
                HorizontalDivider(color=Border)
                Row(Modifier.fillMaxWidth().background(colors.surface).padding(vertical=6.dp,horizontal=10.dp)){
                    for((i,t) in tabs.withIndex()){
                        val selected=t==page
                        val tint=if(selected)Accent else Muted
                        Column(Modifier.weight(1f).clip(RoundedCornerShape(14.dp))
                            .background(if(selected)colors.secondaryContainer else Color.Transparent)
                            .clickable(enabled=a.busy.isEmpty()){a.open(t)}.padding(vertical=8.dp),
                            horizontalAlignment=Alignment.CenterHorizontally){
                            Glyph(i,tint)
                            Text(t,color=tint,fontSize=12.sp,fontWeight=FontWeight.SemiBold)
                        }
                    }
                }
            }
        }
    }
}
@Composable fun Glyph(id:Int,tint:Color){
    Canvas(Modifier.size(22.dp)) {
        val d=size.width/24f
        val s=Stroke(1.8f*d,cap=StrokeCap.Round)
        fun line(x:Int,y:Int,r:Int,t:Int)=drawLine(tint,Offset(x*d,y*d),Offset(r*d,t*d),1.8f*d,StrokeCap.Round)
        when(id) {
            0->{drawRoundRect(tint,Offset(2*d,5*d),androidx.compose.ui.geometry.Size(20*d,15*d),androidx.compose.ui.geometry.CornerRadius(d*3),style=s)
                line(16,12,22,12);drawCircle(tint,d*1.3f,Offset(16*d,12*d))}
            1->{line(3,8,20,8);line(15,3,20,8);line(4,16,21,16);line(4,16,9,21)}
            2->{drawCircle(tint,10*d,style=s);line(3,12,21,12)
                drawOval(tint,Offset(8*d,2*d),androidx.compose.ui.geometry.Size(8*d,20*d),style=s)}
            else->for(x in listOf(6,17)) for(y in listOf(6,17))
                drawRoundRect(tint,Offset((x-3)*d,(y-3)*d),androidx.compose.ui.geometry.Size(7*d,7*d),androidx.compose.ui.geometry.CornerRadius(d*2),style=s)
        }
    }
}
@Composable fun Tag(text:String){
    Text(text,Modifier.clip(CircleShape).background(Accent.copy(alpha=.11f)).padding(10.dp,5.dp),color=Accent,
        fontSize=11.sp,fontWeight=display,letterSpacing=.6.sp)
}
@Composable fun Title(t:String){Text(t,color=On,fontSize=29.sp,lineHeight=33.sp,fontWeight=display,letterSpacing=(-.9).sp)}
@Composable fun Head(t:String){Text(t,color=On,fontSize=18.sp,lineHeight=23.sp,fontWeight=display)}
@Composable fun Hint(t:String){Text(t,color=Muted,fontSize=14.sp,lineHeight=20.sp)}
@Composable fun Warn(t:String){Text(t,color=MaterialTheme.colorScheme.tertiary,fontSize=14.sp,lineHeight=20.sp)}
@Composable fun Address(t:String){Text(t,color=On,fontFamily=FontFamily.Monospace,fontSize=13.sp,lineHeight=19.sp)}
@Composable fun Panel(content:@Composable ColumnScope.()->Unit){
    Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface,round).border(1.dp,Border,round).padding(17.dp),
        verticalArrangement=Arrangement.spacedBy(11.dp),content=content)
}
@Composable fun Action(text:String,primary:Boolean=true,enabled:Boolean=true,click:()->Unit){
    val a=LocalActivity.current as MainActivity
    val shape=RoundedCornerShape(14.dp)
    if(primary)Button(onClick=click,enabled=enabled&&a.busy.isEmpty(),shape=shape,
        colors=ButtonDefaults.buttonColors(containerColor=SignalButton,contentColor=Color.White),
        modifier=Modifier.fillMaxWidth().heightIn(min=49.dp)){
        Text(text,fontWeight=display,fontSize=15.sp)
    }else OutlinedButton(onClick=click,enabled=enabled&&a.busy.isEmpty(),shape=shape,border=BorderStroke(1.dp,Border),
        colors=ButtonDefaults.outlinedButtonColors(contentColor=On)){
        Text(text,fontWeight=FontWeight.SemiBold)
    }
}
@Composable fun Entry(label:String,value:String,secret:Boolean=false,decimal:Boolean=false,lines:Int=1,onChange:(String)->Unit){
    OutlinedTextField(value,onChange,label={Text(label,maxLines=1,overflow=TextOverflow.Ellipsis)},modifier=Modifier.fillMaxWidth(),
        shape=RoundedCornerShape(14.dp),singleLine=lines==1,minLines=lines,maxLines=max(1,lines+1),
        visualTransformation=if(secret)PasswordVisualTransformation() else VisualTransformation.None,
        textStyle=LocalTextStyle.current.copy(color=On,fontSize=15.sp),
        keyboardOptions=KeyboardOptions(autoCorrectEnabled=false,keyboardType=when{secret->KeyboardType.Password;decimal->KeyboardType.Decimal;else->KeyboardType.Text}))
}
private fun screenName(page:String)=when(page){
    "Q-Pay" -> "Request payment"
    "Q-Split" -> "Split payment"
    "Q-Verify" -> "Verify receipt"
    "Q-Alert" -> "Notifications"
    else -> page
}

@Composable fun MenuItem(title:String,sub:String,action:()->Unit){
    val a=LocalActivity.current as MainActivity
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).clickable(enabled=a.busy.isEmpty(),onClick=action).padding(vertical=7.dp),
        verticalAlignment=Alignment.CenterVertically){
        MenuMark(title)
        Column(Modifier.weight(1f)){
            Text(screenName(title),fontWeight=FontWeight.SemiBold,color=On,fontSize=16.sp)
            if(sub.isNotBlank())Text(sub,color=Muted,fontSize=13.sp,lineHeight=18.sp)
        }
        Text("›",color=Muted,fontSize=25.sp,modifier=Modifier.padding(start=8.dp))
    }
}
@Composable fun Hero(top:String,big:String,foot:String){
    val shape=RoundedCornerShape(20.dp)
    val stops=listOf(NightPanel,Color(0xff1b171a),Color(0xff3c101b))
    Box(Modifier.fillMaxWidth().clip(shape).background(Brush.linearGradient(stops)).border(1.dp,Color(0xff46232b),shape)){
        Canvas(Modifier.matchParentSize()){
            // Angular nested contours leave the amounts and labels unobstructed.
            val origin=Offset(size.width*1.04f,size.height*.32f)
            for(i in 0..19){
                val r=size.width*(.08f+i*.015f)
                val facet=Path()
                for(j in 0..6){
                    val theta=PI*(j/3.0+.085+i*.005)
                    val x=origin.x+r*cos(theta).toFloat()
                    val y=origin.y+r*sin(theta).toFloat()
                    if(j==0)facet.moveTo(x,y)else facet.lineTo(x,y)
                }
                drawPath(facet,Signal.copy(alpha=.56f-i*.027f),style=Stroke(1.dp.toPx()))
            }
        }
        Column(Modifier.padding(20.dp),verticalArrangement=Arrangement.spacedBy(7.dp)){
            Text(top,color=SignalText,letterSpacing=1.sp,fontWeight=display,fontSize=11.sp)
            Text(big,color=NightText,fontSize=when{big.length>18->24.sp;big.length>13->30.sp;else->36.sp},
                lineHeight=39.sp,fontWeight=display,letterSpacing=(-1).sp)
            Text(foot,color=Color(0xffd1cbd0),fontSize=13.sp,lineHeight=19.sp)
        }
    }
}
fun MainActivity.theme(){dark=!dark;devicePrefs.edit().putBoolean("dark",dark).apply()}
