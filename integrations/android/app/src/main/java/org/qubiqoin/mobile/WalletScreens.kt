package org.qubiqoin.mobile

import android.Manifest
import kotlin.random.asKotlinRandom
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.*
import androidx.compose.ui.text.font.FontWeight
import org.json.JSONObject

@Composable fun Welcome(a:MainActivity){
    val exists=a.wallet.optBoolean("exists")
    val create=a.page=="Create"
    val restore=a.page=="Restore"
    var password by remember {mutableStateOf("")}
    var repeat by remember {mutableStateOf("")}
    var phrase by remember {mutableStateOf("")}
    val main=a.setupNetwork=="mainnet"
    if(!exists && a.page=="Settings"){
        var dev by remember {mutableStateOf(!main)}
        Title("Settings")
        Panel{
            Head("Advanced")
            SwitchLine("Devnet",dev){
                dev=it
                a.prefs.edit().putBoolean("devnet",it).apply()
            }
            if(dev)Warn("Test coins only. This setting applies to the next wallet you create or restore.")
            else Hint("Mainnet is active. You can use the wallet without a local node.")
            Hint("A wallet keeps its original network. Check the network before restoring an existing backup.")
            Action("Done"){a.open("Wallet")}
        }
    }else if(!exists&&!create&&!restore){
        if(a.profileList.isNotEmpty()){
            Title(a.walletName)
            Action("Back to wallets",false){a.open("Wallets")}
        } else Hero("QBQ   /   LIGHT WALLET","Your keys.\nYour payments.","Two post-quantum signatures per spend.")
        Panel {
            Head("Get started")
            Hint("Keep a handwritten backup of your recovery phrase before you receive funds.")
            Action("Create wallet"){a.open("Create")}
            Action("Restore wallet",false){a.open("Restore")}
        }
        Panel {
            Tag(if(main)"QUBIQOIN   /   MAINNET" else "TEST NETWORK")
            if(!main)Warn("Test network enabled in Settings. Use test coins only.")
            Hint("Your phone checks block headers and signs locally. A public node supplies chain data.")
            Hint("The node sees your IP and sync requests. Approved payments are public. Read Privacy for details. This release has not been independently audited.")
        }
        Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
            Action("Settings",false){a.open("Settings")}
            Action("Privacy",false){a.browse("https://qubiqoin.org/privacy/#android")}
        }
    }else if(exists){
        WalletStrip(a)
        if(a.wallet.optBoolean("missing")){
            Warn("Wallet file missing. Switch wallets or restore a backup into a new wallet. Keep your existing files.")
            return
        }
        Hero("LOCKED","Welcome back","Your wallet is encrypted on this device.")
        Panel{
            if(a.linked)Action("Unlock with biometrics"){a.promptUnlock()}
            Entry("Wallet password",password,true){password=it}
            Action("Unlock",primary=!a.linked,enabled=password.isNotEmpty()){
                a.engine("unlock",json("password" to password));password=""
            }

        }
    }else{
        Title(if(create)"Create a wallet" else "Restore your wallet")
        Head(a.walletName)
        if(!main)Warn("Test network enabled in Settings. Only test coins can be used here.")
        else Hint("Mainnet · Your phone signs payments locally.")
        Panel{
            if(restore){
                Hint("Use a different backup for each wallet. Use Switch to reopen a wallet already on this phone.")
                Entry("Recovery phrase",phrase,true,lines=3){phrase=it}
            }
            Entry("New password",password,true){password=it}
            Entry("Repeat password",repeat,true){repeat=it}
            Hint("Use a unique passphrase with at least 16 characters. There is no password reset.")
            Action(if(create)"Generate recovery phrase" else "Restore wallet",enabled=password.isNotEmpty()&&repeat.isNotEmpty()&&(!restore||phrase.isNotBlank())){
                when {
                    password!=repeat->a.notice="Passwords do not match."
                    password.length<16->a.notice="Use at least 16 characters."
                    else->{
                        val args=json("password" to password,"network" to if(main)"mainnet" else "devnet")
                        if(restore)args.put("phrase",phrase.trim())
                        a.engine(if(create)"create" else "restore",args)
                        password="";repeat="";phrase=""
                    }
                }
            }
        }
    }
}

@Composable fun Backup(a:MainActivity){
    var password by remember{mutableStateOf("")}
    var check by remember{mutableStateOf(false)}
    Title("Back up your wallet")
    Head(a.walletName)
    Warn("Write the words in order on paper. Anyone with them can spend your coins. Never share them, even with support.")
    if(a.phrase.isBlank()) {
        Panel {
            Entry("Wallet password",password,true){password=it}
            Action("Reveal recovery words",enabled=password.isNotEmpty()){
                a.engine("reveal",json("password" to password));password=""
            }
        }
        return
    }
    val words=a.phrase.split(" ")
    if(!check) {
        Panel {
            words.chunked(2).forEachIndexed {i,row->
                Row(Modifier.fillMaxWidth()){
                    row.forEachIndexed { j,w->
                        Text((i*2+j+1).toString().padStart(2,'0')+"   "+w,Modifier.weight(1f),color=On,fontSize=15.sp)
                    }
                }
            }
        }
        Action("Check my backup"){check=true}
    }else{
        val positions=remember{ words.indices.shuffled(java.security.SecureRandom().asKotlinRandom()).take(3).sorted() }
        val replies=remember{mutableStateListOf("","","")}
        Panel {
            Hint("Check your paper copy. Enter the three requested words.")
            positions.forEachIndexed{i,p->Entry("Word "+(p+1),replies[i],true){replies[i]=it}}
            Action("Confirm backup"){
                if(positions.indices.all{words[positions[it]]==replies[it].trim()})a.engine("confirmBackup")
                else a.notice="Check the word numbers and try again."
            }
            Action("Show words again",false){check=false}
        }
    }
}
@Composable fun Home(a:MainActivity){
    val w=a.wallet
    val height=w.optLong("height",-1)
    val incoming=w.incoming()
    val freshness=when {
        a.networkIssue -> "Connection interrupted · Retrying automatically"
        height<0 -> if(a.currentNode.isBlank())"Set your node in Settings" else "Checking the network…"
        a.lastSync==0L -> "Saved balance at block $height · Updating…"
        else -> "Verified through block $height"
    }
    WalletStrip(a)
    val available=w.optString("available").toBigDecimalOrNull()?.stripTrailingZeros()?.toPlainString()
    Hero("AVAILABLE   /   "+a.network.uppercase(),if(height<0 || available==null)"— QBQ" else "$available QBQ",freshness)
    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(10.dp)){
        for(destination in listOf("Receive","Send")){
            val send=destination=="Send"
            Button(
                onClick={a.open(destination)},enabled=a.busy.isEmpty(),
                modifier=Modifier.weight(1f).heightIn(min=49.dp),
                shape=RoundedCornerShape(14.dp),
                border=if(send)null else BorderStroke(1.dp,Border),
                colors=ButtonDefaults.buttonColors(
                    containerColor=if(send)SignalButton else MaterialTheme.colorScheme.surface,
                    contentColor=if(send)Color.White else On
                ),contentPadding=PaddingValues(horizontal=9.dp,vertical=10.dp)
            ){
                val color=LocalContentColor.current
                Canvas(Modifier.size(18.dp)){
                    val start=Offset(size.width*.17f,size.height*.83f)
                    val end=Offset(size.width*.83f,size.height*.17f)
                    val corner=if(send)end else start
                    val direction=if(send)1f else -1f
                    val width=2.dp.toPx()
                    drawLine(color,start,end,width)
                    drawLine(color,corner,corner.copy(x=corner.x-direction*size.width*.49f),width)
                    drawLine(color,corner,corner.copy(y=corner.y+direction*size.height*.49f),width)
                }
                Spacer(Modifier.width(8.dp))
                Text(destination,fontWeight=display,fontSize=15.sp)
            }
        }
    }
    Row(Modifier.fillMaxWidth().clip(round).background(MaterialTheme.colorScheme.surface)
        .border(1.dp,Border,round).padding(horizontal=16.dp,vertical=4.dp)){
        val n=w.optJSONArray("addresses").objects()
        MenuItem("My addresses",n.size.toString()+" saved · "+n.count{
            it.optString("available").toBigDecimalOrNull()?.signum()==1
        }+" funded"){a.open("Addresses")}
    }
    if(w.optString("pendingChange").toBigDecimalOrNull()?.signum()==1)Panel{
        Head("Your change")
        Hint(w.optString("confirmedAvailable")+" QBQ from confirmed funds")
        Text("+"+w.optString("spendableChange")+" QBQ available from change",color=Accent,fontWeight=display)
        if(w.optString("pendingChange")!=w.optString("spendableChange"))
            Hint(w.optString("pendingChange")+" QBQ total change. Some is waiting for a node check or a block.")
        Hint("Available already includes eligible change. A new payment can depend on an earlier one.")
    }
    if(incoming.isNotEmpty())Panel {
        Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
            Head("Incoming");Spacer(Modifier.weight(1f))
            Tag(when{
                !a.watchOk && a.networkIssue -> "OFFLINE"
                !a.watchOk -> "CHECKING"
                !w.optBoolean("poolComplete") -> "PARTIAL"
                else -> "PENDING"
            })
        }
        Text("+"+incoming.totalReceived()+" QBQ",color=Accent,fontWeight=display,fontSize=25.sp)
        Hint(if(a.watchOk)"Waiting for confirmation. These funds are not available to spend."
             else "Last seen before disconnect. Reconnecting to check confirmation.")
        MenuItem("View payments",incoming.size.toString()+" incoming"){a.open("History")}
    }
    if(!a.linked && !a.hintDismissed)Panel{
        Head("Use biometrics")
        Hint("Unlock and confirm each payment with a fingerprint or another strong biometric.")
        Row(verticalAlignment=Alignment.CenterVertically){
            Action("Set up",false){a.open("Settings")}
            TextButton(onClick={a.dismissHint()}){Text("Later")}
        }
    }
    Panel{
        MenuItem("History","Payments and confirmations"){a.open("History")}
        HorizontalDivider(color=Border)
        MenuItem("Q-Pay","Share a QR code with an amount"){a.open("Q-Pay")}
        HorizontalDivider(color=Border)
        MenuItem("Q-ID","Save a shareable address card"){a.open("Q-ID")}
    }
    Panel{
        Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
            Head("Balance");Spacer(Modifier.weight(1f)); Action("Sync",false){a.engine("sync")}
        }
        Hint(if(height<0)"Waiting for chain data" else w.optString("total")+" QBQ total"+
            if(w.optString("pending").toBigDecimalOrNull()?.signum()==1)" · "+w.optString("pending")+" unconfirmed" else "")
        MenuItem("Light wallet",if(a.mainnet && a.node.isBlank())"Automatic · api.qubiqoin.com" else a.currentNode.ifBlank{"Choose a node"}){a.open("Settings")}
        if(!a.mainnet)Warn("Test coins have no monetary value.")
    }
}
@Composable fun PayHub(a:MainActivity){
    Hero("PAYMENTS","Scan to pay","Check the network, amount and recipient before signing.")
    Action("Scan a QR code"){a.open("Scan")}
    Panel {
        for((id,desc) in listOf("Send" to "Pay an address or Q-ID","Q-Pay" to "Request an exact amount with an expiry",
            "Q-Split" to "Divide a total across recipients","Q-Verify" to "Match receipts to wallet outputs",
            "Receive" to "Show your receiving address")){
            MenuItem(id,desc){a.open(id)}
        }
    }
}
@Composable fun More(a:MainActivity){
    Panel{
        MenuItem("Wallets",a.walletName+" · Add, rename or switch"){a.open("Wallets")}
        MenuItem("My addresses","Balances, labels and payment sources"){a.open("Addresses")}
    }
    Panel{
        MenuItem("Settings","Biometric security, sounds and appearance"){a.open("Settings")}
        MenuItem("Q-ID","Look up a name or share your card"){a.open("Q-ID")}
        MenuItem("Q-Alert","Incoming, confirmed and address alerts"){a.open("Settings")}
        MenuItem("History","Transfers and confirmations"){a.open("History")}
    }
    Panel{
        MenuItem("DNA network","Live nodes and countries"){a.open("Network")}
        MenuItem("News","Open qubiqoin.com in your browser"){a.browse("https://qubiqoin.com/news/")}
        MenuItem("Privacy","Read the mobile privacy notice in your browser"){a.browse("https://qubiqoin.org/privacy/#android")}
    }
}
@Composable fun SwitchLine(title:String,checked:Boolean,set:(Boolean)->Unit){
    Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){Text(title,Modifier.weight(1f),color=On);Switch(checked,set)}
}
@Composable fun Settings(a:MainActivity){
    var endpoint by remember{mutableStateOf(a.node)}
    var password by remember{mutableStateOf("")}
    val notification=rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()){granted->
        a.alerts=granted;a.prefs.edit().putBoolean("alerts",granted).apply()
    }
    Panel{
        Head("Biometric security")
        if(a.linked){
            Tag("UNLOCK ENABLED")
            SwitchLine("Approve payments",a.payBiometric){a.togglePaymentAuth(it)}
            Hint("Each transfer requires a separate check after you review it. You can still use your wallet password.")
            Action("Remove biometrics",false){
                a.bio.forget();a.linked=false;a.payBiometric=false
                a.notice="Biometrics removed."
            }
        }else {
            Hint("Enable biometric unlock and payment approval on this phone. Strong biometrics enrolled on this device can authorize payments. Keep your password for recovery.")
            Entry("Wallet password",password,true){password=it}
            Action("Set up biometrics",enabled=password.isNotBlank()){
                val pass=password;password="";a.enroll(pass)
            }
        }
    }
    Panel{
        Head(if(a.mainnet)"Light connection" else "Devnet connection")
        if(a.mainnet){
            Tag(if(a.node.isBlank())"AUTOMATIC" else "CUSTOM NODE")
            Address(a.currentNode)
            Hint("Your phone checks headers and proofs. The node can see your IP and requests and may omit data. Choose a different HTTPS node here if needed.")
        }
        Entry(if(a.mainnet)"Custom HTTPS node (optional)" else "Node URL",endpoint){endpoint=it}
        if(!a.mainnet)Hint("Use an isolated devnet node with HTTPS. Keep credentials out of the URL.")
        if(a.mainnet && (endpoint.isNotBlank() || a.node.isNotBlank()))Action("Use automatic connection",false){
            endpoint="";a.saveEndpoint("")
        }
        Action("Save and sync"){
            if(a.mainnet && endpoint.isBlank()){a.saveEndpoint("");return@Action}
            if(endpoint.isBlank())a.notice="Enter the HTTPS address of your devnet node."
            else a.saveEndpoint(endpoint.trim().trimEnd('/'))
        }
    }
    Panel {
        Head("Notifications")
        Hint("Get alerts for incoming payments, confirmations and new receiving addresses while the wallet is open. Notifications can appear on the lock screen.")
        SwitchLine("Notifications",a.alerts){
            if(it&&Build.VERSION.SDK_INT>=33)notification.launch(Manifest.permission.POST_NOTIFICATIONS)
            else{a.alerts=it;a.prefs.edit().putBoolean("alerts",it).apply()}
        }
        SwitchLine("Dark theme",a.dark){a.theme()}
        SwitchLine("Interface sounds",a.sounds){a.sounds=it;a.devicePrefs.edit().putBoolean("sounds",it).apply();a.beep(1)}
    }
    Panel {
        Head("Advanced")
        Hint(if(a.mainnet)"Mainnet · Devnet is available in Settings before creating a separate test wallet."
             else "Devnet · This test wallet is separate from mainnet.")
        Hint("QCoin · "+a.packageManager.getPackageInfo(a.packageName,0).versionName)
        Action("Privacy",false){a.browse("https://qubiqoin.org/privacy/#android")}
    }
}
