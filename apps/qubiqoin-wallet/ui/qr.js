/* Draws a QR code from the module rows the wallet's own server computed
   (`/api/qr`): one SVG rectangle per run of dark modules. Nothing is fetched from anywhere
   else and no text is rendered: the code is geometry only. */

const SVG_NS = "http://www.w3.org/2000/svg";

/* `matrix` is { size, rows: ["0101...", ...] }. Returns an <svg> element. */
export function drawQr(matrix) {
  const size = Number(matrix.size) || 0;
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 " + size + " " + size);
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", "QR code of the address");
  (matrix.rows || []).forEach((row, y) => {
    let x = 0;
    while (x < row.length) {
      if (row[x] !== "1") { x++; continue; }
      let end = x;
      while (end < row.length && row[end] === "1") end++;
      const rect = document.createElementNS(SVG_NS, "rect");
      rect.setAttribute("x", String(x));
      rect.setAttribute("y", String(y));
      rect.setAttribute("width", String(end - x));
      rect.setAttribute("height", "1");
      svg.appendChild(rect);
      x = end;
    }
  });
  return svg;
}
