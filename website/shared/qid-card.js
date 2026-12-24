/* Shared by the site, the Chrome companion and the desktop wallet.
   Only public data belongs here. Never fetch addresses, images or codes. */
const alphabet = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";
const generators = [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3];

// Section 7 of consensus-v1. Accept the canonical version-0 policy encoding only.
export function addressNetwork(address) {
  if (typeof address !== "string") return null;
  const match = /^(qbq|tqbq|dqbq)1(q[a-z0-9]{58})$/.exec(address);
  if (!match) return null;
  const [, prefix, payload] = match;
  const data = Array.from(payload, c => alphabet.indexOf(c));
  if (data.includes(-1) || (data[52] & 15)) return null;
  const hrp = Array.from(prefix, c => c.charCodeAt(0));
  let sum = 1;
  for (const value of [...hrp.map(x => x >> 5), 0, ...hrp.map(x => x & 31), ...data]) {
    const top = sum >>> 25;
    sum = ((sum & 0x1ffffff) << 5) ^ value;
    for (let i = 0; i < 5; i++) if ((top >> i) & 1) sum ^= generators[i];
  }
  if (sum !== 0x2bc830a3) return null;
  return { qbq: "mainnet", dqbq: "devnet", tqbq: "testnet" }[prefix];
}

function drawMatrix(ctx, {size, rows}) {
  if (!Number.isInteger(size) || size < 21 || size > 177 || rows?.length !== size ||
      !rows.every(row => typeof row === "string" && row.length === size && /^[01]+$/.test(row))) {
    throw new Error("Invalid QR matrix");
  }
  const unit = Math.floor(370 / (size + 8));
  const offset = Math.floor(185 - unit * size / 2);
  ctx.fillStyle = "#ffffff";
  ctx.beginPath();
  ctx.roundRect(770, 160, 370, 370, 19);
  ctx.fill();
  ctx.fillStyle = "#0a0a0b";
  rows.forEach((row, y) => {
    for (let x = 0; x < size; x++) {
      if (row[x] === "1") ctx.fillRect(770 + offset + x * unit, 160 + offset + y * unit, unit, unit);
    }
  });
}

// A matrix, if supplied, must be built locally from this address, never from an API response.
export function drawQidCard(canvas, {name = "", address, network, matrix}) {
  const chain = addressNetwork(address);
  if (!chain || (network && chain !== network.toLowerCase())) throw new Error("Check the QBQ network and address.");
  if (name && !/^(?=[a-z0-9-]{3,32}\.q$)[a-z0-9]+(-[a-z0-9]+)*\.q$/.test(name)) throw new Error("Check the Q-ID.");
  canvas.width = 1200;
  canvas.height = 700;
  const ctx = canvas.getContext("2d");
  // Use the host theme at export time, including detached wallet canvases.
  const dark = canvas.ownerDocument?.documentElement?.dataset?.theme === "dark";
  const scarlet = "#ff5365", white = dark ? "#f3f4f6" : "#ffffff", grey = dark ? "#bfc2ca" : "#eeeeef";
  const label = (message, x, y, size, color, max, mono = false) => {
    ctx.fillStyle = color;
    ctx.font = (mono ? "400 " : "700 ") + size + "px " +
      (mono ? '"JetBrains Mono", Consolas, monospace' : '"Space Grotesk", system-ui, sans-serif');
    ctx.fillText(message, x, y, max);
  };
  const logo = new Path2D("M56 43L44 31V24Q44 23 43 22.4L31 15.6Q30 15 29 15.6L17 22.4Q16 23 16 24V38Q16 39 17 39.6L29 46.4Q30 47 31 46.4L33 45.3L42.5 54.8L35 59.1Q30 62 25 59.1L7 48.9Q2 46 2 40.5V21.5Q2 16 7 13.1L25 2.9Q30 0 35 2.9L53 13.1Q58 16 58 21.5V37.8Q58 41 56 43ZM25 25H33L62 54V62H54L25 33Z");
  function mark(x, y, scale, colour) {
    ctx.save();
    ctx.translate(x, y);
    ctx.scale(scale, scale);
    ctx.fillStyle = colour;
    ctx.fill(logo);
    ctx.restore();
  }
  const background = ctx.createLinearGradient(0, 0, 1200, 540);
  background.addColorStop(0, dark ? "#0b0b0d" : "#161618");
  background.addColorStop(0.64, dark ? "#1c1c1f" : "#3a1220");
  background.addColorStop(1, dark ? "#303034" : "#b30925");
  ctx.fillStyle = background;
  ctx.fillRect(0, 0, 1200, 700);
  ctx.strokeStyle = dark ? "#e2e5ec22" : "#ff566926";
  for (let layer = 0; layer < 60; layer++) {
    ctx.beginPath();
    ctx.ellipse(1050, 270 + layer * 4, 410, 172 + layer * 2, -1.05 + layer / 60, 0, Math.PI * 2);
    ctx.stroke();
  }
  mark(53, 42, 1.1, scarlet);
  label("QCoin", 136, 94, 40, white, 450);
  ctx.textAlign = "right";
  label((chain === "mainnet" ? "" : "TEST COINS   /   ") + chain.toUpperCase(), 1140, 89, 26,
        chain === "mainnet" ? scarlet : "#ffcb72", 570, true);
  ctx.textAlign = "left";
  label(name ? "Q-ID   /   PAYMENT CARD" : "QBQ   /   PAYMENT CARD", 60, 215, 24, scarlet, 620, true);
  label(name || "QBQ address", 56, 319, 90, white, 650);
  label("RECEIVE ADDRESS", 60, 410, 22, grey, 620, true);
  label(address.slice(0, 32), 60, 463, 32, white, 665, true);
  label(address.slice(32), 60, 508, 32, white, 665, true);
  if (matrix) drawMatrix(ctx, matrix);
  else mark(777, 174, 5.5, scarlet);
  ctx.fillStyle = dark ? "#a6a9b166" : "#ff728166";
  ctx.fillRect(60, 578, 1080, 2);
  label(name ? "Names can change. Resolve again before paying." : "Check the network and full address before paying.",
        60, 647, 27, white, 837);
  ctx.textAlign = "right";
  label("QBQ", 1140, 647, 29, scarlet, 160);
  return canvas;
}
