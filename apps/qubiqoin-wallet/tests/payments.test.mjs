import test from "node:test";
import assert from "node:assert/strict";
import { invoiceStatus, invoiceUri, paymentIndex, paymentRequest, verificationId } from "../ui/payments.js";

const address = "dqbq1qf4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4xs6x2exk";
const invoice = {
  address, id: "ab".repeat(16), label: "Café & tea + <1>", amount: 100000001,
  created: 1800000000, expires: 1800003600,
};
const uri = invoiceUri(invoice);
const tx = { id: "de".repeat(32), time: invoice.created + 1, direction: "in", kind: "received", state: "confirmed", confirmations: 3 };
const output = { id: tx.id, index: 1, address, value: invoice.amount };
const lookup = (history, outputs, pool = []) => paymentIndex({
  history, payments: { outputs }, receive: { addresses: [{ address }, { address: "other" }] },
}, pool);
const status = (history, outputs, pool = [], time = invoice.created) =>
  invoiceStatus(invoice, lookup(history, outputs, pool), time);

test("QR requests round-trip qubits, not binary fractions or HTML", () => {
  assert.equal(uri, "qubiqoin:" + address + "?amount=1.00000001&id=" + invoice.id +
    "&expires=1800003600&label=Caf%C3%A9%20%26%20tea%20%2B%20%3C1%3E");
  assert.deepEqual(paymentRequest(uri, "dqbq", invoice.created), {
    address, id: invoice.id, amount: "1.00000001", qubits: invoice.amount, expires: invoice.expires, label: invoice.label,
  });
  for (const [amount, text] of [[1, "0.00000001"], [100000000, "1"], [2100000000000000, "21000000"]]) {
    const qr = invoiceUri({ ...invoice, label: "", amount });
    assert.equal(paymentRequest(qr, "dqbq", invoice.created).amount, text);
    assert.ok(!qr.includes("label"));
  }
  assert.equal(paymentRequest("alice.q", "dqbq", invoice.created), null);
  assert.equal(paymentRequest(address, "dqbq", invoice.created), null);
});

test("verification matches all saved invoice terms, even after expiry", () => {
  const old = { ...invoice, expires: 1000 };
  const past = invoiceUri(old);
  assert.equal(verificationId(past, [old], "dqbq"), old.id);
  assert.equal(verificationId(tx.id.toUpperCase(), [invoice], "dqbq"), tx.id);
  assert.throws(() => verificationId(uri, [], "dqbq"));
  for (const change of [{ id: "11".repeat(16) }, { address: "other" }, { label: "altered" }, { amount: 1 }, { expires: 234 }])
    assert.throws(() => verificationId(uri, [{ ...invoice, ...change }], "dqbq"));
});

test("reject expired, cross-network, duplicate, ambiguous or malformed invoices", () => {
  assert.throws(() => paymentRequest(uri, "dqbq", invoice.expires), /expired/);
  assert.throws(() => paymentRequest(uri, "qbq", invoice.created), /different network/);
  for (const bad of [
    uri + "&amount=2", uri + "&memo=extra", uri + "&id=" + invoice.id, uri + "&%69d=" + invoice.id, uri + "#abc",
    uri.replace(invoice.id, ""), uri.replace("label=", "label=%0D"), uri.replace("label=", "label=%FF"),
    uri.replace("label=", "label=%E2%80%AE"), uri.replace("expires=", "expires=0"), uri.replace("1q", "1b"),
    ...["0", "-1", "1.000000001", "NaN", "1e2", "1,5", "001", "21000000.00000001"].map(a => uri.replace("1.00000001", a)),
  ]) assert.throws(() => paymentRequest(bad, "dqbq", invoice.created));
});

test("mempool values never settle invoices and duplicate outpoints cannot double count", () => {
  const pending = status([], [], [output, output]);
  assert.equal(pending.pending, output.value);
  assert.equal(pending.confirmed, 0);
  assert.equal(pending.paid, false);
  assert.equal(pending.state, "Pending");
  const confirmed = status([tx], [output, output], [output]);
  assert.equal(confirmed.pending, 0);
  assert.equal(confirmed.confirmed, output.value);
  assert.equal(confirmed.state, "Paid");
  assert.equal(status([], []).state, "Awaiting payment");
});

test("only confirmed incoming history for the invoice address counts", () => {
  for (const patch of [
    { state: "pending" }, { state: "replaced" }, { state: "conflicted" }, { state: "reorged" },
    { direction: "out" }, { kind: "mined" }, { confirmations: 0 },
  ]) assert.equal(status([{ ...tx, ...patch }], [output], [output]).confirmed, 0);
  assert.equal(status([], [output]).confirmed, 0);
  assert.equal(status([tx], [{ ...output, address: "other" }]).confirmed, 0);
  assert.equal(status([tx], [{ ...output, value: -1 }]).confirmed, 0);
  assert.equal(status([tx], []).confirmed, 0);
});

test("partial, late, expired and overpaid states use exact per-output amounts and block times", () => {
  const first = { ...output, value: 1 };
  const next = { ...output, index: 2, value: output.value - 1 };
  assert.equal(status([tx], [first]).state, "Partially paid");
  assert.equal(status([tx], [first], [], invoice.expires).state, "Expired");
  assert.equal(status([tx], [first, next], [], invoice.expires).state, "Paid");
  assert.equal(status([{ ...tx, time: invoice.expires }], [first, next], [], invoice.expires).state, "Paid late");
  assert.equal(status([tx], [output, next]).state, "Overpaid");
  const second = { ...tx, id: "f0".repeat(32) };
  assert.equal(status([tx, second], [first, { ...next, id: second.id }]).state, "Paid");
});
