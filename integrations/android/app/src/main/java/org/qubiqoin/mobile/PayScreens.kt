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
import androidx.compose.ui.graphics.toArgb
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
fun qr(data:String,size:Int=672,dark:Boolean=false):Bitmap {
    val matrix=MultiFormatWriter().encode(data,BarcodeFormat.QR_CODE,size,size,mapOf(EncodeHintType.MARGIN to 4))
    val foreground=if(dark)NightBase.toArgb() else 0xff031b15.toInt()
    val colors=IntArray(size*size) { if(matrix[it%size,it/size])foreground else -1 }
    return Bitmap.createBitmap(colors,size,size,Bitmap.Config.ARGB_8888)
}
@Composable fun Code(data:String){
    val dark=Night
    val image=remember(data,dark){qr(data,dark=dark).asImageBitmap()}
    Box(Modifier.fillMaxWidth(),contentAlignment=Alignment.Center){
        Image(image,"Payment QR",Modifier.widthIn(max=250.dp).aspectRatio(1f).background(Color.White,RoundedCornerShape(15.dp)).padding(6.dp))
    }
}
fun card(output:java.io.OutputStream,network:String,name:String,address:String,dark:Boolean){
    val bitmap=Bitmap.createBitmap(1200,700,Bitmap.Config.ARGB_8888)
    val canvas=Canvas(bitmap)
    canvas.drawColor(if(dark)NightPanel.toArgb() else 0xff08271f.toInt())
    val accent=if(dark)Mint.toArgb() else 0xff60e7ca.toInt()
    val paint=Paint(Paint.ANTI_ALIAS_FLAG)
    paint.color=accent;paint.typeface=Typeface.DEFAULT_BOLD;paint.textSize=32f
    canvas.drawText("QUBIQOIN     /     Q-ID",58f,88f,paint)
    paint.color=-1;paint.textSize=52f
    val title=name.ifBlank{"Receiving card"}
    while(paint.measureText(title)>610f)paint.textSize-=1f
    canvas.drawText(title,58f,225f,paint)
    paint.textSize=29f;paint.color=accent
    canvas.drawText(network.uppercase()+"   ·   QBQ",58f,285f,paint)
    paint.color=-1;paint.typeface=Typeface.MONOSPACE;paint.textSize=27f
    address.chunked(32).forEachIndexed{i,line->canvas.drawText(line,58f,388f+43*i,paint)}
    canvas.drawBitmap(qr(address,426,dark),714f,120f,null)
    paint.textSize=23f
    canvas.drawText("Verify the full address and current Q-ID before paying.",58f,632f,paint)
    check(bitmap.compress(Bitmap.CompressFormat.PNG,100,output))
}
@Composable fun Receive(a:MainActivity,page:String){
    val address=a.receiving()
    if(address.isBlank()){
        Panel {
            Head(a.walletName)
            Warn("No receiving address is available. Choose a receiving address for this wallet.")
            Action("Address book"){a.open("Addresses")}
        }
        return
    }
    val label=a.addressLabel(address)
    var query by remember {mutableStateOf("")}
    var match by remember(address){mutableStateOf("")}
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
            resolver.openOutputStream(uri)?.use{card(it,a.network,match,address,a.dark)}?:error("Storage unavailable")
            values.clear()
            values.put(MediaStore.Images.Media.IS_PENDING,0)
            check(resolver.update(uri,values,null,null)==1)
        }.onSuccess {a.notice="Public receiving card saved in Pictures."}
            .onFailure {runCatching{resolver.delete(uri,null,null)};a.notice="Could not save the card."}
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
        Tag(a.network.uppercase()+"   ·   QBQ")
        Head(a.walletName)
        if(label.isNotBlank())Hint(label)
        if(match.isNotEmpty()) Head(match)
        Code(address)
        Address(address)
        Action("Copy address"){a.copyPublic(address)}
        Action("Address book",false){a.open("Addresses")}
        if(page=="Receive")Action("New address",false){a.engine("newAddress")}
        if(page=="Q-ID"){
            Hint("The QR code holds your public address only. Sharing reveals this address. Names may change.")
            Action("Save PNG card",false){export()}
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
    val history=a.wallet.timeline()
    if(a.page=="Q-Pay")Panel{
        Head(a.walletName)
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
                // Validate the form locally. Each actual invoice needs a
                // dedicated output address so it can be matched unambiguously.
                val check=Invoice(a.receiving(),units,end,label.trim())
                a.engine("invoiceAddress"){w->
                    val inv=check.copy(address=w.getString("invoiceAddress"))
                    saved=(listOf(inv)+invoices).take(200).joinToString("\n"){it.encode()}
                    a.prefs.edit().putString(key,saved).apply()
                    shown=inv;label="";amount=""
                }
            }catch(e:Exception){a.notice=e.message?.take(120)?:"Check the request fields."}
        }
    }else Panel{
        Head(a.walletName)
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
                if(!Regex("[a-fA-F0-9]{64}").matches(raw)){a.notice="Enter a transaction ID of 64 hexadecimal characters.";return@Action}
                pasted=raw
                val tx=history.firstOrNull { it.optString("txid").equals(raw,true) }
                a.notice=when{
                    tx==null->"No match in recent wallet history."
                    tx.optString("status")!="confirmed" || tx.optLong("height",-1) !in 0..a.wallet.optLong("height",-1)->"Seen only. No confirmation."
                    tx.optString("kind")!="received"->"This is not a confirmed incoming payment. Check your history."
                    tx.optJSONArray("outputs").objects().isEmpty()->"Known transaction. No retained payment output to this wallet."
                    else->"Confirmed at block "+tx.getLong("height")+". Match the exact address and amount below."
                }
            }
        }
        if(pasted.length==64)history.firstOrNull{it.optString("txid").equals(pasted,true)}
            ?.takeIf { it.optString("kind")=="received" && it.optString("status")=="confirmed" &&
                it.optLong("height",-1) in 0..a.wallet.optLong("height",-1) }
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
    var feeTier by remember{mutableStateOf("economy")}
    var bulk by remember{mutableStateOf(false)}
    var list by remember{mutableStateOf("")}
    var overflow by remember{mutableStateOf(false)}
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
    val funded=FundingAddress(a)
    if(!split && request==null)Panel{
        Action("Scan QR",false){a.open("Scan")}
        Entry("Paste a Q-Pay request",paste){paste=it.take(601)}
        if(paste.isNotBlank())Action("Read request",false){load(paste.trim())}
    }
    if(split)Panel{
        SwitchLine("Paste a batch",bulk){bulk=it}
        if(bulk){
            Hint("Use one destination and amount per line, separated by a comma or space. Up to 1,000 different addresses or 32 Q-ID names. All outputs share one transaction and fee.")
            Entry("Address, amount",list,lines=5){
                overflow=it.length>128_000
                list=if(overflow)"" else it
            }
            if(overflow)Warn("List too long. No rows were imported.")
            if(list.isNotBlank())Hint(list.lineSequence().count{it.isNotBlank()}.toString()+" rows · Check the resolved addresses on the next screen.")
        }
    }
    if(split&&!bulk)Panel{
        Entry("Total QBQ (optional)",total,decimal=true){total=it}
        Action("Divide equally",false){
            runCatching {divide(qubits(total),rows.size).forEachIndexed{i,v->rows[i]=rows[i].first to coins(v)}}
                .onFailure{a.notice="Check the total amount."}
        }
        Hint("All recipients are visible together. The fee is added separately.")
    }
    if(!bulk)for(i in rows.indices)Panel{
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
    if(split && !bulk && rows.size<16)Action("Add recipient",false){rows.add("" to "")}
    NetworkFee(feeTier){feeTier=it}
    if(a.mainnet)Hint("Mainnet · Real QBQ. Check every destination before signing.")
    Action("Review payment",enabled=funded && a.ready && (a.mainnet || a.network=="devnet")){
        try{
            val recipients=JSONArray()
            val payments=if(bulk)runCatching{parseBatch(list)}.getOrElse{
                a.notice=it.message?:"Check each row."
                return@Action
            }else rows
            for((address,value) in payments){
                val to=address.trim()
                require(to.isNotEmpty() && !to.startsWith("qubiqoin:"))
                recipients.put(json("address" to if(to.endsWith(".q",true))"@"+to.lowercase().removeSuffix(".q") else to,"amount" to coins(qubits(value))))
            }
            a.invoiceExpiry=request?.expires?:0
            if(request!=null&&a.invoiceExpiry<=now()){a.notice="This invoice expired.";return@Action}
            a.engine("review",json("sourceAddress" to a.sourceAddress,"recipients" to recipients,
                "invoiceExpires" to a.invoiceExpiry,"feeTier" to feeTier))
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
        val sourceChecked=ReviewFunding(a,r)
        HorizontalDivider(color=Border)
        val reviewed=RecipientPages(r.getString("reviewId"),r.getJSONArray("recipients").objects())
        if(!reviewed)Warn("Open all recipient pages before approving this batch.")
        HorizontalDivider(color=Border)
        if(r.optBoolean("usesPendingChange"))Warn("Uses change from an earlier payment. If that payment is dropped or replaced, this one may also fail.")
        if(r.has("feeTier")) {
            Tag(r.getString("feeTier").uppercase(java.util.Locale.ROOT))
            val rate = r.getLong("feeRate")
            Hint("$rate "+(if(rate==1L)"qubit" else "qubits")+" per 1,000 bytes · "+r.getLong("bytes")+" bytes")
            if(rate<1000) Hint("Only upgraded nodes can relay this payment. Wait for a block before treating it as complete.")
        }
        Hint("Network fee · "+r.getString("fee")+" QBQ")
        if(r.has("feeRemainder"))Warn("Includes "+r.getString("feeRemainder")+" QBQ too small to return as change.")
        if(r.has("sent")) {
            val n = qubits(r.getString("sent"))
            val cost = qubits(r.getString("fee"))
            if(n>0) {
                val share = feeShare(cost,n)
                if(cost * 100 >= n) Warn("Fee · $share of the payment") else Hint("Fee · $share of the payment")
            }
        }
        Head("Total · "+r.getString("debit")+" QBQ")
        val w=r.getJSONArray("warnings")
        for(i in 0 until w.length())Warn(w.getString(i))
        if(a.mainnet) {
            Warn("Approval sends this signed payment to your node. Addresses and amounts are public. A confirmed payment cannot be reversed by the wallet.")
            SwitchLine("I checked the addresses, amounts and fee",approved){approved=it}
        }
        val allowed=sourceChecked && reviewed && (approved || !a.mainnet)
        var fallback by remember(r.optString("reviewId")) {mutableStateOf(false)}
        if(a.payBiometric && !fallback){
            Action("Approve with biometrics",enabled=allowed){
                if(a.invoiceExpiry!=0L&&a.invoiceExpiry<=now()){a.notice="Invoice expired.";return@Action}
                a.authorizePayment()
            }
            Action("Use wallet password",false){fallback=true}
        }else{
            Entry("Confirm with password",password,true){password=it}
            Action("Sign and send",enabled=password.isNotEmpty() && allowed){
                if(a.invoiceExpiry!=0L&&a.invoiceExpiry<=now()){a.notice="Invoice expired.";return@Action}
                a.engine("send",json("reviewId" to r.getString("reviewId"),"password" to password));password=""
            }
            if(a.payBiometric)Action("Use biometrics",false){password="";fallback=false}
        }
        Action("Cancel",false){a.open("Pay")}
    }
}
