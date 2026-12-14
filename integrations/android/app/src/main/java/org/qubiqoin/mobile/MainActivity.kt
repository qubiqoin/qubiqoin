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
    internal val devicePrefs by lazy { getSharedPreferences("mobile", MODE_PRIVATE) }
    internal val profiles by lazy { WalletProfiles(this) }
    internal var profile by mutableStateOf(WalletProfile("legacy", "Main wallet"))
        private set
    internal val prefs get() = profiles.preferences(profile)
    internal lateinit var bio: Biometrics
    internal var profileList by mutableStateOf<List<WalletProfile>>(emptyList())
        private set
    val walletName get() = profile.name
    var profileError by mutableStateOf(false)
        private set
    var keepOpen by mutableStateOf(false)
        private set
    var unlockedIds by mutableStateOf<Set<String>>(emptySet())
        private set
    var sourceAddress by mutableStateOf("")
    var receiveAddress by mutableStateOf("")
        private set
    var labelRevision by mutableIntStateOf(0)
        private set

    private fun addressKey(address: String): String {
        val hash = java.security.MessageDigest.getInstance("SHA-256").digest(address.toByteArray())
        return android.util.Base64.encodeToString(hash,android.util.Base64.NO_WRAP)
    }
    fun addressLabel(address:String) = prefs.getString("label."+addressKey(address),"").orEmpty()
    fun saveLabel(address:String, label:String) {
        if(!ready || wallet.optJSONArray("addresses").objects().none{it.optString("address")==address})return
        val value=label.trim()
        if(value.length>40 || value.any{it.isISOControl() || it.category==CharCategory.FORMAT ||
            it.category==CharCategory.LINE_SEPARATOR || it.category==CharCategory.PARAGRAPH_SEPARATOR}){
            notice="Use up to 40 characters on one line."
            return
        }
        val key="label."+addressKey(address)
        val change=prefs.edit()
        if(value.isEmpty())change.remove(key) else change.putString(key,value)
        change.apply()
        labelRevision++
        notice=if(value.isEmpty())"Address label removed." else "Address label saved on this phone."
    }
    private fun receiveRows()=wallet.optJSONArray("addresses").objects().filter{
        !it.optBoolean("change") && !it.optBoolean("invoice") && it.optString("address").isNotBlank()
    }
    fun receiving():String {
        val wanted=receiveAddress.ifBlank {wallet.optString("address")}
        return if(wanted.isNotBlank() && receiveRows().any{it.optString("address")==wanted})wanted else ""
    }
    private fun restoreReceiving(){
        val chosen=prefs.getString("receivingKey",null)
        receiveAddress=if(chosen==null)"" else receiveRows().firstOrNull{
            addressKey(it.getString("address"))==chosen
        }?.getString("address").orEmpty()
    }
    fun useReceiving(address:String){
        if(!ready || receiveRows().none{it.optString("address")==address})return
        receiveAddress=address
        prefs.edit().putString("receivingKey",addressKey(address)).apply()
    }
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
        dark=devicePrefs.getBoolean("dark",true)
        sounds=devicePrefs.getBoolean("sounds",true)
        bio=Biometrics(this,profile)
        setContent { Mobile(this) }
    }
    private fun loadProfile(next:WalletProfile) {
        bio.cancel()
        profile=next
        bio=Biometrics(this,next)
        alerts=prefs.getBoolean("alerts",false)
        linked=bio.enabled()
        hintDismissed=prefs.getBoolean("biometricHintDismissed",false)
        payBiometric=bio.payments()
        node=prefs.getString("node","").orEmpty().takeIf(::acceptsEndpoint).orEmpty()
    }
    private fun storageError(){
        profileError=true
        clearSession()
        wallet=JSONObject()
        notice="Could not read the wallet list. Keep your files and recovery backups. Do not reinstall."
    }
    fun reloadProfiles(){
        runCatching {
            profileList=profiles.list()
            loadProfile(profiles.current() ?: profiles.first())
            profileError=false
            wallet=JSONObject()
            engine("status")
        }.onFailure {storageError()}
    }
    override fun onStart(){
        super.onStart()
        foreground=true
        openAt=SystemClock.elapsedRealtime()
        if(!isChangingConfigurations)beep(1)
        // Serialize a second wipe before reopening, even if an old operation
        // was in between the dispatch check and its JNI call at onStop.
        worker.submit { NativeWallet.lock() }
        reloadProfiles()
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
        if(page!="Wallet" || !linked || !foreground || showIntro || bio.prompting || busy.isNotEmpty() ||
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
    private fun resetView(){
        generation++
        sessionId++
        busy="";phrase="";review=null;scanned="";notice="";lastSync=0L
        polling=false;watchOk=false;networkIssue=false;nextWatch=0L;page="Wallet"
        if(foreground)autoPrompted=true
        bio.cancel()
        sourceAddress=""
        receiveAddress=""
        invoiceExpiry=0L
    }
    private fun clearSession(){
        resetView()
        keepOpen=false
        unlockedIds=emptySet()
        NativeWallet.lock()
    }
    fun lock(){
        clearSession()
        wallet=json("exists" to wallet.optBoolean("exists"),"unlocked" to false)
        if(foreground){beep(2);reloadProfiles()}
    }
    fun setKeepWallets(value:Boolean){
        if(!ready || busy.isNotEmpty())return
        if(value)keepOpen=true
        else if(unlockedIds.size>1)lock()
        else keepOpen=false
    }
    fun addWallet(name:String){
        val next=try { profiles.draft(name) }
        catch(e:IllegalArgumentException){notice=e.message.orEmpty();return}
        catch(_:Exception){storageError();return}
        switchWallet(next)
    }
    fun renameWallet(name:String){
        if(!ready || busy.isNotEmpty())return
        try {
            profile=profiles.rename(profile,name)
            profileList=profiles.list()
            notice="Wallet renamed."
        }catch(e:IllegalArgumentException){notice=e.message.orEmpty()}
        catch(_:Exception){storageError()}
    }
    internal fun switchWallet(next:WalletProfile){
        if(!foreground || busy.isNotEmpty() || page!="Wallets" || bio.prompting || review!=null ||
            (wallet.optBoolean("unlocked") && !ready))return
        if(next.id==profile.id){ open("Wallet");return }
        if(keepOpen && unlockedIds.size>=4 && next.id !in unlockedIds){
            notice="Four wallets are open. Lock all before opening another wallet."
            return
        }
        val retain=keepOpen && !next.missing
        if(retain)resetView() else clearSession()
        wallet=JSONObject()
        autoPrompted=false
        task("Switching wallets",{
            NativeWallet.call(this,if(retain)"switch" else "status",JSONObject(),next)
        }){ response->
            try {
                if(response.optBoolean("exists") && !next.missing)profiles.select(next)
                loadProfile(next)
                profileList=profiles.list()
                wallet=response
                if(ready){
                    unlockedIds=unlockedIds+next.id
                    restoreReceiving()
                    if(currentNode.isNotBlank())engine("sync")
                }else unlockedIds=unlockedIds-next.id
            }catch(_:Exception){storageError()}
        }
    }
    fun open(next:String){
        if(next=="Wallets"){
            if(!foreground || busy.isNotEmpty() || review!=null || (wallet.optBoolean("unlocked") && !ready))return
            profileList=runCatching{profiles.list()}.getOrElse{storageError();return}
        }
        if(next !in listOf("Review","Send","Q-Split","Scan"))sourceAddress=""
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
        if(notice.isEmpty() || notice in paymentNotices)notice=title
        if(!alerts || (Build.VERSION.SDK_INT>=33 && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)!=android.content.pm.PackageManager.PERMISSION_GRANTED))return
        val nm=getSystemService(NotificationManager::class.java)
        val channel="wallet-status"
        nm.createNotificationChannel(NotificationChannel(channel,"Wallet updates",NotificationManager.IMPORTANCE_DEFAULT))
        val notification=Notification.Builder(this,channel).setSmallIcon(R.drawable.qbq_notice)
            .setContentTitle("QUBIQOIN").setContentText(title).setVisibility(Notification.VISIBILITY_PRIVATE)
            .setContentIntent(PendingIntent.getActivity(this,0,Intent(this,MainActivity::class.java),PendingIntent.FLAG_IMMUTABLE))
            .setTimeoutAfter(if(title in paymentNotices)15_000L else 0L)
            .setAutoCancel(true).build()
        nm.notify(14,notification)
    }
    fun task(label:String, work:()->JSONObject, finish:(JSONObject)->Unit) {
        if(busy.isNotEmpty() || !foreground)return
        val epoch=generation
        val requestProfile=profile
        busy=label;notice=""
        worker.submit {
            if(!foreground || generation!=epoch)return@submit
            val result=runCatching {work()}
            val offline=if(result.isFailure && label=="Syncing wallet" && generation==epoch && foreground)
                runCatching {NativeWallet.call(this,"status",JSONObject(),requestProfile)}.getOrNull()
            else null
            if(generation!=epoch || !foreground){
                NativeWallet.lock()
                return@submit
            }
            runOnUiThread {
                if(epoch==generation && foreground){
                    busy=""
                    result.onSuccess {runCatching {finish(it)}.onFailure {notice="Unable to read this response."}}
                        .onFailure {
                            if(label=="Switching wallets" || label=="Opening wallet"){
                                storageError()
                                return@runOnUiThread
                            }
                            if(label=="Syncing wallet"){
                                networkIssue=true
                                watchOk=false
                                if(offline!=null)wallet=offline
                            }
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
        val target=profile
        val label=when(op){
            "status"->"Opening wallet"
            "create","restore"->"Securing your wallet"
            "sync"->"Syncing wallet"
            "review","resolve"->"Verifying chain data"
            "send"->"Signing and checking the payment"
            else->"Working locally"
        }
        task(label,{NativeWallet.call(this,op,args,target)}){
            if(op=="create" || op=="restore" || (op=="status" && it.optBoolean("exists") && !target.missing)){
                try {
                    profiles.select(target)
                    profileList=profiles.list()
                }catch(_:Exception){storageError();return@task}
            }
            val words=it.remove("phrase") as? String
            if(words!=null)phrase=words
            wallet=it
            when(op){
                "create","unlock","restore","confirmBackup"->{
                    if(op=="confirmBackup")phrase=""
                    page="Wallet"
                    if(ready){
                        unlockedIds=unlockedIds+target.id
                        restoreReceiving()
                        if(currentNode.isNotBlank())engine("sync")
                    }
                }
                "newAddress"->{
                    useReceiving(wallet.getString("address"))
                    if(alerts)notifyEvent("New receiving address created.")
                }
                "sync"->{
                    synced(prior,it)
                    nextWatch=0L
                }
                "review"->{ review=it;page="Review" }
                "send"->{
                    review=null;sourceAddress="";invoiceExpiry=0L;page="History";beep(3);nextWatch=0L
                    notifyEvent(if(it.optString("submission")=="accepted")SUBMITTED_NOTICE else "Submission uncertain. Check history before retrying.")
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
            beep(3);notifyEvent(CONFIRMED_NOTICE)
        }else if(prior.optLong("height")>result.optLong("height"))notifyEvent("Network height changed. Check history.")
    }

    // Serialize native work, keep ambient refreshes out of form state, and
    // never refresh an active payment review (which would invalidate it).
    fun tick(){
        val elapsed=SystemClock.elapsedRealtime()
        if(!foreground || !ready || bio.prompting || busy.isNotEmpty() || polling ||
            page in setOf("Review","Wallets") || review!=null || currentNode.isBlank() || elapsed<nextWatch)return
        val epoch=generation
        val previous=wallet
        val target=profile
        val endpoint=node
        val fullRefresh=lastSync==0L || elapsed-lastSync>90_000L
        polling=true
        worker.submit {
            if(generation!=epoch || !foreground)return@submit
            val watch=runCatching {NativeWallet.call(this,"watch",json("node" to endpoint),target)}
            val update=if(fullRefresh || watch.getOrNull()?.optBoolean("needsSync")==true){
                if(generation!=epoch || !foreground)return@submit
                runCatching {NativeWallet.call(this,"sync",json("node" to endpoint),target)}
            }else null
            // The native wallet discards its change allowlist before network I/O.
            // Refresh every address from that state even when the relay fails.
            val snapshot=(update?:watch).getOrElse {
                if(generation!=epoch || !foreground)return@submit
                runCatching { NativeWallet.call(this,"status",JSONObject(),target) }.getOrNull()
            }
            runOnUiThread{
                if(epoch!=generation || !foreground)return@runOnUiThread
                polling=false
                // Do not add the network round trip to the foreground interval.
                // One native watch at a time, with backoff after any failed sync.
                nextWatch=when {
                    watch.isFailure || update?.isFailure==true -> SystemClock.elapsedRealtime()+10_000L
                    page in setOf("Addresses","Receive","History","Q-Pay","Q-Verify") -> elapsed+1_000L
                    page=="Wallet" -> elapsed+2_000L
                    else -> elapsed+5_000L
                }
                if(!ready || endpoint!=node || review!=null || wallet!==previous)return@runOnUiThread
                watchOk=watch.isSuccess
                networkIssue=watch.isFailure || update?.isFailure==true
                val result=snapshot?:return@runOnUiThread
                wallet=result
                if(update?.isSuccess==true)synced(previous,result)
                val before=previous.incoming().map{it.optString("txid")}.toSet()
                if(watchOk && result.incoming().any{it.optString("txid") !in before})
                    notifyEvent(INCOMING_NOTICE)
            }
        }
    }
}
