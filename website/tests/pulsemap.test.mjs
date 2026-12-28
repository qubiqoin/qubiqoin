// The live DNA Map (website/shared/pulsemap.js): from a /v1/netmap answer and the seed's place
// to what is drawn and said. The fixture has the shape and the counts of a real mainnet answer
// (11 countries, 32 observed DNA, 29 of them connected); the node entries are made up.
import test from "node:test";
import assert from "node:assert/strict";
import { countryCounts, seedPoint, arc, pointOn, mapModel, headline, frame, placeLabels, mapSvg, radius, labelWidth, labelSize } from "../shared/pulsemap.js";
import { MAP, project, landDots, mapBadges } from "../shared/worldmap.js";

const SEED = { country: "DE", lat: 51, lon: 9 };
const COUNTRIES = [["FR", 46, 2, 18], ["CH", 47, 8, 3], ["RU", 62, 105, 3], ["BY", 54, 28, 1], ["FI", 62, 26, 1], ["GB", 55, -3, 1],
  ["GE", 42, 43, 1], ["IT", 42, 13, 1], ["PL", 52, 19, 1], ["TW", 24, 121, 1], ["US", 37, -96, 1]];
function netmap({ connected = 29, offline = 3, countries = COUNTRIES, geography = "country", total } = {}) {
  const nodes = [];
  for (let i = 0; i < connected + offline; i++) {
    nodes.push({ id: i.toString(16).padStart(32, "0"), kind: "full", capabilities: ["full"], country: null, lat: null, lon: null,
      state: i < connected ? "connected" : "offline", last_seen: 1796511600, version: "qubiqoind/1.0.1" });
  }
  return {
    at: 1796511600, every_secs: 60, network: "mainnet", geography, observer: "What one node observes.",
    geography_attribution: geography === "country" ? "IP Geolocation by DB-IP (https://db-ip.com)" : null,
    countries: geography === "country" ? countries.map(([country, lat, lon, n]) => ({ country, lat, lon, nodes: n })) : [],
    nodes, nodes_total: total ?? nodes.length,
  };
}

test("the counts come from `countries`, the online number from the connected entries", () => {
  const m = mapModel(netmap(), SEED);
  assert.equal(m.state, "ok");
  assert.equal(m.online, 29);
  assert.equal(m.total, 32);
  assert.equal(m.countries, 11);
  assert.equal(m.counted, 32);
  assert.equal(m.partial, false);
  assert.deepEqual(m.places.map((p) => [p.country, p.n]).slice(0, 3), [["FR", 18], ["CH", 3], ["RU", 3]], "largest first, then by code");
  assert.equal(m.attribution, "IP Geolocation by DB-IP (https://db-ip.com)");
  // every count sits at the centre the node sent, projected like the rest of the map
  const fr = m.places.find((p) => p.country === "FR");
  assert.deepEqual([fr.x, fr.y], project(2, 46));
});

test("one line per country, all to the seed; the seed's own country gets no line", () => {
  const m = mapModel(netmap(), SEED);
  assert.equal(m.links.length, 11, "Germany has no count here: every country has its line");
  const hub = seedPoint(SEED);
  for (const l of m.links) {
    assert.deepEqual([l.p0.x, l.p0.y], [hub.x, hub.y], "every line starts at the seed");
    const p = m.places.find((x) => x.country === l.country);
    assert.deepEqual([l.p2.x, l.p2.y], [p.x, p.y], "and ends at its country's centre");
  }
  const withDe = mapModel(netmap({ countries: [...COUNTRIES, ["DE", 51, 9, 2]] }), SEED);
  assert.equal(withDe.places.find((p) => p.country === "DE").atHub, true);
  assert.equal(withDe.links.length, 11, "no line from the seed to itself");
  assert.ok(!withDe.links.some((l) => l.country === "DE"));
});

test("no seed, no lines: the map never invents a connection", () => {
  for (const seed of [null, {}, { country: "de", lat: 51, lon: 9 }, { country: "DE", lat: 51.5, lon: 9 }, { country: "DE", lat: 99, lon: 9 }, { country: "DE" }]) {
    assert.equal(seedPoint(seed), null, JSON.stringify(seed));
    const m = mapModel(netmap(), seed);
    assert.equal(m.links.length, 0);
    assert.equal(m.hub, null);
    assert.ok(!String(mapSvg(m)).includes('class="pm-link"'));
    assert.ok(!String(mapSvg(m)).includes('class="map-hub"'));
  }
});

test("entries that are not counts are dropped; a country without a centre is listed, not drawn", () => {
  const data = netmap({ countries: [["FR", 46, 2, 5], ["xx", 1, 1, 3], ["NO", 62, 10, 0], ["SE", 62, 15, -2], ["ZZ", null, null, 2], ["JP", 36, 999, 1]] });
  data.countries.push({ country: "CA", lat: 60, lon: -95, nodes: 1.5 }, null, "FR", { country: "__proto__", nodes: 1 });
  const g = countryCounts(data, data.nodes.length);
  assert.deepEqual(g.rows.map((r) => r.country), ["FR", "ZZ", "JP"]);
  assert.deepEqual(g.placed.map((r) => r.country), ["FR"]);
  assert.deepEqual(g.unplacedCountries, [{ country: "ZZ", n: 2 }, { country: "JP", n: 1 }]);
  const m = mapModel(data, SEED);
  assert.equal(m.countries, 3);
  assert.equal(m.links.length, 1);
  assert.equal(m.counted, 8);
});

test("the headline says what is online and what the countries cover, without rounding anything up", () => {
  assert.deepEqual(headline(mapModel(netmap(), SEED)), { big: "29 DNAs online", rest: " \u00b7 32 DNAs observed in 11 countries" });
  assert.deepEqual(headline(mapModel(netmap({ connected: 32, offline: 0 }), SEED)), { big: "32 DNAs online in 11 countries", rest: "" });
  assert.deepEqual(headline(mapModel(netmap({ connected: 1, offline: 0, countries: [["FR", 46, 2, 1]] }), SEED)), { big: "1 DNA online in 1 country", rest: "" });
  // some DNA have no known country: the countries cover only the counted ones
  const some = headline(mapModel(netmap({ connected: 32, offline: 0, countries: [["FR", 46, 2, 20]] }), SEED));
  assert.deepEqual(some, { big: "32 DNAs online", rest: " \u00b7 32 DNAs observed, 20 of them in 1 country" });
  // the node lists at most 1,000 entries: the connected count is then a lower bound
  assert.equal(headline(mapModel(netmap({ total: 1500 }), SEED)).big, "at least 29 DNAs online");
  assert.deepEqual(headline(mapModel(netmap({ geography: "none" }), SEED)), { big: "29 DNAs online", rest: " \u00b7 32 DNAs observed; this observer publishes no countries" });
  assert.equal(headline(mapModel(null, SEED)), null);
});

test("no answer: no number, no line, no mark; only the land", () => {
  const m = mapModel(null, SEED);
  assert.equal(m.state, "unavailable");
  const svg = String(mapSvg(m));
  assert.ok(svg.includes("map-land"));
  for (const part of ['class="map-node', 'class="pm-link"', 'class="map-hub"', "<text"]) assert.ok(!svg.includes(part), part);
  assert.equal(mapModel(netmap({ geography: "none" }), SEED).state, "nogeo");
  assert.equal(mapModel(netmap({ countries: [["ZZ", null, null, 4]] }), SEED).state, "noplace");
});

test("a line bows upwards and a pulse follows it from the seed to the country", () => {
  const a = { x: 100, y: 100 }, b = { x: 300, y: 120 };
  const l = arc(a, b);
  assert.deepEqual(pointOn(l, 0), { x: 100, y: 100 });
  const end = pointOn(l, 1);
  assert.ok(Math.abs(end.x - 300) < 1e-9 && Math.abs(end.y - 120) < 1e-9);
  assert.ok(l.p1.y < Math.min(a.y, b.y), "the control point is above both ends");
  assert.match(l.d, /^M100\.0 100\.0Q[\d.]+ [\d.]+ 300\.0 120\.0$/);
  const back = arc(b, a);
  assert.ok(back.p1.y < Math.min(a.y, b.y), "also when drawn the other way");
  const zero = arc(a, a);
  assert.deepEqual([zero.p1.x, zero.p1.y], [100, 100]);
});

test("the landing map's frame holds every count and the seed, inside the world, at a fixed shape", () => {
  const m = mapModel(netmap(), SEED);
  const v = frame(m, true);
  for (const p of [...m.places, m.hub]) {
    assert.ok(p.x >= v.x && p.x <= v.x + v.w && p.y >= v.y && p.y <= v.y + v.h, p.country);
  }
  assert.ok(v.x >= 0 && v.y >= 0 && v.x + v.w <= MAP.width + 0.1 && v.y + v.h <= MAP.height + 0.1);
  assert.ok(Math.abs(v.w / v.h - 2.8) < 0.02 || v.w === MAP.width);
  assert.ok(v.w < MAP.width, "it zooms in on where the DNA are");
  assert.deepEqual(frame(m, false), { x: 0, y: 0, w: MAP.width, h: MAP.height });
});

test("labels never overlap each other or a mark", () => {
  const m = mapModel(netmap(), SEED);
  const fs = 10;
  const at = placeLabels(m.places, m.hub, fs, frame(m, true));
  assert.ok(at.size >= 3, "at least the largest counts get a label");
  const boxes = [...at.entries()].filter(([k]) => k !== "@hub").map(([k, p]) => {
    const place = m.places.find((x) => x.country === k);
    return { k, x: p.x - 1, y: p.y - fs * 0.82, w: labelWidth(place, fs), h: fs };
  });
  for (let i = 0; i < boxes.length; i++) {
    for (let j = i + 1; j < boxes.length; j++) {
      const a = boxes[i], b = boxes[j];
      assert.ok(!(a.x < b.x + b.w - 0.01 && a.x + a.w > b.x + 0.01 && a.y < b.y + b.h - 0.01 && a.y + a.h > b.y + 0.01), a.k + " overlaps " + b.k);
    }
    for (const p of m.places) {
      const r = radius(p.n);
      const a = boxes[i];
      const inside = p.x > a.x + 0.5 && p.x < a.x + a.w - 0.5 && p.y > a.y + 0.5 && p.y < a.y + a.h - 0.5;
      assert.ok(!inside || r === 0, boxes[i].k + " covers the mark of " + p.country);
    }
  }
});

test("labels are sized for the width the picture is drawn at, within limits", () => {
  const v = { x: 0, y: 0, w: 520, h: 186 };
  assert.ok(Math.abs(labelSize(v, true, 560) / 520 * 560 - 11.5) < 0.1, "about 11.5 px on a landing card");
  assert.ok(labelSize(v, true, 320) > labelSize(v, true, 560), "larger units on a phone, so the text stays readable");
  assert.equal(labelSize(v, true, 10), labelSize(v, true, 240), "no smaller than for 240 px");
  assert.ok(labelSize(v, true, 100000) >= 520 / 90, "never vanishingly small");
});

test("the picture: one mark per placed country, its count first, the title says where it stands", () => {
  const m = mapModel(netmap(), SEED);
  const svg = String(mapSvg(m, { names: (c) => ({ FR: "France", DE: "Germany" })[c] || c }));
  const marks = [...svg.matchAll(/<g class="map-node on[^"]*" data-country="([A-Z]{2})">(.*?)<\/g>/g)];
  assert.equal(marks.length, 11);
  for (const [, cc, body] of marks) {
    const n = m.places.find((p) => p.country === cc).n;
    assert.equal(body.match(/<text[^>]*>([^<]*)<\/text>/)[1], String(n), cc + ": the first text is the count");
    assert.ok(body.includes(`<title>${n} DNA counted in ${cc}.`), cc + ": the title");
  }
  assert.ok(svg.includes("France: the mark is at the centre of the country"));
  assert.equal((svg.match(/class="pm-link"/g) || []).length, 11);
  assert.ok(svg.includes('class="map-hub" data-country="DE"'));
  assert.ok(svg.includes("in Germany (DE)"));
  assert.ok(!/style=/.test(svg), "no style attribute: the pages run under style-src 'self'");
  assert.ok(!/<script|on[a-z]+=/i.test(svg));
});

test("full and compact maps can share a page without sharing the wrong dot density", () => {
  const coarse = landDots(3), fine = landDots(1.5);
  assert.ok(fine.length > coarse.length * 3);
  assert.equal(landDots(3), coarse);
  assert.equal(landDots(1.5), fine);
});

test("country badges fit narrow and wide maps and never cover another badge or a marker", () => {
  const m = mapModel(netmap(), SEED);
  for (const width of [248, 320, 480, 760, 1190, 1620]) {
    const scale = width / MAP.width, height = MAP.height * scale;
    const points = m.places.map(p => ({
      x: p.x * scale, y: p.y * scale, radius: Math.max(3.4, radius(p.n) * scale), nodes: p.n, country: p.country,
    }));
    points.push({ x: m.hub.x * scale, y: m.hub.y * scale, radius: 11 * scale });
    const labels = mapBadges(points, width, height, width < 700);
    assert.ok(labels.length >= 2);
    assert.equal(labels[0].point.country, "FR");
    for (const a of labels) {
      assert.ok(a.x >= 0 && a.y >= 0 && a.x + a.w <= width && a.y + a.h <= height);
      for (const b of labels) if (a !== b) {
        assert.ok(a.x >= b.x + b.w || a.y >= b.y + b.h || b.x >= a.x + a.w || b.y >= a.y + a.h);
      }
      for (const p of points) {
        assert.ok(a.x >= p.x + p.radius || a.y >= p.y + p.radius || a.x + a.w <= p.x - p.radius || a.y + a.h <= p.y - p.radius);
      }
    }
  }
});

test("the visual map omits individual node data and keeps unlabelled country counts accessible", () => {
  const data = netmap();
  data.nodes[0].id = "not-a-country";
  data.nodes[0].lat = 78;
  data.nodes[0].lon = -33;
  const m = mapModel(data, SEED);
  const svg = String(mapSvg(m, { compact: true, px: 310 }));
  assert.equal((svg.match(/class="map-node on/g) || []).length, m.places.length);
  assert.ok(svg.includes('class="pm-badge"') && svg.includes('class="pm-flag"'));
  assert.ok(svg.includes('class="pm-n pm-off"'));
  assert.ok(!svg.includes("not-a-country"));
  assert.ok(!/<script|on[a-z]+=|style=|href=/i.test(svg));
});
