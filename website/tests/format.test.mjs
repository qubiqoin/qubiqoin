// Escaping, validators and amount formatting of the shared data layer. Run: node --test "website/tests/*.test.mjs"
import test from "node:test";
import assert from "node:assert/strict";
import { esc, html, raw, fmtQBQ, qbq, fmtBTC, fmtPpm, fmtInt, toBig, isHash, isAddress, isName, bareName, isHeight, addressOf, hrpFor, dataText, listOf, fmtHashrate, pick, nonceOfHeader, utcHour, exactBig, fmtDifficulty, fmtLatency } from "../shared/api.js";

test("amounts are formatted with integer arithmetic", () => {
  assert.equal(fmtQBQ(0), "0");
  assert.equal(fmtQBQ(1), "0.00000001");
  assert.equal(fmtQBQ(500_000_000), "5");
  assert.equal(fmtQBQ(123_456_789_012), "1,234.56789012");
  assert.equal(fmtQBQ(2_099_999_972_700_000), "20,999,999.727");
  assert.equal(fmtQBQ("2099999972700000"), "20,999,999.727");
  assert.equal(fmtQBQ(2_099_999_972_700_000n), "20,999,999.727");
  assert.equal(fmtQBQ(-150_000_000), "\u22121.5");
  assert.equal(fmtQBQ(199_999_999, { maxDecimals: 2 }), "1.99", "truncated, never rounded up");
  assert.equal(fmtQBQ(500_000_000, { minDecimals: 2 }), "5.00");
  assert.equal(qbq(500_000_000), "5 QBQ");
});

test("a float, a huge number or text is never shown as an amount", () => {
  for (const v of [0.1, 1.5, 2 ** 53, NaN, Infinity, "1.5", "1e9", "abc", "", null, undefined, {}, []]) {
    assert.equal(fmtQBQ(v), "\u2014", String(v));
    assert.equal(qbq(v), "\u2014");
  }
  assert.equal(toBig(2 ** 53), null);
  assert.equal(toBig("340282366920938463463374607431768211455"), 340282366920938463463374607431768211455n, "a u128 as a digit string");
});

test("satoshi, ppm and integers", () => {
  assert.equal(fmtBTC(12_345), "0.00012345");
  assert.equal(fmtBTC(100_000_000), "1.00");
  assert.equal(fmtBTC(150_000_000), "1.50");
  assert.equal(fmtBTC(-1), "\u2014");
  assert.equal(fmtPpm(612_000), "61.2%");
  assert.equal(fmtPpm(1_000_000), "100.0%");
  assert.equal(fmtPpm(999), "0.0%");
  assert.equal(fmtPpm(-25_000), "\u22122.5%");
  assert.equal(fmtInt(1234567), "1,234,567");
  assert.equal(fmtInt("x"), "\u2014");
  assert.equal(fmtHashrate(12_340_000), "12.3 MH/s");
  assert.equal(fmtHashrate(-1), "\u2014");
});

test("every interpolated value is escaped", () => {
  const evil = '<img src=x onerror="alert(1)">&\'`';
  assert.equal(esc(evil), "&lt;img src=x onerror=&quot;alert(1)&quot;&gt;&amp;&#39;&#96;");
  assert.equal(String(html`<td title="${evil}">${evil}</td>`), '<td title="' + esc(evil) + '">' + esc(evil) + "</td>");
  assert.equal(String(html`<ul>${[evil, evil].map((x) => html`<li>${x}</li>`)}</ul>`), "<ul><li>" + esc(evil) + "</li><li>" + esc(evil) + "</li></ul>");
  assert.equal(String(html`${null}${undefined}${false}${0}`), "0");
  assert.equal(String(html`<b>${raw("<i>ours</i>")}</b>`), "<b><i>ours</i></b>");
  assert.equal(String(html`${{ toString() { return "<script>"; } }}`), "&lt;script&gt;");
});

test("validators decide what may enter a link or a request path", () => {
  const h = "ab".repeat(32);
  assert.ok(isHash(h));
  assert.ok(!isHash(h.toUpperCase()) && !isHash(h + "0") && !isHash(h.slice(1)) && !isHash("zz".repeat(32)) && !isHash(null));
  assert.ok(isHeight("0") && isHeight("60900001") && isHeight(12));
  assert.ok(!isHeight("-1") && !isHeight("1e3") && !isHeight("12 ") && !isHeight(1.5) && !isHeight("9999999999999"));
  assert.ok(isName("alex") && isName("a-b-c") && isName("123") && isName("a".repeat(32)));
  for (const bad of ["ab", "a".repeat(33), "-abc", "abc-", "a--b", "Alex", "al ex", "al.ex", "alex.q", "al/ex", "<b>", "\u0430lex"]) assert.ok(!isName(bad), bad);
  assert.equal(bareName("Alex.Q"), "alex");
  assert.equal(bareName(" alex.q "), "alex");
  assert.equal(bareName("../v1/tx"), null);
  assert.equal(bareName("a--b.q"), null);
  assert.ok(!isAddress("qbq1") && !isAddress("QBQ1" + "q".repeat(58)) && !isAddress("bc1" + "q".repeat(58)) && !isAddress("qbq1" + "b".repeat(58)) && !isAddress(5));
});

test("addresses: bech32m of a policy commitment (consensus spec, section 7)", () => {
  const zero = addressOf("00".repeat(32), "qbq");
  assert.ok(isAddress(zero), zero);
  assert.equal(zero.length, 3 + 1 + 53 + 6);
  assert.ok(zero.startsWith("qbq1q"), "type 0 is the character q");
  assert.notEqual(addressOf("00".repeat(31) + "01", "qbq"), zero);
  assert.ok(addressOf("ff".repeat(32), "tqbq").startsWith("tqbq1q"));
  assert.equal(addressOf("00".repeat(31), "qbq"), null);
  assert.equal(addressOf("zz".repeat(32), "qbq"), null);
  assert.equal(addressOf("00".repeat(32), null), null);
  assert.equal(hrpFor("mainnet"), "qbq"); assert.equal(hrpFor("testnet"), "tqbq"); assert.equal(hrpFor("devnet"), "dqbq"); assert.equal(hrpFor("<x>"), null);
});

test("DATA payloads are shown as text only when printable", () => {
  assert.equal(dataText("68656c6c6f"), "hello");
  assert.equal(dataText("3c7363726970743e"), "<script>", "returned as plain text; the html tag escapes it when shown");
  assert.equal(dataText("00ff"), null);
  assert.equal(dataText("0a"), null);
  assert.equal(dataText("abc"), null);
  assert.equal(dataText("xyz"), null);
  assert.equal(dataText(null), null);
});

test("list answers", () => {
  const a = { height: 1 }, b = { height: 2 };
  assert.deepEqual(listOf({ items: [a, b], next: "c1" }), { items: [a, b], next: "c1" });
  assert.deepEqual(listOf([a]), { items: [a], next: null });
  assert.deepEqual(listOf({ points: [b] }, "points"), { items: [b], next: null });
  // the node names its arrays after what they hold, and /v1/blocks gives a number to pass as `before`
  assert.deepEqual(listOf({ blocks: [a], next: 27 }, "blocks"), { items: [a], next: "27" });
  assert.deepEqual(listOf({ entries: [a], items: [b] }, "entries"), { items: [a], next: null });
  // an item that is not a record is dropped, and a cursor that could not be one is ignored
  assert.deepEqual(listOf({ items: [null, 1, "x", [a], a], next: "<script>" }), { items: [a], next: null });
  assert.deepEqual(listOf({ items: [a], next: -1 }), { items: [a], next: null });
  assert.deepEqual(listOf(null), { items: [], next: null });
  assert.deepEqual(listOf({ items: "x" }), { items: [], next: null });
});

test("a lookup by a key from the API finds no inherited property", () => {
  const table = { pay: "Payment", 0: "register" };
  assert.equal(pick(table, "pay"), "Payment");
  assert.equal(pick(table, 0), "register");
  for (const key of ["constructor", "__proto__", "toString", "hasOwnProperty", undefined, null, {}, ["pay"]]) assert.equal(pick(table, key), undefined);
});

test("the nonce of a block is read exactly from its raw header", () => {
  // header of devnet block 3 as GET /v1/headers returned it: the JSON number of the same block was 17770428986791297048,
  // which a browser reads as ...297000
  const header = "010000000300000000000000a1c72effe6307df9e6f2bb3cd235728e36992748e5db2b8eeb0de483cfaabe65a256922bb2ae0bca1d403f0fcb2008c0c1f0ef94176b51fbcf491d878b90d2cb716e8a5958bd9c63c4fd08756ee7ea2c76d52be269a17047d3d7c3a6068f30185369da054023b6278aaa0a4f804a4253783ddd69f478f775cf7af21888573a4601ab90c2e33bce46d55b3d00a2fe45e1f72b4768b01f134b90310b428ff311e6f994a53b38fea7be05ed4dbbf19aa7a196f8219c2310331d279add006d97f4a9ad27aa2b0bf1f129ff68613d3345e2e50fafa96998df782a4545501f257ea3dbfdbb6c8700f0d578a19852bb421ea1f342a55922055965289014e1f74d2523a005cc126b00000000c800000000000000000000000000000018000000033f9df6";
  assert.equal(header.length, 600);
  assert.equal(nonceOfHeader(header), 17770428986791297048n);
  assert.notEqual(BigInt(Number("17770428986791297048")), 17770428986791297048n);
  assert.equal(nonceOfHeader(header.slice(2)), null);
  assert.equal(nonceOfHeader("zz".repeat(300)), null);
  assert.equal(nonceOfHeader(null), null);
});

test("a time rounded to the hour is shown as that hour", () => {
  assert.equal(utcHour(1796392800), "2026-12-03 14:00 UTC".replace("03", new Date(1796392800 * 1000).toISOString().slice(8, 10)));
  assert.equal(utcHour(1e18), "\u2014");
  assert.equal(utcHour("x"), "\u2014");
});

test("64-bit and 128-bit integers of the API are read from their decimal strings, exactly", () => {
  // docs/spec/api.md, section 1.1: nonce, difficulty, work and share_difficulty are decimal strings
  assert.equal(exactBig("17770428986791297048"), 17770428986791297048n);
  assert.equal(exactBig("340282366920938463463374607431768211455"), 2n ** 128n - 1n);
  assert.equal(exactBig(200), 200n);
  for (const v of [2 ** 64, 1.5, -1, "-5", "1e9", "", " 1", "0x10", null, undefined, {}]) assert.equal(exactBig(v), null, String(v));
  assert.equal(fmtDifficulty("340282366920938463463374607431768211455"), "340,282,366,920,938,463,463,374,607,431,768,211,455");
  assert.equal(fmtDifficulty("81764799"), "81,764,799");
  assert.equal(fmtInt("17770428986791297048"), "17,770,428,986,791,297,048");
});

test("a peer's round trip is shown as the bound the node rounded it up to", () => {
  assert.equal(fmtLatency(10), "10 ms or less");
  assert.equal(fmtLatency(140), "at most 140 ms");
  assert.equal(fmtLatency(null), "not measured yet");
  assert.equal(fmtLatency("50"), "not measured yet");
});