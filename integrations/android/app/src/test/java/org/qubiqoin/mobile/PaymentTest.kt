package org.qubiqoin.mobile
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test

class PaymentTest {
    @Test fun feeSharesForOneSmallPayment(){
        assertEquals("0.095%",feeShare(38,40000))
        assertEquals("0.9325%",feeShare(373,40000))
        assertEquals("93.11%",feeShare(37244,40000))
        assertEquals("<0.00001%",feeShare(38,2000000000))
        assertTrue(runCatching{feeShare(38,0)}.isFailure)
    }
    val address="dqbq1"+"q".repeat(59)
    val invoice=Invoice(address,1000001,now()+3600,"Order & tea + bread")
    @Test fun requestIntegrity(){
        val uri=invoice.encode()
        assertEquals(invoice,Invoice.parse(uri,"devnet"))
        for(bad in listOf(uri+"&id=1",uri+"&extra=x",uri.replace("0.01000001","-1"),uri.replace("0.01000001","1.000000001"),
            uri.replace("0.01000001","1e8"),uri.replace("dqbq","qbq"),uri.replace("Order","%0A"),uri+"&amount=2",
            uri.replace(invoice.expires.toString(),"1"))) assertTrue(runCatching{Invoice.parse(bad,"devnet")}.isFailure)
    }
    @Test fun pendingIsNeverProofOfPayment(){
        val output=json("address" to address,"index" to 1,"amount" to coins(invoice.amount))
        val row=json("txid" to "c".repeat(64),"status" to "pending","outputs" to JSONArray().put(output))
        val wallet=json("height" to 7,"incoming" to JSONArray().put(row).put(row))
        assertEquals(1,wallet.timeline().size)
        assertTrue(invoice.receipt(wallet).startsWith("Incoming"))
        val confirmed=json("kind" to "received","height" to 8,"txid" to row.getString("txid"),"status" to "confirmed",
            "outputs" to JSONArray().put(output))
        wallet.put("history",JSONArray().put(confirmed))
        assertTrue(wallet.incoming().isEmpty())
        assertTrue(invoice.receipt(wallet).startsWith("No matching"))
        wallet.put("height",8)
        assertTrue(invoice.receipt(wallet).startsWith("Confirmed"))
        assertEquals(1,wallet.timeline().size)
        wallet.remove("history")
        wallet.remove("incoming")
        assertTrue(invoice.receipt(wallet).startsWith("No matching"))
    }
    @Test fun homeShowsOnlyCurrentPendingPayments(){
        val first=json("txid" to "a".repeat(64),"status" to "pending","amount" to "1.00000001")
        val second=json("txid" to "b".repeat(64),"status" to "pending","amount" to "0.09999999")
        val history=JSONArray()
        val wallet=json("history" to history,"incoming" to JSONArray().put(first).put(first).put(second))
        assertTrue(wallet.showPaymentNotice(INCOMING_NOTICE))
        assertEquals("1.10000000",wallet.incoming().totalReceived())
        history.put(json("txid" to first.getString("txid"),"status" to "confirmed"))
        assertEquals("0.09999999",wallet.incoming().totalReceived())
        history.put(json("txid" to second.getString("txid"),"status" to "confirmed"))
        assertTrue(wallet.incoming().isEmpty())
        assertFalse(wallet.showPaymentNotice(INCOMING_NOTICE))
        assertEquals(2,wallet.timeline().size)
        val sent=json("txid" to "c".repeat(64),"status" to "pending","kind" to "sent")
        history.put(sent)
        assertTrue(wallet.showPaymentNotice(SUBMITTED_NOTICE))
        sent.put("status","confirmed")
        assertFalse(wallet.showPaymentNotice(SUBMITTED_NOTICE))
    }
    @Test fun batchInputsAreBoundedAndExact(){
        val lines=(0..999).joinToString("\n") { "recipient$it, 0.01000001" }
        val rows=parseBatch(lines)
        assertEquals(1000,rows.size)
        assertEquals(1000001000L,rows.sumOf { qubits(it.second) })
        for(bad in listOf("$lines\nextra,1","a 1\na 2","a,1,2\nb 3","a 0.000000001\nb 3","a 1\nb -2",
            (1..33).joinToString("\n"){"user$it.q,1"}))assertTrue(runCatching{parseBatch(bad)}.isFailure)
    }
    @Test fun explorerRoutesStayOnTheRightNetwork(){
        val id="a".repeat(64)
        val row=json("txid" to id, "kind" to "received","height" to 13)
        assertEquals("https://qubiqoin.com/explorer/#/tx/$id",explorerUrl("mainnet",row))
        assertNull(explorerUrl("devnet",row))
        assertNull(explorerUrl("mainnet",row.put("txid","https://elsewhere.example")))
        row.put("kind","mined")
        assertEquals("https://qubiqoin.com/explorer/#/block/13",explorerUrl("mainnet",row))
    }
    @Test fun exactDivision(){
        for(count in 2..16){
            val payments=divide(99999999,count)
            assertEquals(99999999L,payments.sum())
            assertTrue(payments.max()-payments.min()<=1)
        }
        assertEquals(1L,qubits("0.00000001"))
        assertEquals(2100000000000000L,qubits("21000000"))
        for(bad in listOf("NaN","0","0,1","+2","21000000.00000001","123456789","-0.1","001.5"))
            assertTrue(runCatching{qubits(bad)}.isFailure)
    }
    @Test fun verifyOnlyMatchingConfirmedOutput(){
        val output=json("address" to address,"index" to 0,"amount" to coins(invoice.amount))
        val tx=json("kind" to "received","height" to 8,"outputs" to JSONArray().put(output).put(output),"txid" to "a".repeat(64),"status" to "pending")
        val wallet=json("height" to 9,"history" to JSONArray().put(tx).put(tx))
        assertTrue(invoice.receipt(wallet).startsWith("No matching"))
        tx.put("status","confirmed")
        assertTrue(invoice.receipt(wallet).startsWith("Confirmed"))
        tx.put("kind","sent")
        assertTrue(invoice.receipt(wallet).startsWith("No matching"))
        tx.put("kind","received")
        output.put("address","not-my-address")
        assertTrue(invoice.receipt(wallet).startsWith("No matching"))
        output.put("address",address).put("amount","0.00001")
        assertTrue(invoice.receipt(wallet).startsWith("Partial"))
        output.put("amount","1")
        assertTrue(invoice.receipt(wallet).startsWith("Overpaid"))
        wallet.put("height",7)
        assertTrue(invoice.receipt(wallet).startsWith("No matching"))
    }
}
