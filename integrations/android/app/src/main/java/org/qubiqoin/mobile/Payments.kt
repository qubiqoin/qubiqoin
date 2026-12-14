package org.qubiqoin.mobile

import java.math.BigDecimal
import java.net.URLDecoder
import java.net.URLEncoder
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject

fun json(vararg pairs: Pair<String,Any?>) = JSONObject().also { result ->
    pairs.forEach { (k,v) -> result.put(k,v) }
}
fun JSONArray?.objects(): List<JSONObject> = if(this==null) emptyList() else (0 until length()).mapNotNull { optJSONObject(it) }
fun now() = System.currentTimeMillis()/1000
fun qubits(text:String):Long {
    require(Regex("(0|[1-9][0-9]{0,7})(\\.[0-9]{1,8})?").matches(text)) { "Use a positive amount with up to eight decimal places." }
    return BigDecimal(text).movePointRight(8).longValueExact().also {
        require(it in 1..2_100_000_000_000_000L) { "Amount outside the supported range." }
    }
}
fun coins(n: Long) = BigDecimal.valueOf(n,8).stripTrailingZeros().toPlainString()

fun feeShare(fee:Long, sent:Long):String {
    require(fee>=0 && sent>0)
    val ratio=BigDecimal.valueOf(fee).movePointRight(2)
        .divide(BigDecimal.valueOf(sent),5,java.math.RoundingMode.HALF_UP)
    if(fee>0 && ratio.compareTo(BigDecimal("0.00001"))<0)return "<0.00001%"
    return ratio.stripTrailingZeros().toPlainString()+"%"
}
fun divide(amount:Long, count:Int):List<Long>{
    require(count in 2..16 && amount>=count)
    return List(count){ amount / count + if(it < amount%count) 1 else 0 }
}

/** Amounts in a native snapshot are decimal QBQ strings. Zero is valid
 * here, unlike a payment amount. An absent value is not a zero balance. */
internal fun JSONObject.balanceUnits(field:String):Long? {
    val text=opt(field) as? String ?: return null
    if(text=="0" || text=="0.00000000")return 0L
    return runCatching{qubits(text)}.getOrNull()
}

internal data class PaymentSource(
    val address:String,
    val title:String,
    val available:Long?,
    val pending:Long?,
    val spendableChange:Long?
)

internal fun JSONObject.paymentSources(label:(String)->String):List<PaymentSource> =
    optJSONArray("addresses").objects().mapNotNull { row ->
        val address=row.optString("address")
        if(address.isBlank())return@mapNotNull null
        val kind=when {
            row.optBoolean("change")->"Change"
            row.optBoolean("invoice")->"Invoice"
            else->"Receiving"
        }
        val number=row.optInt("index",-1)
        val name=label(address).trim()
        val title=listOfNotNull(name.takeIf{it.isNotEmpty()},kind+if(number>=0)" #"+(number+1) else "").joinToString(" · ")
        PaymentSource(address,title,row.balanceUnits("available"),row.balanceUnits("pending"),row.balanceUnits("spendableChange"))
    }.distinctBy{it.address}.sortedWith(compareByDescending<PaymentSource>{it.available?:-1L})

/** A stale selection must never silently widen to the whole wallet. */
internal fun JSONObject.paymentSource(selected:String,rows:List<PaymentSource>):PaymentSource? =
    if(selected.isEmpty()) PaymentSource("", "Auto", balanceUnits("available"), balanceUnits("pendingChange"), balanceUnits("spendableChange"))
    else rows.firstOrNull { it.address==selected }

/** Display and approve only the actual input addresses of this review.
 * Multiple inputs may spend the same address. A constrained payment may
 * not add a second address, even when the total is insufficient. */
internal fun JSONObject.reviewedSources(selected:String):List<String>? {
    if(opt("sourceAddress")!=selected)return null
    val actual=optJSONArray("sourceAddresses") ?: return null
    if(actual.length()==0)return null
    val result=linkedSetOf<String>()
    for(i in 0 until actual.length()){
        val address=actual.opt(i) as? String ?: return null
        if(address.isBlank() || (selected.isNotEmpty() && selected!=address))return null
        result.add(address)
    }
    return result.toList()
}

data class Invoice(val address:String,val amount:Long,val expires:Long,val label:String,
                   val id:String=UUID.randomUUID().toString().replace("-","")) {
    init {
        require(Regex("(?:d|t)?qbq1q[023456789acdefghjklmnpqrstuvwxyz]{58}").matches(address)) { "Invalid receiving address." }
        require(amount in 1..2_100_000_000_000_000L && expires>0 && Regex("[a-f0-9]{32}").matches(id))
        require(label.length<=40 && label.toByteArray().size<=120 && label.none { it.isISOControl() || it in '\u202a'..'\u202e' || it in '\u2066'..'\u2069' }) { "Use a short label with no control characters." }
    }
    fun encode()="qubiqoin:$address?amount="+coins(amount)+"&id=$id&expires=$expires"+
        if(label.isEmpty()) "" else "&label="+URLEncoder.encode(label,"UTF-8").replace("+","%20")
    fun receipt(wallet:JSONObject):String {
        val waiting=wallet.incoming().any { row ->
            row.optJSONArray("outputs").objects().any { it.optString("address")==address }
        }
        val rows=wallet.optJSONArray("history").objects()
        val observed=rows.filter { it.optString("kind")=="received" && it.optString("status")=="confirmed" && it.optLong("height",-1) in 0..wallet.optLong("height",-1) }
            .distinctBy {it.getString("txid")}
            .flatMap { it.optJSONArray("outputs").objects().distinctBy { o->o.getInt("index") } }
            .filter {it.optString("address")==address}.sumOf {qubits(it.getString("amount"))}
        return when {
            observed > amount -> "Overpaid · "+coins(observed)+" QBQ confirmed"
            observed == amount -> "Confirmed · "+coins(observed)+" QBQ"
            observed > 0 -> "Partial · "+coins(observed)+" QBQ confirmed"
            waiting -> "Incoming · Pending confirmation"
            expires <= now() -> "Expired · no matching confirmation in recent history"
            else -> "No matching confirmation in recent history"
        }
    }
    companion object {
        fun parse(text:String,network:String,checkTime:Boolean=true):Invoice {
            require(text.length<=600 && text.startsWith("qubiqoin:") && text.all { it.code in 33..126 } && '#' !in text) { "Use a Q-Pay request." }
            val address=text.substringAfter(':').substringBefore('?')
            require(address.startsWith(if(network=="devnet")"dqbq1" else "qbq1")) { "The invoice belongs to another network." }
            val data=mutableMapOf<String,String>()
            text.substringAfter('?',"").split('&').forEach { part->
                val key=part.substringBefore('=')
                require(key in setOf("amount","id","expires","label") && '=' in part && key !in data) { "Unexpected or duplicate invoice field." }
                val value=part.substringAfter('=')
                require('=' !in value)
                data[key]=if(key=="label")URLDecoder.decode(value,"UTF-8") else value
            }
            require(data.getValue("expires").matches(Regex("[1-9][0-9]{0,9}")))
            val end=data.getValue("expires").toLong()
            require(!checkTime || end>now()) {"This invoice expired. Request a new one."}
            return Invoice(address,qubits(data.getValue("amount")),end,data["label"].orEmpty(),data.getValue("id"))
        }
    }
}

/** A transaction already in the wallet journal supersedes any pool hint. */
fun JSONObject.incoming():List<JSONObject>{
    val known=optJSONArray("history").objects().map{it.optString("txid")}.toSet()
    return optJSONArray("incoming").objects()
        .filter{it.optString("status")=="pending" && it.optString("txid") !in known}
        .distinctBy{it.getString("txid")}
}
fun JSONObject.timeline()=incoming()+optJSONArray("history").objects()

// Sum only the pending rows that survived deduplication against the journal.
fun List<JSONObject>.totalReceived()=sumOf { it.getString("amount").toBigDecimal() }.setScale(8).toPlainString()

internal const val INCOMING_NOTICE="Incoming QBQ detected. Check History for confirmation."
internal const val SUBMITTED_NOTICE="Payment submitted. Check History for confirmation."
internal const val CONFIRMED_NOTICE="Incoming payment confirmed."
internal val paymentNotices=setOf(INCOMING_NOTICE,SUBMITTED_NOTICE,CONFIRMED_NOTICE)

internal fun JSONObject.showPaymentNotice(message:String)=when(message){
    INCOMING_NOTICE -> incoming().isNotEmpty()
    SUBMITTED_NOTICE -> optJSONArray("history").objects().any{it.optString("status")=="pending"}
    else -> true
}
