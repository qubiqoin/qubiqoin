package org.qubiqoin.mobile

import android.app.*
import android.content.Context
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.*
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONObject
import java.net.URL
import javax.net.ssl.HttpsURLConnection
import java.io.ByteArrayOutputStream

class ChatExpired:IllegalStateException("Talks session expired. Link again.")

/** No cookie jar, redirects, or persistent account tokens. URLs come from the app only. */
fun remote(url:String, body:JSONObject?=null, bearer:String=""):JSONObject {
    val c=URL(url).openConnection() as HttpsURLConnection
    require(c.url.host in setOf("qubiqoin.com","api.qubiqoin.com","blockstream.info"))
    c.connectTimeout=7000; c.readTimeout=12000; c.instanceFollowRedirects=false; c.useCaches=false
    try {
        if(bearer.isNotEmpty()){
            require(c.url.host=="qubiqoin.com" && Regex("[A-Za-z0-9_-]{43}").matches(bearer))
            c.setRequestProperty("Authorization","Bearer $bearer")
        }
        c.setRequestProperty("Accept","application/json")
        if(body!=null){
            c.requestMethod="POST"; c.doOutput=true
            c.setRequestProperty("Content-Type","application/json")
            c.outputStream.use{it.write(body.toString().toByteArray())}
        }
        val code=c.responseCode
        if(code==401 && bearer.isNotEmpty())throw ChatExpired()
        if(code !in 200..299) error(when(code) {
            401,403 -> "Access denied. Check your account and link again."
            429 -> "Please wait before trying again."
            else -> "Service rejected this request ($code)."
        })
        return c.inputStream.use { input->
            val output=ByteArrayOutputStream()
            val buf=ByteArray(8192)
            while(true){
                val size=input.read(buf)
                if(size<0)break
                check(output.size()+size<=2_000_000) {"Response too large."}
                output.write(buf,0,size)
            }
            JSONObject(output.toString("UTF-8"))
        }
    } finally {c.disconnect()}
}

class Biometrics(private val activity:Activity) {
    private val alias="qbq.mobile.unlock.v1"
    private val storage=activity.getSharedPreferences("device",Context.MODE_PRIVATE)
    private val keyStore get()=KeyStore.getInstance("AndroidKeyStore").apply{load(null)}
    private var signal:CancellationSignal?=null
    fun enabled()=storage.contains("wrapped")
    fun cancel(){signal?.cancel();signal=null}
    fun forget(){
        storage.edit().remove("wrapped").apply()
        keyStore.deleteEntry(alias)
    }
    @Suppress("DEPRECATION")
    fun authenticate(password:String?, success:(String)->Unit, failure:(String)->Unit){
        val error="Biometric unlock unavailable. Use the wallet password and check enrolled fingerprints."
        try{
            val cipher=Cipher.getInstance("AES/GCM/NoPadding")
            val payload=if(password!=null){
                forget()
                val spec=KeyGenParameterSpec.Builder(alias,KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setUserAuthenticationRequired(true).setInvalidatedByBiometricEnrollment(true).setKeySize(256)
                if(Build.VERSION.SDK_INT>=30)spec.setUserAuthenticationParameters(0,KeyProperties.AUTH_BIOMETRIC_STRONG)
                else spec.setUserAuthenticationValidityDurationSeconds(-1)
                val key=KeyGenerator.getInstance("AES","AndroidKeyStore").run { init(spec.build());generateKey() }
                cipher.init(Cipher.ENCRYPT_MODE,key)
                password.toByteArray()
            }else{
                val bytes=Base64.decode(storage.getString("wrapped",null),Base64.NO_WRAP)
                cipher.init(Cipher.DECRYPT_MODE,keyStore.getKey(alias,null),GCMParameterSpec(128,bytes.copyOfRange(0,12)))
                bytes.copyOfRange(12,bytes.size)
            }
            val token=CancellationSignal()
            signal=token
            BiometricPrompt.Builder(activity)
                .setTitle(if(password==null)"Unlock QUBIQOIN" else "Enable biometric unlock")
                .setNegativeButton("Cancel",activity.mainExecutor){_,_->payload.fill(0)}
                .build().authenticate(BiometricPrompt.CryptoObject(cipher),token,activity.mainExecutor,
                    object:BiometricPrompt.AuthenticationCallback(){
                        override fun onAuthenticationError(code:Int,msg:CharSequence){payload.fill(0); if(!token.isCanceled)failure(error)}
                        override fun onAuthenticationSucceeded(result:BiometricPrompt.AuthenticationResult){
                            if(token.isCanceled){payload.fill(0);return}
                            try {
                                val obj=requireNotNull(result.cryptoObject?.cipher)
                                val bytes=obj.doFinal(payload)
                                if(password!=null){
                                    check(obj.iv.size==12)
                                    storage.edit().putString("wrapped",Base64.encodeToString(obj.iv+bytes,Base64.NO_WRAP)).apply()
                                    success("")
                                }else success(String(bytes,Charsets.UTF_8))
                                bytes.fill(0)
                            }catch(_:Exception){failure(error)} finally {payload.fill(0)}
                        }
                    })
        }catch(_:Exception){failure(error)}
    }
}
