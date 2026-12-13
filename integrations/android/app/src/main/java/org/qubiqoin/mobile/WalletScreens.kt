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
    var main by remember {mutableStateOf(true)}
    if(!exists&&!create&&!restore){
        Hero("QUBIQOIN   /   MOBILE","Your keys.\nYour payments.","Post-quantum money. Built on qubits.")
        Panel {
            Head("A wallet on this device")
            Hint("Start with a new recovery phrase or restore one you own. Keep a handwritten backup before taking payments.")
            Action("Create wallet"){a.open("Create")}
            Action("Restore wallet",false){a.open("Restore")}
        }
        Panel {
            Tag("MAINNET   /   LIGHT WALLET")
            Hint("Connect to the QUBIQOIN node automatically. This phone checks the chain headers and signs payments locally. No full node download.")
            Hint("The node sees your IP and requests. It can withhold updates. This release has not been independently audited.")
        }
    }else if(exists){
        Hero("WALLET   /   LOCKED","Welcome back","Your encrypted wallet is stored on this device.")
        Panel{
            Entry("Wallet password",password,true){password=it}
            Action("Unlock",enabled=password.isNotEmpty()){
                a.engine("unlock",json("password" to password));password=""
            }
            if(a.linked)Action("Use biometrics",false){
                a.bio.authenticate(null,{a.engine("unlock",json("password" to it))},{a.notice=it})
            }
        }
    }else{
        Title(if(create)"Create a wallet" else "Restore your wallet")
        Panel{
            Head("Network")
            Row(horizontalArrangement=Arrangement.spacedBy(10.dp)){
                FilterChip(main,{main=true},{Text("Mainnet")})
                FilterChip(!main,{main=false},{Text("Devnet")})
            }
            if(main)Hint("Real QBQ · Light mode. Your wallet connects automatically after backup. Check the network before restoring a phrase.")
            else Hint("Devnet coins have no value. Connect your own devnet node to test payments.")
        }
        Panel{
            if(restore)Entry("Recovery phrase",phrase,true,lines=3){phrase=it}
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
    Hero("AVAILABLE   /   "+a.network.uppercase(),if(height<0)"Not synced" else w.optString("available")+" QBQ",
        when {
            height<0 && a.mainnet -> "Light wallet · Checking the network for your balance."
            height<0 -> "Sync your node to check the spendable balance."
            a.mainnet && a.lastSync==0L -> "Saved balance at block $height · Check sync status"
            else -> "Verified through block "+height
        })
    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(10.dp)){
        Box(Modifier.weight(1f)){Action("Receive"){a.open("Receive")}}
        Box(Modifier.weight(1f)){Action("Send"){a.open("Send")}}
    }
    Panel{
        Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
            Head("Portfolio");Spacer(Modifier.weight(1f)); Action("Sync",false){a.engine("sync")}
        }
        MenuItem("QUBIQOIN  ·  QBQ",if(height<0)if(a.mainnet)"Waiting for verified chain data" else "Connect a node to see your balance" else w.optString("total")+" total · "+w.optString("pending")+" pending"){a.open("Receive")}
        HorizontalDivider(color=Border)
        MenuItem("Bitcoin  ·  BTC",if(w.optString("btcAddress").isEmpty())"Available with a mainnet wallet" else "Receive and check balance"){a.open("Bitcoin")}
    }
    Panel {
        MenuItem("Q-Pay","Create a payment request"){a.open("Q-Pay")}
        HorizontalDivider(color=Border)
        MenuItem("Q-ID","Save a shareable address card"){a.open("Q-ID")}
        HorizontalDivider(color=Border)
        MenuItem("History","Review payments and confirmations"){a.open("History")}
    }
    if(a.mainnet)Panel{
        MenuItem("Light wallet", (if(a.node.isBlank())"Automatic" else "Custom") + " · " +
            runCatching{java.net.URI(a.currentNode).host}.getOrDefault("HTTPS")){a.open("Settings")}
        Hint("Only your phone signs payments. The full chain stays on the network.")
    }
    else Hint("Devnet · Test coins have no monetary value.")
}
@Composable fun PayHub(a:MainActivity){
    Hero("Q-PAY   /   REQUESTS","Scan to pay","Check the network, amount and destination before signing.")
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
        for((id,text) in listOf("Q-ID" to "Look up a name or share your card","Bitcoin" to "View the linked Bitcoin account",
            "Exchange" to "Check public test contract terms","Quick Swap" to "Compare imported test offers",
            "Refunds" to "Follow claim and refund deadlines")) MenuItem(id,text){a.open(id)}
    }
    Panel{
        MenuItem("Network","Live mainnet globe and node counts"){a.open("Network")}
        MenuItem("Q-Alert","Payment, address and network alerts"){a.open("Settings")}
        MenuItem("Settings","Node, biometrics, sounds and appearance"){a.open("Settings")}
        MenuItem("Guides","Opens qubiqoin.org and locks this wallet"){a.browse("https://qubiqoin.org/docs/")}
    }
}
@Composable fun History(a:MainActivity){
    val rows=a.wallet.optJSONArray("history").objects()
    if(rows.isEmpty())Panel{Hint("No recent transactions in your synced history.");Action("Sync wallet"){a.engine("sync")}}
    for(row in rows)Panel{
        Tag(row.optString("status").uppercase())
        Head(row.optString("amount")+" QBQ")
        Hint(row.optString("kind")+" · "+if(row.optLong("height")<0)"Waiting for a block" else "Block "+row.optLong("height"))
        Address(row.optString("txid"))
        Action("Copy transaction ID",false){a.copyPublic(row.optString("txid"))}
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
        Head(if(a.mainnet)"Light connection" else "Devnet connection")
        if(a.mainnet){
            Tag(if(a.node.isBlank())"AUTOMATIC" else "CUSTOM NODE")
            Address(a.currentNode)
            Hint("Your phone checks headers and proofs. The node can see your IP and requests and may omit data. Choose a different HTTPS node here if needed.")
        }
        Entry(if(a.mainnet)"Custom HTTPS node (optional)" else "Node URL",endpoint){endpoint=it}
        if(!a.mainnet)Hint("Use an isolated node. Android Emulator reaches the host at http://10.0.2.2:42334.")
        if(a.mainnet && (endpoint.isNotBlank() || a.node.isNotBlank()))Action("Use automatic connection",false){
            endpoint="";a.saveEndpoint("")
        }
        Action("Save and sync"){
            if(a.mainnet && endpoint.isBlank()){a.saveEndpoint("");return@Action}
            val u=runCatching{java.net.URI(endpoint.trim())}.getOrNull()
            if(u?.host==null||u.userInfo!=null||u.rawQuery!=null||u.fragment!=null||
                !(u.scheme=="https"||(u.scheme=="http"&&a.network=="devnet")))a.notice="Use a valid node URL without credentials."
            else a.saveEndpoint(endpoint.trim().trimEnd('/'))
        }
    }
    Panel {
        Head("Q-Alert")
        Hint("Notify on wallet sync, new receiving addresses and network height changes while the app is open.")
        SwitchLine("Notifications",a.alerts){
            if(it&&Build.VERSION.SDK_INT>=33)notification.launch(Manifest.permission.POST_NOTIFICATIONS)
            else{a.alerts=it;a.prefs.edit().putBoolean("alerts",it).apply()}
        }
        SwitchLine("Dark theme",a.dark){a.theme()}
        SwitchLine("Interface sounds",a.sounds){a.sounds=it;a.prefs.edit().putBoolean("sounds",it).apply();a.beep(1)}
    }
    Panel{
        Head("Biometric unlock")
        Hint("Use a supported strong biometric on this device. Sending still requires your password.")
        if(a.linked) Action("Remove biometric unlock",false){a.bio.forget();a.linked=false}
        else {
            Entry("Wallet password",password,true){password=it}
            Action("Set up biometrics",enabled=password.isNotBlank()){
                val pass=password;password=""
                a.engine("authenticate",json("password" to pass)){
                    a.bio.authenticate(pass,{a.linked=true;a.notice="Biometric unlock enabled."},{a.notice=it})
                }
            }
        }
        Hint("QUBIQOIN Mobile · 1.2.0 · Light wallet")
    }
}
