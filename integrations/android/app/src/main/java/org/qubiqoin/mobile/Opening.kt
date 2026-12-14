package org.qubiqoin.mobile

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.os.Handler
import android.os.Looper
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*
import kotlin.math.*

/** Short, locally synthesized chimes. The device controls all audio levels. */
class Chimes(context: Context) {
    private val manager=context.applicationContext.getSystemService(AudioManager::class.java)
    private val handler=Handler(Looper.getMainLooper())
    private val clips=mutableMapOf<Int,ShortArray>()

    fun play(id:Int) {
        if(manager.ringerMode!=AudioManager.RINGER_MODE_NORMAL)return
        runCatching {
            val samples=clips.getOrPut(id){render(id)}
            val track=AudioTrack.Builder()
                .setAudioAttributes(AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build())
                .setAudioFormat(AudioFormat.Builder().setSampleRate(24000)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                .setBufferSizeInBytes(samples.size*2)
                .setTransferMode(AudioTrack.MODE_STATIC).build()
            handler.postDelayed({track.release()},samples.size/24L+150)
            if(track.write(samples,0,samples.size)==samples.size)track.play()
        }
    }
    private fun render(id:Int):ShortArray {
        val tones=when(id){
            1->doubleArrayOf(523.25,783.99,987.77,1318.51)
            2->doubleArrayOf(783.99,523.25)
            3->doubleArrayOf(659.26,987.77,1318.51)
            else->doubleArrayOf(740.0)
        }
        val sustain=if(id==0)0.047 else if(id==2)0.21 else 0.36
        val gap=if(id==1)0.084 else 0.065
        return ShortArray(((sustain+gap*tones.lastIndex)*24000).toInt()){sample->
            var sum=0.0
            for((i,hz) in tones.withIndex()){
                val t=sample/24000.0-i*gap
                if(t<=0 || t>=sustain)continue
                val env=min(1.0,t/.006)*exp(-5*t/sustain)*min(1.0,(sustain-t)/.018)
                val ph=t*hz*2*PI
                sum+=env*(sin(ph)+.13*sin(ph*2.001)+.05*sin(ph*3.01))
            }
            (sum*(if(id==0)1500 else 4100)).toInt().coerceIn(-32767,32767).toShort()
        }
    }
}

@Composable fun Opening(a:MainActivity){
    val enter=remember{Animatable(0f)}
    LaunchedEffect(Unit){
        enter.animateTo(1f,tween(825,easing=FastOutSlowInEasing))
        a.showIntro=false
    }
    val t=enter.value
    val stops=if(a.dark)listOf(NightRaised,NightPanel,NightBase) else listOf(Color(0xff103e34),Ink,Color(0xff04100e))
    Box(Modifier.fillMaxSize().background(Brush.radialGradient(stops)),
        contentAlignment=Alignment.Center){
        Canvas(Modifier.fillMaxWidth().aspectRatio(1f)){
            val mid=center-Offset(0f,44.dp.toPx())
            for(i in 0..4){
                val r=size.width*(.175f+i*.046f)*(.7f+.3f*t)
                drawCircle(Mint.copy(alpha=(.25f-i*.04f)*t),r,mid,style=Stroke(1.dp.toPx()))
                val phi=(2*PI*(t*.22+i*.618)).toFloat()
                drawCircle(Mint.copy(alpha=.68f*t),2.dp.toPx(),mid+Offset(cos(phi)*r,sin(phi)*r))
            }
        }
        Column(horizontalAlignment=Alignment.CenterHorizontally) {
            Image(painterResource(R.drawable.qbq),"QUBIQOIN",Modifier.size(90.dp).graphicsLayer{
                scaleX=.80f+.2f*t;scaleY=scaleX;alpha=.3f+.7f*t
            }.clip(CircleShape))
            Spacer(Modifier.height(42.dp))
            Text("QUBIQOIN",color=Color.White,fontSize=27.sp,letterSpacing=3.sp,fontWeight=FontWeight.Black)
            Text("LIGHT WALLET",color=Mint.copy(alpha=t),fontSize=11.sp,letterSpacing=2.sp)
        }
    }
}
