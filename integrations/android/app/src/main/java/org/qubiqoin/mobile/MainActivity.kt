package org.qubiqoin.mobile

import android.app.*
import android.os.Bundle
import android.os.Build
import android.os.SystemClock
import android.view.WindowManager
import android.view.MotionEvent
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
    private val chimes by lazy { Chimes(this) }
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
    var payBiometric by mutableStateOf(false)
    var showIntro by mutableStateOf(true)
    var networkIssue by mutableStateOf(false)
    var polling by mutableStateOf(false)
    var watchOk by mutableStateOf(false)
    private var openAt=0L
    private var autoPrompted=false
    private var nextWatch=0L
    val setupNetwork get()=if(prefs.getBoolean("devnet",false))"devnet" else "mainnet"
    var linked by mutableStateOf(false)
    var hintDismissed by mutableStateOf(false)
    fun dismissHint(){hintDismissed=true;prefs.edit().putBoolean("biometricHintDismissed",true).apply()}
    var node by mutableStateOf("")
    val network get()=wallet.optString("network")
    val ready get()=wallet.optBoolean("unlocked") && wallet.optBoolean("backupConfirmed")
    val mainnet get()=network=="mainnet"
    val currentNode get()=node.ifBlank { if(mainnet)"https://api.qubiqoin.com" else "" }
    var lastSync by mutableLongStateOf(0L)
    // Only the debug application can reach a local development fixture
    // over HTTP. Native HTTP clients do not inherit Android's cleartext flag.
    fun acceptsEndpoint(value:String):Boolean {
        if(value.isBlank())return true
        val uri=runCatching { java.net.URI(value) }.getOrNull()?:return false
        if(uri.host.isNullOrBlank() || uri.userInfo!=null || uri.rawQuery!=null ||
            uri.rawFragment!=null || uri.port==0 || uri.port>65535)return false
        return uri.scheme=="https" || (packageName=="org.qubiqoin.mobile.dev" &&
            uri.scheme=="http" && uri.host in setOf("127.0.0.1","10.0.2.2","localhost"))
    }
    fun saveEndpoint(value:String){
        if(!acceptsEndpoint(value) || (value.startsWith("http://") && mainnet)){
            notice="Enter an HTTPS node without credentials, query or fragment."
            return
        }
        node=value
        prefs.edit().putString("node",value).apply()
        lastSync=0L; watchOk=false; nextWatch=0L
        engine("sync")
    }
    // Cancel the whole gesture if an overlay obscures a payment, backup or
    // other wallet control, even if the overlay disappears before ACTION_UP.
    private var obscuredGesture=false
    override fun dispatchTouchEvent(event:MotionEvent):Boolean {
        if(event.actionMasked==MotionEvent.ACTION_DOWN)obscuredGesture=false
        val masks=MotionEvent.FLAG_WINDOW_IS_OBSCURED or
            (if(Build.VERSION.SDK_INT>=29)MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED else 0)
        if(!obscuredGesture && event.flags and masks != 0){
            obscuredGesture=true
            val cancel=MotionEvent.obtain(event)
            cancel.action=MotionEvent.ACTION_CANCEL
            try { super.dispatchTouchEvent(cancel) } finally { cancel.recycle() }
            notice="Touch blocked. Close apps covering the wallet and try again."
        }
        return obscuredGesture || super.dispatchTouchEvent(event)
    }
    override fun onCreate(savedInstanceState: Bundle?){
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        if(Build.VERSION.SDK_INT>=31)window.setHideOverlayWindows(true)
        enableEdgeToEdge()
        dark=prefs.getBoolean("dark",true)
        sounds=prefs.getBoolean("sounds",true)
        alerts=prefs.getBoolean("alerts",false)
        linked=bio.enabled()
        hintDismissed=prefs.getBoolean("biometricHintDismissed",false)
        payBiometric=bio.payments()
        node=prefs.getString("node","").orEmpty().takeIf(::acceptsEndpoint).orEmpty()
        setContent { Mobile(this) }
    }
    override fun onStart(){
        super.onStart()
        foreground=true
        openAt=SystemClock.elapsedRealtime()
        if(!isChangingConfigurations)beep(1)
        // Serialize a second wipe before reopening, even if an old operation
        // was in between the dispatch check and its JNI call at onStop.
        worker.submit { NativeWallet.lock() }
        engine("status")
    }
    override fun onStop(){
        if(!isChangingConfigurations && openAt!=0L)beep(2)
        foreground=false
        autoPrompted=false
        lock()
        super.onStop()
    }
    override fun onDestroy(){worker.shutdownNow();super.onDestroy()}
    fun beep(index:Int=0){
        if(sounds)chimes.play(index)
    }
    fun promptUnlock(automatic:Boolean=false) {
        if(!linked || !foreground || showIntro || bio.prompting || busy.isNotEmpty() ||
            wallet.optBoolean("unlocked") || !wallet.optBoolean("exists"))return
        if(automatic && autoPrompted)return
        autoPrompted=true
        val sid=sessionId
        bio.authenticate(Purpose.UNLOCK,"Access the wallet on this device",success={password->
            if(sid==sessionId && foreground && !wallet.optBoolean("unlocked"))
                engine("unlock",json("password" to password))
        },failure={notice=it})
    }
    fun enroll(password:String){
        val sid=sessionId
        engine("authenticate",json("password" to password)){
            if(sid==sessionId && ready && page=="Settings")
                bio.authenticate(Purpose.ENROLL,"Unlock and approve payments with separate prompts",password,{
                    linked=bio.enabled()
                    payBiometric=bio.payments()
                    notice="Biometric unlock and payment approval enabled."
                },{notice=it})
        }
    }
    fun togglePaymentAuth(enable:Boolean){
        if(!enable){bio.setPayments(false);payBiometric=false;return}
        val sid=sessionId
        bio.authenticate(Purpose.ENABLE_PAYMENTS,"Use a fresh biometric check for each payment",success={
            if(sid==sessionId && ready && page=="Settings"){
                bio.setPayments(true)
                payBiometric=bio.payments()
            }
        },failure={notice=it})
    }
    fun authorizePayment(){
        val current=review?:return
        if(!payBiometric || !ready || page!="Review" || busy.isNotEmpty())return
        val sid=sessionId
        val id=current.getString("reviewId")
        val total=current.getString("debit")
        val n=current.getJSONArray("recipients").length()
        val expires=invoiceExpiry
        bio.authenticate(Purpose.PAYMENT,"$total QBQ including fee · $n recipient"+if(n==1)"" else "s",success={password->
            if(foreground && sid==sessionId && ready && page=="Review" && review===current &&
                id==current.optString("reviewId") && payBiometric && busy.isBlank()){
                if(expires!=0L && expires<=now())notice="Invoice expired."
                else engine("send",json("reviewId" to id,"password" to password))
            }
        },failure={notice=it})
    }
    fun lock(){
        generation++
        sessionId++
        busy="";phrase="";review=null;scanned="";notice="";lastSync=0L
        polling=false;watchOk=false;networkIssue=false;nextWatch=0L;page="Wallet"
        if(foreground)autoPrompted=true
        bio.cancel()
        NativeWallet.lock()
        wallet=json("exists" to wallet.optBoolean("exists"),"unlocked" to false)
        if(foreground){beep(2);engine("status")}
    }
    fun open(next:String){
        if(next!=page)bio.cancel()
        if(next!="Review"){review=null;invoiceExpiry=0L}
        if(next!="Send")scanned=""
        if(next in setOf("History","Q-Pay","Receive","Q-Verify"))nextWatch=0L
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
        if(notice.isEmpty())notice=title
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
                            if(label=="Syncing wallet")networkIssue=true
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
            "sync"->"Syncing wallet"
            "review","resolve"->"Verifying chain data"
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
                    page="Wallet"
                    if(ready && currentNode.isNotBlank())engine("sync")
                }
                "newAddress"->if(alerts)notifyEvent("New receiving address created.")
                "sync"->{
                    synced(prior,it)
                    nextWatch=0L
                }
                "review"->{ review=it;page="Review" }
                "send"->{
                    review=null;page="History";beep(3);nextWatch=0L
                    notifyEvent(if(it.optString("submission")=="accepted")"Submitted. Waiting for confirmation." else "Submission uncertain. Check history before retrying.")
                }
            }
            done(it)
        }
    }

    private fun synced(prior:JSONObject,result:JSONObject){
        lastSync=SystemClock.elapsedRealtime()
        networkIssue=false
        val before=prior.optJSONArray("history").objects()
            .filter{it.optString("status")=="confirmed"}.map{it.optString("txid")}.toSet()
        val received=result.optJSONArray("history").objects().any { tx->
            tx.optString("status")=="confirmed" && tx.optString("txid") !in before &&
                tx.optJSONArray("outputs").objects().isNotEmpty() &&
                tx.optString("amount").toBigDecimalOrNull()?.signum()==1
        }
        if(prior.optLong("height",-1)>=0 && received){
            beep(3);notifyEvent("Incoming payment confirmed.")
        }else if(prior.optLong("height")>result.optLong("height"))notifyEvent("Network height changed. Check history.")
    }

    // Serialize native work, keep ambient refreshes out of form state, and
    // never refresh an active payment review (which would invalidate it).
    fun tick(){
        val elapsed=SystemClock.elapsedRealtime()
        if(!foreground || !ready || bio.prompting || busy.isNotEmpty() || polling ||
            page=="Review" || review!=null || currentNode.isBlank() || elapsed<nextWatch)return
        val epoch=generation
        val previous=wallet
        val endpoint=node
        val fullRefresh=lastSync==0L || elapsed-lastSync>90_000L
        polling=true
        worker.submit {
            if(generation!=epoch || !foreground)return@submit
            val watch=runCatching {NativeWallet.call(this,"watch",json("node" to endpoint))}
            val update=if(fullRefresh || watch.getOrNull()?.optBoolean("needsSync")==true){
                if(generation!=epoch || !foreground)return@submit
                runCatching {NativeWallet.call(this,"sync",json("node" to endpoint))}
            }else null
            runOnUiThread{
                if(epoch!=generation || !foreground)return@runOnUiThread
                polling=false
                nextWatch=SystemClock.elapsedRealtime()+when {
                    watch.isFailure -> 10_000L
                    page in setOf("Receive","History","Q-Pay","Q-Verify") -> 2_000L
                    else -> 5_000L
                }
                if(!ready || endpoint!=node || review!=null || wallet!==previous)return@runOnUiThread
                watchOk=watch.isSuccess
                networkIssue=watch.isFailure || update?.isFailure==true
                val result=update?.getOrNull()?:watch.getOrNull()?:return@runOnUiThread
                wallet=result
                if(update?.isSuccess==true)synced(previous,result)
                val before=previous.incoming().map{it.optString("txid")}.toSet()
                if(watchOk && result.incoming().any{it.optString("txid") !in before})
                    notifyEvent("Incoming QBQ · Waiting for confirmation.")
            }
        }
    }
}
