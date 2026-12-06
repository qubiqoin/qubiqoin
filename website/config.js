// Source-tree default of the site configuration. website/build.py writes the real config.js
// into each built site (dist/com/config.js, dist/org/config.js) with the API base URL, the
// launch state and the content version. This file exists so that the shared modules can be
// imported outside a build: by the unit tests (node --test "website/tests/*.test.mjs") and by other tools.
export default {
  api: "https://api.qubiqoin.com",
  launched: false,
  site: "com",
  sites: { com: "https://qubiqoin.com", org: "https://qubiqoin.org" },
  canonical: { com: "https://qubiqoin.com", org: "https://qubiqoin.org" },
  version: "",
  seed: { country: "DE", lat: 51, lon: 9 },
};
