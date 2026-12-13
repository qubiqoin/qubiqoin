package org.qubiqoin.mobile

import android.Manifest
import android.content.ContentValues
import android.provider.MediaStore
import android.os.Build
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.*
import androidx.compose.ui.viewinterop.AndroidView
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.MultiFormatWriter
import com.journeyapps.barcodescanner.*
import org.json.*
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

fun timeText(t:Long)=Instant.ofEpochSecond(t).atZone(ZoneId.systemDefault()).format(DateTimeFormatter.ofPattern("MMM d, yyyy · HH:mm z"))
fun qr(data:String,size:Int=672):Bitmap {
    val matrix=MultiFormatWriter().encode(data,BarcodeFormat.QR_CODE,size,size,mapOf(EncodeHintType.MARGIN to 4))
    val colors=IntArray(size*size) { if(matrix[it%size,it/size])0xff031b15.toInt() else -1 }
    return Bitmap.createBitmap(colors,size,size,Bitmap.Config.ARGB_8888)
}
@Composable fun Code(data:String){
    val image=remember(data){qr(data).asImageBitmap()}
    Box(Modifier.fillMaxWidth(),contentAlignment=Alignment.Center){
        Image(image,"Payment QR",Modifier.widthIn(max=250.dp).aspectRatio(1f).background(Color.White,RoundedCornerShape(15.dp)).padding(6.dp))
    }
}
fun card(output:java.io.OutputStream,network:String,name:String,address:String){
    val bitmap=Bitmap.createBitmap(1200,700,Bitmap.Config.ARGB_8888)
    val canvas=Canvas(bitmap)
    canvas.drawColor(0xff08271f.toInt())
    val paint=Paint(Paint.ANTI_ALIAS_FLAG)
    paint.color=0xff60e7ca.toInt();paint.typeface=Typeface.DEFAULT_BOLD;paint.textSize=32f
    canvas.drawText("QUBIQOIN     /     Q-ID",58f,88f,paint)
    paint.color=-1;paint.textSize=52f
    val title=name.ifBlank{"Receiving card"}
    while(paint.measureText(title)>610f)paint.textSize-=1f
    canvas.drawText(title,58f,225f,paint)
    paint.textSize=29f;paint.color=0xff60e7ca.toInt()
    canvas.drawText(network.uppercase()+"   ·   QBQ",58f,285f,paint)
    paint.color=-1;paint.typeface=Typeface.MONOSPACE;paint.textSize=27f
    address.chunked(32).forEachIndexed{i,line->canvas.drawText(line,58f,388f+43*i,paint)}
    canvas.drawBitmap(qr(address,426),714f,120f,null)
    paint.textSize=23f
    canvas.drawText("Verify the full address and current Q-ID before paying.",58f,632f,paint)
    check(bitmap.compress(Bitmap.CompressFormat.PNG,100,output))
}
@Composable fun Receive(a:MainActivity,page:String){
    val w=a.wallet
    val btc=page=="Bitcoin"
    val address=w.optString(if(btc)"btcAddress" else "address")
    var query by remember {mutableStateOf("")}
    var match by remember(address){mutableStateOf("")}
    var balance by remember{mutableStateOf("")}
    fun export(){
        if(Build.VERSION.SDK_INT<29){
            a.notice="Image export requires Android 10 or later. You can copy the public address."
            return
        }
        val resolver=a.contentResolver
        val values=ContentValues().apply{
            put(MediaStore.Images.Media.DISPLAY_NAME,"QUBIQOIN-"+a.network+"-"+now()+".png")
            put(MediaStore.Images.Media.MIME_TYPE,"image/png")
            put(MediaStore.Images.Media.IS_PENDING,1)
        }
        val uri=runCatching{resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI,values)}.getOrNull()
        if(uri==null){a.notice="Could not create image.";return}
        runCatching {
            resolver.openOutputStream(uri)?.use{card(it,a.network,match,address)}?:error("Storage unavailable")
            values.clear()
            values.put(MediaStore.Images.Media.IS_PENDING,0)
            check(resolver.update(uri,values,null,null)==1)
        }.onSuccess {a.notice="Public receiving card saved in Pictures."}
            .onFailure {runCatching{resolver.delete(uri,null,null)};a.notice="Could not save the card."}
    }
    if(btc&&address.isBlank()){
        Panel{Head("Bitcoin mainnet");Hint("This is a QBQ devnet wallet. Bitcoin receiving addresses are derived for backed-up mainnet wallets only. Regtest swaps use the desktop.")};return
    }
    if(page=="Q-ID"){
        Panel{
            Entry("Your name.q (optional)",query){query=it;match=""}
            Action("Verify Q-ID for this address",false,query.isNotBlank()){
                val q=query.trim().lowercase().removeSuffix(".q")
                a.engine("resolve",json("name" to q)){
                    if(it.optString("resolvedAddress")==address)match=q+".q"
                    else {match="";a.notice="This name does not point to the displayed address."}
                }
            }
        }
    }
    Panel{
        Tag(if(btc)"BITCOIN   ·   MAINNET" else a.network.uppercase()+"   ·   QBQ")
        if(match.isNotEmpty()) Head(match)
        Code(address)
        Address(address)
        Action("Copy address"){a.copyPublic(address)}
        if(page=="Receive")Action("New address",false){a.engine("newAddress")}
        if(page=="Q-ID"){
            Hint("The QR code holds your public address only. Sharing reveals this address. Names may change.")
            Action("Save PNG card",false){export()}
        }
    }
    if(btc)Panel{
        if(balance.isNotEmpty())Head(balance)
        Hint("The same receiving address is reused. A balance check sends your public address and IP to Blockstream. This is a provider report. Spending is disabled in this build.")
        Action("Check via Blockstream",false){
            a.task("Checking Bitcoin",{remote("https://blockstream.info/api/address/$address")}){
                check(it.getString("address")==address)
                val stats=it.getJSONObject("chain_stats")
                balance=coins(stats.getLong("funded_txo_sum")-stats.getLong("spent_txo_sum"))+" BTC confirmed"
            }
        }
    }
}
@Composable fun Invoices(a:MainActivity){
    var label by remember{mutableStateOf("")}
    var amount by remember{mutableStateOf("")}
    var life by remember{mutableStateOf(3600L)}
    var pasted by remember{mutableStateOf("")}
    val key="invoices."+a.network
    var saved by remember {mutableStateOf(a.prefs.getString(key,"").orEmpty())}
    val invoices=remember(saved){saved.lines().mapNotNull { runCatching{Invoice.parse(it,a.network,false)}.getOrNull() }}
    var shown by remember{mutableStateOf<Invoice?>(null)}
    val history=a.wallet.optJSONArray("history").objects()
    if(a.page=="Q-Pay")Panel{
        Entry("Request amount · QBQ",amount,decimal=true){amount=it}
        Entry("Label (optional)",label){label=it.take(40)}
        Row(horizontalArrangement=Arrangement.spacedBy(6.dp)){
            for((caption,n) in listOf("15 min" to 900L,"1 h" to 3600L,"1 day" to 86400L))
                FilterChip(life==n,{life=n},{Text(caption)})
        }
        Hint("Each request uses a fresh address. Public request details are stored on this device. Expiry cannot prevent a late transfer.")
        Action("Create request",enabled=amount.isNotBlank()){
            try{
                val units=qubits(amount)
                require(units>=37156){"Request at least 0.00037156 QBQ."}
                val end=now()+life
                val check=Invoice(a.wallet.getString("address"),units,end,label.trim())
                a.engine("invoiceAddress"){w->
                    val inv=check.copy(address=w.getString("invoiceAddress"))
                    saved=(listOf(inv)+invoices).take(200).joinToString("\n"){it.encode()}
                    a.prefs.edit().putString(key,saved).apply()
                    shown=inv;label="";amount=""
                }
            }catch(e:Exception){a.notice=e.message?.take(120)?:"Check the request fields."}
        }
    }else Panel{
        Head("Check a receipt")
        Hint("Compare a transaction ID or Q-Pay request with your synced wallet. A screenshot cannot prove payment. Only recent retained outputs can be matched here.")
        Entry("Transaction ID or Q-Pay request",pasted,lines=2){pasted=it.take(601)}
        Action("Check receipt"){
            val raw=pasted.trim()
            shown=null
            if(raw.startsWith("qubiqoin:")){
                val match=invoices.firstOrNull {it==runCatching{Invoice.parse(raw,a.network,false)}.getOrNull()}
                if(match==null)a.notice="Unknown invoice on this device." else shown=match
            }else{
                val tx=history.firstOrNull { it.optString("txid").equals(raw,true) }
                a.notice=when{
                    tx==null->"No match in recent wallet history."
                    tx.optString("status")!="confirmed"->"Seen only. No confirmation."
                    tx.optJSONArray("outputs").objects().isEmpty()->"Known transaction. No retained payment output to this wallet."
                    else->"Confirmed at block "+tx.getLong("height")+". Match the exact address and amount below."
                }
            }
        }
        if(pasted.length==64)history.firstOrNull{it.optString("txid").equals(pasted,true)}
            ?.optJSONArray("outputs").objects().forEach{Head(it.getString("amount")+" QBQ");Address(it.getString("address"))}
        Action("Sync wallet",false){a.engine("sync")}
    }
    shown?.let{inv->
        Panel{
            Head(coins(inv.amount)+" QBQ")
            if(inv.label.isNotEmpty())Text(inv.label,color=On)
            Tag(inv.receipt(a.wallet))
            if(inv.expires>now())Code(inv.encode()) else Warn("Request expired")
            Hint("Expires "+timeText(inv.expires))
            Address(inv.address)
            Action("Copy request",false,inv.expires>now()){a.copyPublic(inv.encode())}
        }
    }
    Head("Recent requests")
    if(invoices.isEmpty())Hint("Create your first request in Q-Pay.")
    for(inv in invoices.take(50)) Panel{
        MenuItem(coins(inv.amount)+" QBQ  ·  "+inv.label.ifBlank{inv.id.take(8)},inv.receipt(a.wallet)){
            shown=inv
        }
        Hint(timeText(inv.expires))
    }
}
@Composable fun Scanner(a:MainActivity){
    var allowed by remember { mutableStateOf(a.checkSelfPermission(Manifest.permission.CAMERA)==android.content.pm.PackageManager.PERMISSION_GRANTED) }
    val request=rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()){allowed=it}
    if(!allowed){
        Hint("Allow camera access to scan a public address or invoice. Images stay on this device.")
        Action("Allow camera"){request.launch(Manifest.permission.CAMERA)}
    }else{
        val view=remember{BarcodeView(a).apply{decoderFactory=DefaultDecoderFactory(listOf(BarcodeFormat.QR_CODE))}}
        DisposableEffect(view){
            view.decodeSingle { scan->
                val raw=scan.text.orEmpty()
                if(raw.length<=600 && (raw.startsWith("qubiqoin:")||Regex("[dt]?qbq1[a-z0-9]{59}").matches(raw))){
                    a.scanned=raw;a.open("Send")
                }else{a.open("Pay");a.notice="Scan a public QBQ address or Q-Pay request."}
            }
            val observer=androidx.lifecycle.LifecycleEventObserver { _, event ->
                when(event){
                    androidx.lifecycle.Lifecycle.Event.ON_RESUME->view.resume()
                    androidx.lifecycle.Lifecycle.Event.ON_PAUSE->view.pause()
                    else->Unit
                }
            }
            a.lifecycle.addObserver(observer)
            onDispose{a.lifecycle.removeObserver(observer);view.stopDecoding();view.pause()}
        }
        AndroidView(factory={view},modifier=Modifier.fillMaxWidth().aspectRatio(1f))
        Hint("Point the camera at the payment QR. Review all details on the next screen.")
    }
    Action("Enter manually",false){a.open("Send")}
}
@Composable fun Send(a:MainActivity){
    val split=a.page=="Q-Split"
    val rows=remember{mutableStateListOf("" to "").apply{if(split)add("" to "")}}
    var total by remember {mutableStateOf("")}
    var request by remember {mutableStateOf<Invoice?>(null)}
    var paste by remember{mutableStateOf("")}
    fun load(text:String){
        runCatching{
            if(text.startsWith("qubiqoin:")){
                val i=Invoice.parse(text,a.network);request=i;rows[0]=i.address to coins(i.amount)
            }else rows[0]=text to ""
        }.onFailure{a.notice="Invalid, expired or wrong-network invoice."}
    }
    LaunchedEffect(Unit){if(!split&&a.scanned.isNotBlank()){load(a.scanned);a.scanned=""}}
    if(!split && request==null)Panel{
        Action("Scan QR",false){a.open("Scan")}
        Entry("Paste a Q-Pay request",paste){paste=it.take(601)}
        if(paste.isNotBlank())Action("Read request",false){load(paste.trim())}
    }
    if(split)Panel{
        Entry("Total QBQ (optional)",total,decimal=true){total=it}
        Action("Divide equally",false){
            runCatching {divide(qubits(total),rows.size).forEachIndexed{i,v->rows[i]=rows[i].first to coins(v)}}
                .onFailure{a.notice="Check the total amount."}
        }
        Hint("All recipients are visible together. The fee is added separately.")
    }
    for(i in rows.indices)Panel{
        val dest=rows[i]
        if(split)Head("Recipient "+(i+1))
        if(request!=null){
            Head(dest.second+" QBQ")
            Address(dest.first)
            Hint("Unverified label · "+request!!.label)
            Hint("Expires "+timeText(request!!.expires))
            Action("Clear request",false){request=null;paste="";rows[0]="" to ""}
        }else{
            Entry("Address or name.q",dest.first){rows[i]=it to rows[i].second}
            Entry("Amount in QBQ",dest.second,decimal=true){rows[i]=rows[i].first to it}
        }
        if(split && rows.size>2)Action("Remove",false){rows.removeAt(i)}
    }
    if(split && rows.size<16)Action("Add recipient",false){rows.add("" to "")}
    if(a.mainnet)Hint("Mainnet · Real QBQ. Check every destination before signing.")
    Action("Review payment",enabled=a.ready && (a.mainnet || a.network=="devnet")){
        try{
            val recipients=JSONArray()
            for((address,value) in rows){
                val to=address.trim()
                require(to.isNotEmpty() && !to.startsWith("qubiqoin:"))
                recipients.put(json("address" to if(to.endsWith(".q",true))"@"+to.lowercase().removeSuffix(".q") else to,"amount" to coins(qubits(value))))
            }
            a.invoiceExpiry=request?.expires?:0
            if(request!=null&&a.invoiceExpiry<=now()){a.notice="This invoice expired.";return@Action}
            a.engine("review",json("recipients" to recipients,"invoiceExpires" to a.invoiceExpiry))
        }catch(_:Exception){a.notice="Check the destination and amount for each recipient."}
    }
}
@Composable fun Review(a:MainActivity){
    var password by remember{mutableStateOf("")}
    val r=a.review?:return
    var approved by remember(r.optString("reviewId")){mutableStateOf(false)}
    Panel{
        if(a.mainnet){
            Tag("MAINNET   ·   REAL QBQ")
            Hint("Verified block "+r.getLong("verifiedTip")+" · Signing on this device")
            Address(r.getString("lightNode"))
        }else Tag("DEVNET   ·   TEST COINS")
        r.getJSONArray("recipients").objects().forEach{
            Head(it.getString("amount")+" QBQ")
            if(it.optString("name").isNotBlank())Hint(it.getString("name")+".q")
            Address(it.getString("address"))
        }
        HorizontalDivider(color=Border)
        Hint("Network fee · "+r.getString("fee")+" QBQ")
        Head("Total · "+r.getString("debit")+" QBQ")
        val w=r.getJSONArray("warnings")
        for(i in 0 until w.length())Warn(w.getString(i))
        if(a.mainnet) {
            Warn("Once confirmed, this payment cannot be reversed by the wallet.")
            SwitchLine("I checked the addresses, amounts and fee",approved){approved=it}
        }
        Entry("Confirm with password",password,true){password=it}
        Action("Sign and send",enabled=password.isNotEmpty() && (approved || !a.mainnet)){
            if(a.invoiceExpiry!=0L&&a.invoiceExpiry<=now()){a.notice="Invoice expired.";return@Action}
            a.engine("send",json("reviewId" to r.getString("reviewId"),"password" to password));password=""
        }
        Action("Cancel",false){a.open("Pay")}
    }
}
