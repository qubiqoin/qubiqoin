package org.qubiqoin.mobile

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp

/** Public UI geometry only. Labels and addresses never become remote icons. */
@Composable
internal fun MenuMark(title:String) {
    val ink=Accent
    Canvas(Modifier.size(40.dp).background(ink.copy(alpha=.10f),RoundedCornerShape(13.dp)).padding(9.dp)){
        val d=size.width/24f
        val pen=Stroke(d*1.75f,cap=StrokeCap.Round,join=StrokeJoin.Round)
        fun at(x:Int,y:Int)=Offset(x*d,y*d)
        fun edge(vararg points:Int){
            val path=Path().apply {
                moveTo(d*points[0],d*points[1])
                for(i in 2 until points.size step 2)lineTo(d*points[i],d*points[i+1])
            }
            drawPath(path,ink,style=pen)
        }
        fun frame(x:Int,y:Int,w:Int,h:Int,r:Int=2)=drawRoundRect(ink,at(x,y),Size(w*d,h*d),CornerRadius(r*d),style=pen)
        fun ring(x:Int,y:Int,r:Int)=drawCircle(ink,r*d,at(x,y),style=pen)
        when(title){
            "Wallets" -> {frame(2,6,20,14,3);edge(4,6,16,2,18,6);frame(14,11,8,5);ring(17,13,1)}
            "My addresses" -> {frame(4,3,16,18,3);edge(2,8,6,8);edge(2,16,6,16);ring(13,9,2);edge(9,16,11,14,15,14,17,16)}
            "Send" -> {edge(3,12,21,3,14,21,11,14,3,12);edge(11,14,20,4)}
            "Receive" -> {edge(12,2,12,15);edge(6,9,12,15,18,9);edge(3,14,3,20,21,20,21,14)}
            "Q-ID" -> {frame(2,4,20,16,3);ring(8,10,2);edge(5,16,6,14,10,14,11,16);edge(15,10,19,10);edge(15,14,18,14)}
            "Q-Pay" -> {
                for((x,y) in listOf(3 to 3,3 to 14,14 to 3)){
                    frame(x,y,7,7,1);drawCircle(ink,d,Offset((x+3.5f)*d,(y+3.5f)*d))
                }
                edge(14,14,17,14,17,17,21,17);edge(14,18,14,21,17,21);edge(21,21,21,21)
            }
            "Q-Split" -> {ring(5,12,3);ring(19,5,3);ring(19,19,3);edge(8,12,11,12,13,5,16,5);edge(11,12,13,19,16,19)}
            "Q-Verify","Privacy" -> {
                edge(12,2,21,5,20,14,17,19,12,22,7,19,4,14,3,5,12,2)
                if(title=="Privacy"){ring(12,10,2);edge(12,12,12,15)}else edge(8,12,11,15,16,9)
            }
            "Q-Alert" -> {
                edge(3,17,5,14,6,8,8,5,12,4,16,5,18,8,19,14,21,17,3,17)
                edge(12,2,12,4);edge(10,20,12,21,14,20)
            }
            "History","View payments" -> {
                drawArc(ink,208f,292f,false,at(3,3),Size(18*d,18*d),style=pen)
                edge(2,3,3,8,8,8);edge(12,7,12,12,16,14)
            }
            "Settings" -> {edge(3,7,7,7);ring(10,7,3);edge(13,7,21,7);edge(3,17,12,17);ring(15,17,3);edge(18,17,21,17)}
            "DNA network","Light wallet" -> {
                ring(12,12,10);edge(2,12,22,12);drawOval(ink,at(8,2),Size(8*d,20*d),style=pen)
            }
            else -> {frame(4,2,16,20);edge(8,7,16,7);edge(8,12,16,12);edge(8,17,12,17)}
        }
    }
    Spacer(Modifier.width(12.dp))
}
