import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { addressNetwork } from "../shared/qid-card.js";
import { qrMatrix } from "../shared/qrcode.js";
import { countryFlag } from "../shared/pulsemap.js";

const fixture = new URL("../../docs/spec/vectors/ref-address.json", import.meta.url);
const { vectors } = JSON.parse(readFileSync(fixture, "utf8"));

test("payment cards accept only canonical QBQ policy addresses with valid Bech32m checksums", () => {
  for (const v of vectors) {
    const network = addressNetwork(v.address);
    if (v.reason === "address-wrong-hrp") {
      assert.notEqual(network, {qbq:"mainnet",dqbq:"devnet",tqbq:"testnet"}[v.expected_hrp], v.note);
    } else {
      assert.equal(network, v.valid && v.canonical ? v.network : null, v.note);
    }
  }
  for (const value of [null, {}, [], "", "qbq1abc123", "alex.q"]) assert.equal(addressNetwork(value), null);
});

test("the browser encoder returns locally generated wallet-compatible QR rows", () => {
  const address = vectors.find(v => v.valid && v.canonical).address;
  const {size, rows} = qrMatrix(address);
  assert.equal(size, 37);
  assert.equal(rows.length, size);
  assert.ok(rows.every(row => /^[01]{37}$/.test(row)));
  assert.equal(rows[0].slice(0,7), "1111111");
  assert.equal(rows[6].slice(0,7), "1111111");
  assert.deepEqual(qrMatrix(address), {size, rows});
  for (const invalid of ["A B", "", "⛄", "x".repeat(601)]) assert.throws(() => qrMatrix(invalid));
});

test("country codes map to pairs of regional indicators for the bundled font", () => {
  assert.equal(countryFlag("GE"), "🇬🇪");
  assert.equal(countryFlag("DE"), "🇩🇪");
  for (const cc of ["", "GBR", "__proto__", "ge", "00", "ÄÉ", null]) assert.equal(countryFlag(cc), "");
});
