package org.qubiqoin.mobile

import android.content.Context
import org.json.JSONObject
import java.nio.charset.StandardCharsets.UTF_8

/** The only app entry point to wallet files, verification and signing. */
object NativeWallet {
    init {
        System.loadLibrary("qbq_android")
    }

    private external fun dispatch(home: String, operation: String, request: ByteArray): ByteArray?

    /** Safe on the lifecycle thread, including while another call is in flight. */
    external fun lock()

    /** Blocking. Use a background thread and never log requests or replies. */
    fun call(context: Context, op: String, args: JSONObject = JSONObject(),
             profile: WalletProfile = WalletProfile.original): JSONObject {
        if (op == "lock") lock()
        val home = WalletProfiles(context).nativeHome(profile, op) ?: run {
            lock()
            return JSONObject().put("exists", true).put("missing", true).put("unlocked", false)
        }
        val input = args.toString().toByteArray(UTF_8)
        val output = try {
            dispatch(home.absolutePath, if (op == "lock") "status" else op, input)
                ?: throw IllegalStateException("Could not reach the wallet engine.")
        } finally {
            input.fill(0)
        }
        val result = try {
            JSONObject(String(output, UTF_8))
        } catch (_: org.json.JSONException) {
            // A JSON parser exception can contain the original, sensitive response.
            throw IllegalStateException("The wallet returned an invalid response.")
        } finally {
            output.fill(0)
        }
        if (result.has("error")) throw IllegalStateException(result.getString("error"))
        return result
    }
}
