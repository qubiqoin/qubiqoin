package org.qubiqoin.mobile

import android.app.*
import android.os.Bundle
import android.os.Build
import android.media.AudioManager
import android.media.ToneGenerator
import android.view.WindowManager
import android.content.Intent
import android.content.ClipData
import android.content.ClipboardManager
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.*
import org.json.JSONObject
import java.util.concurrent.Executors

class MainActivity : ComponentActivity() {
    internal val prefs by lazy { getSharedPreferences("mobile",MODE_PRIVATE) }
    internal val bio by lazy { Biometrics(this) }
    private val worker=Executors.newSingleThreadExecutor()
    private var tone:ToneGenerator?=null
    @Volatile private var generation=0
    @Volatile private var foreground=false
    var sessionId by mutableIntStateOf(0)
    var dark by mutableStateOf(true)
    var sounds by mutableStateOf(true)
    var alerts by mutableStateOf(false)
    var wallet by mutableStateOf(JSONObject())
    var page by mutableStateOf("Wallet")
    var busy by mutableStateOf("")
    var notice by mutableStateOf("")
    var phrase by mutableStateOf("")
    var review by mutableStateOf<JSONObject?>(null)
    var invoiceExpiry=0L
    var scanned by mutableStateOf("")
    var chatToken=""
    var chatUser by mutableStateOf("")
    var linked by mutableStateOf(false)
    var node by mutableStateOf("")
    val network get()=wallet.optString("network")
    val ready get()=wallet.optBoolean("unlocked") && wallet.optBoolean("backupConfirmed")
    val mainnet get()=network=="mainnet"
    val currentNode get()=node.ifBlank { if(mainnet)"https://api.qubiqoin.com" else "" }
    var lastSync by mutableLongStateOf(0L)
    fun saveEndpoint(value:String){
        node=value
        prefs.edit().putString("node",value).apply()
        lastSync=0L
        engine("sync")
    }
    override fun onCreate(savedInstanceState: Bundle?){
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        enableEdgeToEdge()
        dark=prefs.getBoolean("dark",true)
        sounds=prefs.getBoolean("sounds",true)
        alerts=prefs.getBoolean("alerts",false)
        linked=bio.enabled()
        node=prefs.getString("node","").orEmpty()
        setContent { Mobile(this) }
        beep(1)
    }
    override fun onStart(){
        super.onStart()
        foreground=true
        // Serialize a second wipe before reopening, even if an old operation
        // was in between the dispatch check and its JNI call at onStop.
        worker.submit { NativeWallet.lock() }
        engine("status")
    }
    override fun onStop(){
        foreground=false
        lock()
        super.onStop()
    }
    override fun onDestroy(){worker.shutdownNow();tone?.release();super.onDestroy()}
    fun beep(index:Int=0){
        if(!sounds)return
        runCatching {
            val g=tone?:ToneGenerator(AudioManager.STREAM_MUSIC,12).also{tone=it}
            g.startTone(when(index){1->ToneGenerator.TONE_PROP_ACK;2->ToneGenerator.TONE_PROP_BEEP2;else->ToneGenerator.TONE_PROP_BEEP},if(index==0)36 else 125)
        }
    }
    fun lock(){
        generation++
        sessionId++
        busy="";phrase="";review=null;scanned="";notice="";lastSync=0L
        chatToken="";chatUser="";page="Wallet"
        bio.cancel()
        NativeWallet.lock()
        wallet=json("exists" to wallet.optBoolean("exists"),"unlocked" to false)
        if(foreground){beep(2);engine("status")}
    }
    fun open(next:String){
        if(next!="Review"){review=null;invoiceExpiry=0L}
        if(next!="Send")scanned=""
        notice="";page=next;beep()
    }
    fun browse(url:String){
        runCatching { startActivity(Intent(Intent.ACTION_VIEW,Uri.parse(url))) }.onFailure { notice="No browser available." }
    }
    fun copyPublic(value:String){
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("QUBIQOIN",value))
        notice="Copied to clipboard."
    }
    fun notifyEvent(title:String){
        notice=title
        if(!alerts || (Build.VERSION.SDK_INT>=33 && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)!=android.content.pm.PackageManager.PERMISSION_GRANTED))return
        val nm=getSystemService(NotificationManager::class.java)
        val channel="wallet-status"
        nm.createNotificationChannel(NotificationChannel(channel,"Wallet updates",NotificationManager.IMPORTANCE_DEFAULT))
        val notification=Notification.Builder(this,channel).setSmallIcon(R.drawable.qbq_notice)
            .setContentTitle("QUBIQOIN").setContentText(title).setVisibility(Notification.VISIBILITY_PRIVATE)
            .setContentIntent(PendingIntent.getActivity(this,0,Intent(this,MainActivity::class.java),PendingIntent.FLAG_IMMUTABLE))
            .setAutoCancel(true).build()
        nm.notify(14,notification)
    }
    fun task(label:String, work:()->JSONObject, finish:(JSONObject)->Unit) {
        if(busy.isNotEmpty() || !foreground)return
        val epoch=generation
        busy=label;notice=""
        worker.submit {
            if(!foreground || generation!=epoch)return@submit
            val result=runCatching {work()}
            if(generation!=epoch || !foreground){
                NativeWallet.lock()
                return@submit
            }
            runOnUiThread {
                if(epoch==generation && foreground){
                    busy=""
                    result.onSuccess {runCatching {finish(it)}.onFailure {notice="Unable to read this response."}}
                        .onFailure {
                            if(it is ChatExpired){chatToken="";chatUser=""}
                            notice=if(it is IllegalStateException)it.message.orEmpty().take(220)
                                   else "Cannot complete the request. Check the connection and try again."
                        }
                }
            }
        }
    }
    fun engine(op:String, args:JSONObject=JSONObject(),done:(JSONObject)->Unit={}) {
        if(op in listOf("sync","resolve","review")){
            if(currentNode.isBlank()){open("Settings");notice="Enter a devnet node URL to continue.";return}
            args.put("node",node)
        }
        val prior=wallet
        val label=when(op){
            "create","restore"->"Securing your wallet"
            "sync","review","resolve"->"Verifying chain data"
            "send"->"Signing and checking the payment"
            else->"Working locally"
        }
        task(label,{NativeWallet.call(this,op,args)}){
            val words=it.remove("phrase") as? String
            if(words!=null)phrase=words
            wallet=it
            when(op){
                "create","unlock","restore","confirmBackup"->{
                    if(op=="confirmBackup")phrase=""
                    page="Wallet"; beep(1)
                    if(ready && mainnet)engine("sync")
                }
                "newAddress"->if(alerts)notifyEvent("New receiving address created.")
                "sync"->{
                    lastSync=System.currentTimeMillis()
                    val before=prior.optJSONArray("history").objects().map { tx->tx.optString("txid") }.toSet()
                    val payment=it.optJSONArray("history").objects().any { tx->
                        tx.optString("txid") !in before && tx.optJSONArray("outputs").objects().isNotEmpty() &&
                            tx.optString("amount").toBigDecimalOrNull()?.signum()==1
                    }
                    if(prior.optLong("height",-1)>=0 && payment)notifyEvent("Incoming payment confirmed.")
                    else if(prior.optLong("height")>it.optLong("height"))notifyEvent("Network height changed. Check history.")
                    else if(!mainnet || page!="Wallet")notice="Synced to block "+it.optLong("height")
                }
                "review"->{ review=it;page="Review" }
                "send"->{
                    review=null;page="History";beep(1)
                    notifyEvent(if(it.optString("submission")=="accepted")"Submitted. Waiting for confirmation." else "Submission uncertain. Check history before retrying.")
                }
            }
            done(it)
        }
    }
}
