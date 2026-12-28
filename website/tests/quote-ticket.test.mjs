import { test } from "node:test";
import assert from "node:assert/strict";
import { ticketAmount, ticketChoice } from "../shared/quote-ticket.js";

test("planner parses eight decimals without passing through floating point", () => {
  assert.equal(ticketAmount("1"), 100000000);
  assert.equal(ticketAmount("  .00000001 "), 1);
  assert.equal(ticketAmount("1.00000001"), 100000001);
  assert.equal(ticketAmount("21000000"), 2100000000000000);
  for (const text of ["21000000.00000001","0","1e6","-3.0","+2","0.000000001","123abc","Infinity",".",""]) {
    assert.equal(ticketAmount(text), null, text);
  }
});

test("entering a dollar amount cannot round above the budget", () => {
  assert.equal(ticketAmount("50", 5000000), 100000);
  assert.equal(ticketAmount("50", 5000001), 99999);
  assert.equal(ticketAmount("0.00000001", 5000000), null);
  assert.equal(ticketAmount("50", 0), null);
  assert.equal(ticketAmount("1", Infinity), null);
  assert.equal(ticketAmount("210000000000", 1000000), 2100000000000000);
  assert.equal(ticketAmount("210000000001", 1000000), null);
});

const a = {id:"a",side:"sell",qbq_qubits:100000000,btc_sats:9010};
const b = {id:"b",side:"sell",qbq_qubits:200000000,btc_sats:18000};
const c = {id:"c",side:"buy",qbq_qubits:100000000,btc_sats:8000};
const d = {id:"d",side:"buy",qbq_qubits:100000000,btc_sats:8001};
const rows = [a,b,c,d];

test("planner compares exact unit prices and excludes the active wallet's own quotes", () => {
  assert.equal(ticketChoice(rows, "buy", []), b);
  assert.equal(ticketChoice(rows, "sell", []), d);
  assert.equal(ticketChoice(rows, "sell", [d]), c);
  assert.equal(ticketChoice(rows, "sell", [c.id,d.id]), null);
  const first = {...a, btc_sats:1999999999999999, qbq_qubits:2000000000000000};
  const second = {...b, btc_sats:1999999999999998, qbq_qubits:1999999999999999};
  assert.equal(ticketChoice([first,second], "buy", []), second);
});

test("whole-quote search compares every entered amount, with no partial or combined fills", () => {
  assert.equal(ticketChoice(rows,"buy",[],a.qbq_qubits),a);
  assert.equal(ticketChoice(rows,"buy",[],null,b.btc_sats),b);
  assert.equal(ticketChoice(rows,"buy",[],a.qbq_qubits,b.btc_sats),null);
  assert.equal(ticketChoice(rows,"sell",[],a.qbq_qubits,a.btc_sats),null);
  assert.equal(ticketChoice(rows,"buy",[],a.qbq_qubits+b.qbq_qubits),null);
  assert.equal(ticketChoice(rows,"buy",[],a.qbq_qubits/2),null);
});
