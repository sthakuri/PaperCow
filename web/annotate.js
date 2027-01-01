// Highlights and drawings in the form PDF.js writes into a PDF. Nothing here touches the page itself, so it can be tested alone.

/** The colors on the screen, as in app.css and pen.js. */
export const HIGHLIGHTS = { yellow: [255, 228, 92], green: [166, 232, 160], blue: [165, 210, 255], pink: [255, 179, 209] };
const HIGHLIGHT = 9, INK = 15; // PDF.js's numbers for the two kinds

/** Boxes {x, y, w, h}, y downwards, one per piece of text: joined to one per line, and lines kept from overlapping,
 *  because where two boxes of one highlight overlap, nothing would be painted. */
export function joined(boxes) {
  const out = [];
  for (const b of boxes) {
    const a = out.at(-1), high = a && Math.min(a.h, b.h);
    if (a && Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y) > 0.5 * high && b.x - (a.x + a.w) < 1.2 * high && a.x - (b.x + b.w) < 1.2 * high) {
      const x = Math.min(a.x, b.x), y = Math.min(a.y, b.y);
      Object.assign(a, { w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y, x, y });
    } else out.push({ ...b });
  }
  for (const [i, a] of out.entries()) for (const b of out.slice(i + 1)) {
    if (a.x + a.w <= b.x || b.x + b.w <= a.x) continue;
    const [up, low] = a.y <= b.y ? [a, b] : [b, a], over = up.y + up.h - low.y;
    if (over > 0 && over < up.h) up.h -= over;
  }
  return out;
}

const around = (points, pad = 0) => {
  const xs = points.map((p) => p[0]), ys = points.map((p) => p[1]);
  return [Math.min(...xs) - pad, Math.min(...ys) - pad, Math.max(...xs) + pad, Math.max(...ys) + pad];
};

/** `boxes` are in the page's own size as shown; `at` turns such a point into the PDF's units. */
export function highlightOf({ page, color, note, at: when }, boxes, at) {
  const corners = joined(boxes).map(({ x, y, w, h }) => [at(x, y), at(x + w, y), at(x, y + h), at(x + w, y + h)]), rect = around(corners.flat());
  return { annotationType: HIGHLIGHT, pageIndex: page - 1, color: HIGHLIGHTS[color] || HIGHLIGHTS.yellow, opacity: 1, rect, date: when ? when * 1000 : undefined,
    quadPoints: corners.flat(2), outlines: corners.map(([a, b, c, d]) => [...a, ...b, ...d, ...c]),
    ...(note ? { popup: { contents: note, rect: [rect[2], rect[3] - 100, rect[2] + 200, rect[3]] } } : {}) };
}

/** A line drawn with the pen. A PDF has one width for a line, so it gets the average of what was drawn. */
export function inkOf({ page, width, points: p }, color, size, at) {
  const line = [], n = p.length / 3;
  let force = 0;
  for (let i = 0; i < p.length; i += 3) { line.push(at(p[i] * size.width, p[i + 1] * size.height)); force += p[i + 2]; }
  const thickness = ((width * size.width) / 1000) * (0.5 + force / n);
  return { annotationType: INK, pageIndex: page - 1, color, opacity: 1, thickness, rect: around(line, thickness),
    paths: { points: [line.flat()], lines: [line.flatMap(([x, y]) => [NaN, NaN, NaN, NaN, x, y])] } };
}
export const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
