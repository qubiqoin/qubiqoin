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

val Mint=Color(0xff68eed0)
val Ink=Color(0xff071914)
val Gold=Color(0xffffcc80)
val NightBase=Color(0xff111215)
val NightPanel=Color(0xff1b1c20)
val NightRaised=Color(0xff232429)
val NightBorder=Color(0xff36383e)
val NightText=Color(0xfff3f4f6)
val NightMuted=Color(0xffa6a9b1)
val Night @Composable get()=MaterialTheme.colorScheme.background==NightBase
val Accent @Composable get()=MaterialTheme.colorScheme.primary
val Muted @Composable get()=MaterialTheme.colorScheme.onSurfaceVariant
val On @Composable get()=MaterialTheme.colorScheme.onSurface
val Border @Composable get()=MaterialTheme.colorScheme.outlineVariant
val display=FontWeight.Bold
val round=RoundedCornerShape(20.dp)

@Composable fun Mobile(a:MainActivity){
    val colors=if(a.dark) darkColorScheme(
        primary=Mint,onPrimary=NightBase,primaryContainer=NightRaised,onPrimaryContainer=Mint,
        secondary=Mint,onSecondary=NightBase,secondaryContainer=NightRaised,onSecondaryContainer=Mint,
        tertiary=Mint,onTertiary=NightBase,tertiaryContainer=NightRaised,onTertiaryContainer=NightText,
        background=NightBase,onBackground=NightText,surface=NightPanel,onSurface=NightText,
        surfaceVariant=NightRaised,onSurfaceVariant=NightMuted,surfaceTint=NightPanel,
        surfaceContainerLowest=NightBase,surfaceContainerLow=NightPanel,surfaceContainer=NightPanel,
        surfaceContainerHigh=NightRaised,surfaceContainerHighest=NightBorder,
        surfaceBright=NightRaised,surfaceDim=NightBase,outline=Color(0xff757881),outlineVariant=NightBorder)
    else lightColorScheme(primary=Color(0xff006952),onPrimary=Color.White,background=Color(0xfff0f7f4),surface=Color.White,
        onSurface=Ink,onBackground=Ink,onSurfaceVariant=Color(0xff49625b),outline=Color(0xff83a8a0),
        outlineVariant=Color(0xffcfe2db),secondaryContainer=Color(0xffcef6ec),tertiary=Color(0xff8b4d07))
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
                    Image(painterResource(R.drawable.qbq),null,Modifier.size(34.dp).clip(RoundedCornerShape(9.dp)))
                    Spacer(Modifier.width(8.dp))
                    Text("QUBIQOIN",fontSize=18.sp,fontWeight=FontWeight.Black,letterSpacing=(-0.6).sp,color=On)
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
                    Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(18.dp,10.dp,18.dp,30.dp),
                        verticalArrangement=Arrangement.spacedBy(14.dp)) {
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
                                if(page!="Wallet" && page!="Network") Title(page)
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
    if(primary)Button(onClick=click,enabled=enabled&&a.busy.isEmpty(),shape=shape,modifier=Modifier.fillMaxWidth().heightIn(min=49.dp)){
        Text(text,fontWeight=display,fontSize=15.sp)
    }else OutlinedButton(onClick=click,enabled=enabled&&a.busy.isEmpty(),shape=shape,border=BorderStroke(1.dp,Border)){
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
@Composable fun MenuItem(title:String,sub:String,action:()->Unit){
    val a=LocalActivity.current as MainActivity
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).clickable(enabled=a.busy.isEmpty(),onClick=action).padding(vertical=7.dp),
        verticalAlignment=Alignment.CenterVertically){
        MenuMark(title)
        Column(Modifier.weight(1f)){Text(title,fontWeight=FontWeight.Bold,color=On,fontSize=16.sp);Hint(sub)}
        Text("›",color=Accent,fontSize=25.sp,modifier=Modifier.padding(start=8.dp))
    }
}
@Composable fun Hero(top:String,big:String,foot:String){
    val dark=Night
    val stops=if(dark)listOf(NightRaised,NightPanel,NightBase) else
        listOf(Color(0xff104f40),Color(0xff083629),Color(0xff0d261e))
    Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp))
        .background(Brush.linearGradient(stops)).border(1.dp,if(dark)NightBorder else Color(0xff27634e),RoundedCornerShape(24.dp))){
        Canvas(Modifier.matchParentSize()){
            val center=Offset(size.width*.94f,size.height*.41f)
            for(i in 0..20) {
                val radius=size.width*(.08f+i*.014f)
                val wave=Path()
                for(j in 0..160){
                    val angle=j*2*PI/160
                    val x=center.x+(radius*cos(angle)).toFloat()
                    val y=center.y+(radius*sin(angle)*.71+radius*.19*cos(3*angle+i*.11)).toFloat()
                    if(j==0)wave.moveTo(x,y)else wave.lineTo(x,y)
                }
                drawPath(wave,Mint.copy(alpha=.27f-i*.009f),style=Stroke(1.dp.toPx()))
            }
        }
        Column(Modifier.padding(22.dp),verticalArrangement=Arrangement.spacedBy(9.dp)){
            Text(top,color=Mint,letterSpacing=1.2.sp,fontWeight=display,fontSize=11.sp)
            Text(big,color=if(dark)NightText else Color.White,fontSize=if(big.length>16)25.sp else 32.sp,lineHeight=37.sp,fontWeight=display,letterSpacing=(-1).sp)
            Text(foot,color=if(dark)NightMuted else Color(0xffc5e6da),fontSize=14.sp,lineHeight=20.sp)
        }
    }
}
fun MainActivity.theme(){dark=!dark;devicePrefs.edit().putBoolean("dark",dark).apply()}
