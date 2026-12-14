package org.qubiqoin.mobile

import android.app.Activity
import android.content.Context
import android.hardware.biometrics.BiometricPrompt
import android.hardware.biometrics.BiometricManager
import android.os.Build
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONObject
import java.net.URL
import javax.net.ssl.HttpsURLConnection
import java.io.ByteArrayOutputStream

/** The globe uses a public, aggregate view without a wallet address. */
fun networkReport(): JSONObject {
    val c=URL("https://api.qubiqoin.com/v1/netmap").openConnection() as HttpsURLConnection
    c.connectTimeout=7000; c.readTimeout=12000; c.instanceFollowRedirects=false; c.useCaches=false
    try {
        c.setRequestProperty("Accept","application/json")
        check(c.responseCode==200)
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

enum class Purpose(val title:String) {
    ENROLL("Enable biometric security"),
    UNLOCK("Unlock QUBIQOIN"),
    PAYMENT("Approve QBQ payment"),
    ENABLE_PAYMENTS("Enable biometric payments")
}

/** One Keystore operation per prompt. Never retain an unlocked cipher. */
class Biometrics(private val activity:Activity, private val profile:WalletProfile=WalletProfile.original) {
    // Preserve existing 1.2.0 enrollments. Payment approval requires separate opt-in.
    private val profiles=WalletProfiles(activity)
    private val alias=profile.keyAlias
    private val storage=activity.getSharedPreferences(profile.deviceName,Context.MODE_PRIVATE)
    private val keyStore get()=KeyStore.getInstance("AndroidKeyStore").apply{load(null)}
    private var signal:CancellationSignal?=null
    private var input:ByteArray?=null
    val prompting get()=signal!=null
    private fun available()=!profile.missing && runCatching { profiles.present(profile) }.getOrDefault(false)
    fun enabled()=available() && storage.contains("wrapped")
    fun payments()=enabled() && storage.getBoolean("payments",false)
    fun setPayments(value:Boolean){storage.edit().putBoolean("payments",value && enabled()).apply()}
    fun cancel(){
        val token=signal
        signal=null
        input?.fill(0); input=null
        token?.cancel()
    }
    fun forget(){
        cancel()
        storage.edit().remove("wrapped").remove("payments").apply()
        runCatching{keyStore.deleteEntry(alias)}
    }

    @Suppress("DEPRECATION")
    fun authenticate(purpose:Purpose, detail:String, password:String?=null,
                     success:(String)->Unit, failure:(String)->Unit) {
        if(prompting)return
        val enrolling=purpose==Purpose.ENROLL
        val failed="Strong biometrics unavailable. Use your wallet password or check your device’s biometric settings."
        if(!available() || enrolling!=(password!=null) || (!enrolling && !enabled()) ||
            (purpose==Purpose.PAYMENT && !payments())){failure(failed);return}
        if(Build.VERSION.SDK_INT>=30){
            val manager=activity.getSystemService(BiometricManager::class.java)
            if(manager.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG)!=BiometricManager.BIOMETRIC_SUCCESS){
                failure(failed);return
            }
        }
        val token=CancellationSignal()
        fun abort(message:String){
            if(signal!==token)return
            cancel()
            failure(message)
        }
        signal=token
        try{
            val cipher=Cipher.getInstance("AES/GCM/NoPadding")
            val payload=if(enrolling){
                check(!enabled())
                val spec=KeyGenParameterSpec.Builder(alias,KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setUserAuthenticationRequired(true).setInvalidatedByBiometricEnrollment(true).setKeySize(256)
                if(Build.VERSION.SDK_INT>=30)spec.setUserAuthenticationParameters(0,KeyProperties.AUTH_BIOMETRIC_STRONG)
                else spec.setUserAuthenticationValidityDurationSeconds(-1)
                val key=KeyGenerator.getInstance("AES","AndroidKeyStore").run { init(spec.build());generateKey() }
                cipher.init(Cipher.ENCRYPT_MODE,key)
                requireNotNull(password).toByteArray()
            }else{
                val bytes=Base64.decode(storage.getString("wrapped",null),Base64.NO_WRAP)
                check(bytes.size>=28)
                cipher.init(Cipher.DECRYPT_MODE,keyStore.getKey(alias,null),GCMParameterSpec(128,bytes.copyOfRange(0,12)))
                bytes.copyOfRange(12,bytes.size)
            }
            input=payload
            val prompt=BiometricPrompt.Builder(activity)
                .setTitle(purpose.title)
                .setSubtitle(detail)
                .setNegativeButton("Cancel",activity.mainExecutor){_,_->abort("Authentication cancelled.")}
            if(Build.VERSION.SDK_INT>=29)prompt.setConfirmationRequired(true)
            if(Build.VERSION.SDK_INT>=30)prompt.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
            prompt.build().authenticate(BiometricPrompt.CryptoObject(cipher),token,activity.mainExecutor,
                object:BiometricPrompt.AuthenticationCallback(){
                    override fun onAuthenticationError(code:Int,msg:CharSequence){
                        abort(if(code==BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED)"Authentication cancelled." else failed)
                    }
                    override fun onAuthenticationSucceeded(result:BiometricPrompt.AuthenticationResult){
                        if(token.isCanceled || signal!==token)return
                        if(!available()){abort(failed);return}
                        signal=null; input=null
                        try {
                            val obj=requireNotNull(result.cryptoObject?.cipher)
                            check(obj===cipher)
                            val bytes=obj.doFinal(payload)
                            try {
                                if(enrolling){
                                    check(obj.iv.size==12)
                                    storage.edit().putString("wrapped",Base64.encodeToString(obj.iv+bytes,Base64.NO_WRAP))
                                        .putBoolean("payments",true).apply()
                                    success("")
                                }else success(String(bytes,Charsets.UTF_8))
                            }finally {bytes.fill(0)}
                        }catch(_:Exception){failure(failed)} finally {payload.fill(0)}
                    }
                })
        }catch(_:Exception){abort(failed)}
    }
}
