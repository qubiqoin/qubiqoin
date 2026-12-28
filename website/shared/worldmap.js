/* A stylised world for the DNA Map: coarse outlines of the land masses, drawn by hand as
   [longitude, latitude] polygons and rendered as a grid of dots. It is a backdrop that makes
   rounded positions readable, not a geographic dataset: coasts are approximate by tens of
   kilometres or more, and small islands are missing. No external map service is used. */

const LAND = [
  // North and Central America
  [[-168, 66], [-162, 70], [-140, 70], [-125, 72], [-110, 73], [-95, 72], [-85, 70], [-80, 73], [-72, 68], [-62, 60], [-56, 52],
   [-65, 45], [-70, 42], [-75, 36], [-81, 30], [-80, 25], [-83, 29], [-90, 29], [-97, 26], [-97, 20], [-91, 18], [-87, 21], [-87, 16],
   [-83, 10], [-78, 8], [-81, 7], [-86, 12], [-95, 16], [-105, 20], [-110, 24], [-115, 31], [-121, 35], [-124, 41], [-124, 48],
   [-130, 54], [-140, 59], [-152, 58], [-162, 55], [-165, 60]],
  // Greenland
  [[-55, 60], [-44, 60], [-22, 70], [-20, 78], [-35, 83], [-60, 82], [-70, 77], [-55, 70]],
  // Iceland
  [[-24, 65], [-14, 66], [-14, 64], [-22, 63]],
  // South America
  [[-78, 8], [-72, 12], [-62, 10], [-52, 5], [-50, 0], [-37, -5], [-35, -9], [-39, -17], [-42, -23], [-48, -28], [-54, -34], [-58, -38],
   [-63, -41], [-66, -47], [-69, -52], [-72, -53], [-75, -47], [-73, -38], [-71, -30], [-70, -18], [-76, -14], [-81, -5], [-80, 2]],
  // Europe and Asia
  [[-9, 37], [-9, 43], [-2, 44], [-5, 48], [2, 51], [5, 54], [8, 57], [5, 59], [5, 62], [12, 66], [18, 70], [28, 71], [40, 67], [45, 68],
   [60, 69], [70, 73], [80, 74], [100, 77], [112, 74], [130, 72], [150, 71], [170, 70], [180, 68], [178, 64], [170, 60], [162, 58],
   [160, 52], [156, 51], [155, 58], [142, 58], [135, 54], [140, 48], [133, 43], [128, 40], [126, 35], [122, 39], [118, 38], [122, 31],
   [120, 25], [112, 21], [108, 18], [106, 10], [103, 2], [100, 6], [98, 14], [94, 17], [90, 22], [86, 20], [80, 14], [77, 8], [73, 17],
   [70, 22], [62, 25], [57, 25], [52, 28], [48, 30], [51, 25], [56, 26], [59, 22], [55, 17], [45, 13], [43, 16], [39, 21], [35, 28],
   [34, 31], [36, 36], [30, 37], [27, 37], [26, 40], [23, 38], [22, 37], [20, 40], [19, 42], [14, 45], [12, 44], [18, 40], [16, 38],
   [12, 42], [9, 44], [3, 43], [0, 39], [-2, 37]],
  // Great Britain and Ireland
  [[-5, 50], [1, 51], [0, 54], [-3, 58], [-6, 57], [-5, 54]],
  [[-10, 52], [-6, 52], [-6, 55], [-9, 55]],
  // Japan
  [[130, 32], [136, 34], [141, 37], [142, 43], [145, 44], [141, 45], [139, 38], [133, 35]],
  // Africa and Madagascar
  [[-17, 15], [-16, 21], [-10, 28], [-6, 35], [10, 37], [11, 33], [20, 31], [25, 32], [34, 31], [37, 22], [43, 12], [51, 12], [48, 5],
   [42, -2], [40, -10], [40, -16], [35, -24], [32, -29], [27, -34], [19, -35], [15, -28], [12, -17], [13, -8], [9, 0], [9, 4], [-4, 5],
   [-8, 4], [-13, 8]],
  [[44, -25], [47, -25], [50, -16], [49, -12], [44, -17]],
  // Maritime South-East Asia, New Guinea
  [[95, 5], [98, 4], [104, -2], [106, -6], [104, -5], [100, 0]],
  [[105, -6], [114, -7], [114, -8.5], [106, -7.5]],
  [[109, 1], [117, 7], [119, 1], [116, -4], [110, -3]],
  [[120, 18], [122, 18], [126, 7], [122, 7], [120, 14]],
  [[131, -1], [141, -3], [150, -10], [141, -9], [138, -8]],
  // Australia and New Zealand
  [[114, -22], [114, -34], [118, -35], [129, -32], [135, -35], [140, -38], [147, -39], [150, -37], [153, -28], [146, -19], [142, -11],
   [136, -12], [130, -12], [122, -17]],
  [[166, -46], [170, -46], [174, -41], [178, -38], [174, -36], [172, -41]],
];

function inside(poly, x, y) {
  let hit = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i], [xj, yj] = poly[j];
    if ((yi > y) !== (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi) hit = !hit;
  }
  return hit;
}

/* Is this point on one of the drawn land masses? (Used by the 3D globe.) */
export function isLand(lon, lat) { return LAND.some((p) => inside(p, lon, lat)); }

export const MAP = { width: 720, height: 300, latTop: 84, latBottom: -58 };

/* Equirectangular: longitude and latitude to map units. */
export function project(lon, lat) {
  return [(lon + 180) / 360 * MAP.width, (MAP.latTop - lat) / (MAP.latTop - MAP.latBottom) * MAP.height];
}

const dotsByStep = new Map();
/* The land as dots on a grid of `step` degrees: [[x, y], ...] in map units. */
export function landDots(step = 3) {
  if (dotsByStep.has(step)) return dotsByStep.get(step);
  const dots = [];
  for (let lat = MAP.latTop - step / 2; lat > MAP.latBottom; lat -= step) {
    for (let lon = -180 + step / 2; lon < 180; lon += step) {
      if (LAND.some((p) => inside(p, lon, lat))) dots.push(project(lon, lat));
    }
  }
  dotsByStep.set(step, dots);
  return dots;
}

/* Shared layout for the wallet canvas and the website SVG. Work in display
   pixels, reserve every location first, then fit the largest counts. A leader
   connects a displaced badge to its actual location in crowded regions. */
export function mapBadges(points, width, height, compact = false) {
  if (width < 140 || height < 76) return [];
  const small = width < 490 || compact;
  const max = Math.max(2, Math.min(11, Math.round(width * height / (small ? 18000 : 37000))));
  const blocked = points.map(({ x, y, radius }) => ({ x: x - radius, y: y - radius, w: radius * 2, h: radius * 2 }));
  const inside = b => b.x >= 6 && b.y >= 6 && b.x + b.w <= width - 6 && b.y + b.h <= height - 6;
  const clear = b => !blocked.some(a => b.x < a.x + a.w + 4 && b.x + b.w + 4 > a.x
    && b.y < a.y + a.h + 4 && b.y + b.h + 4 > a.y);
  const labels = [];
  for (const p of points.filter(p => p.nodes).sort((a, b) => b.nodes - a.nodes)) {
    if (labels.length === max) break;
    const w = (small ? 51 : 60) + String(p.nodes).length * (small ? 7 : 8);
    const h = small ? 22 : 26;
    const directions = [[1,0],[-1,0],[0,1],[0,-1],[-1,-1],[1,-1],[-1,1],[1,1]];
    let found = null;
    for (const gap of [8, 19, 34, 48]) {
      for (const [dx,dy] of directions) {
        const x = Math.round(p.x - w / 2 + dx * (p.radius + gap + w / 2));
        const y = Math.round(p.y - h / 2 + dy * (p.radius + gap + h / 2));
        const box = {x, y, w, h};
        if (inside(box) && clear(box)) { found = box; break; }
      }
      if (found) break;
    }
    if (!found) continue;
    blocked.push(found);
    const endX = Math.max(found.x + 4, Math.min(found.x + w - 4, p.x));
    const endY = Math.max(found.y + 4, Math.min(found.y + h - 4, p.y));
    labels.push({...found, point: p, endX, endY, small});
  }
  return labels;
}
