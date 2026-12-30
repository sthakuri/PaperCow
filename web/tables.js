// Reads a table's rows and columns from where its words are on the page.
// Nothing here touches the page itself, so it can be tested alone.

const norm = (s) => String(s ?? "").normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
const letters = (s) => (s.match(/\p{L}/gu) || []).length;
const DECIMAL = /^[-+−]?\d*\.\d+[%†‡*]?$/;
const CAPTION = /^(?:figure|fig|table|algorithm|listing|scheme)\.?\s*[A-Z]?\d+\s*[.:|]/i;

/** Text pieces as boxes, y counted downwards. Tables printed sideways are turned upright. */
function turn(items, dir) {
  const out = [];
  for (const t of items) {
    if (!t.str?.trim()) continue;
    const [a, b, c, d, e, f] = t.transform, h = Math.hypot(c, d) || t.height || 10;
    if ((Math.abs(b) > Math.abs(a) ? Math.sign(b) : 0) !== dir) continue;
    const [x, y] = dir === 0 ? [e, -f] : dir > 0 ? [f, e] : [-f, -e];
    // Numbers set close together can arrive as one piece: "79.0 70.9 65.5".
    const words = t.str.trim().split(/\s+/), each = t.width / t.str.length;
    if (words.length > 1 && words.every((w) => DECIMAL.test(w))) {
      let i = 0;
      for (const w of words) { i = t.str.indexOf(w, i); out.push({ s: w, x0: x + i * each, x1: x + (i + w.length) * each, y, h }); i += w.length; }
    } else out.push({ s: t.str, x0: x, x1: x + t.width, y, h });
  }
  return out;
}

/** A small raised number after a digit is a power: 10^20, not 1020. */
function powers(items) {
  const out = [];
  for (const b of items) {
    const a = out.at(-1);
    if (a && b.h < 0.85 * a.h && b.y < a.y - 0.15 * a.h && b.x0 - a.x1 < 0.3 * a.h && /\d\s*$/.test(a.s) && /^[-−–+]?\d/.test(b.s.trim())) out[out.length - 1] = { ...a, s: `${a.s.trimEnd()}^${b.s}`, x1: b.x1 };
    else out.push(b);
  }
  return out;
}

/** Pieces on one line become a row; pieces close together become a cell. */
function rowsOf(boxes) {
  const rows = [];
  for (const b of [...boxes].sort((p, q) => p.y - q.y || p.x0 - q.x0)) {
    const r = rows.at(-1);
    if (r && b.y - r.y < 0.5 * Math.max(b.h, r.h)) { r.items.push(b); if (b.h > r.h) { r.h = b.h; r.y = b.y; } } else rows.push({ y: b.y, h: b.h, items: [b] });
  }
  for (const r of rows) {
    r.items = powers(r.items.sort((p, q) => p.x0 - q.x0));
    r.cells = [];
    for (const b of r.items) {
      const c = r.cells.at(-1);
      const tight = c && DECIMAL.test(b.s.trim()) && DECIMAL.test(c.s ?? c.items.at(-1).s.trim()) && b.x0 - c.x1 > 0.15 * r.h;
      if (c && !tight && b.x0 - c.x1 < 0.8 * r.h) { c.items.push(b); c.x1 = Math.max(c.x1, b.x1); } else r.cells.push({ x0: b.x0, x1: b.x1, items: [b], h: r.h });
    }
    for (const c of r.cells) c.s = join(c.items);
  }
  return rows;
}
function join(items) {
  let s = "", end = null;
  for (const b of items) { if (end != null && b.x0 - end > 0.15 * b.h && !/\s$/.test(s)) s += " "; s += b.s; end = b.x1; }
  return s.replace(/\s+/g, " ").trim();
}

const prose = (r, width) => (r.cells.length === 1 && r.cells[0].x1 - r.cells[0].x0 > 0.6 * width && letters(r.cells[0].s) > 35) || (r.cells.length > 1 && r.cells.every((c) => letters(c.s) > 30));

/** The rows next to the caption that look like a table, going down (1) or up (-1). */
function walk(rows, cap, step, width) {
  const list = (step > 0 ? rows.filter((r) => r.y > cap.y + 0.3 * cap.h) : rows.filter((r) => r.y < cap.y - 0.3 * cap.h).reverse());
  const out = [];
  let last = cap.y, skipped = 0, before = null;
  out.gap = 0;
  for (const r of list) {
    const gap = Math.abs(r.y - last), many = r.cells.length > 1;
    if (gap > (out.length ? 3.2 : 5) * Math.max(r.h, 7)) break;
    if (CAPTION.test(join(r.items))) break;
    if (!out.length && !(many && !prose(r, width))) {
      // The rest of the caption, or a note under the table.
      if (++skipped > 8) break;
      last = r.y;
      before = r;
      continue;
    }
    if (prose(r, width)) break;
    // A lone heading over the later columns belongs to the table.
    if (!out.length && step > 0 && before?.cells.length === 1 && before.cells[0].x0 > r.cells[0].x1 && before.cells[0].x1 <= r.cells.at(-1).x1 + 3 * r.h) out.push(before);
    if (!out.gap) out.gap = gap;
    out.push(r);
    last = r.y;
  }
  while (out.length && out.at(-1).cells.length < 2) out.pop();
  return step > 0 ? out : Object.assign(out.reverse(), { gap: out.gap });
}

function columnsOf(rows, close = false) {
  const most = Math.max(...rows.map((r) => r.cells.length)), body = rows.filter((r) => r.cells.length >= Math.max(2, 0.6 * most));
  const x0 = Math.floor(Math.min(...rows.map((r) => r.cells[0].x0))), x1 = Math.ceil(Math.max(...rows.map((r) => r.cells.at(-1).x1)));
  const cover = new Array(x1 - x0 + 1).fill(0);
  for (const r of body) for (const c of close ? r.items : r.cells) for (let x = Math.floor(c.x0) - x0; x < Math.ceil(c.x1) - x0; x++) cover[x]++;
  const few = Math.floor((close ? 0.25 : 0.12) * body.length), cols = [];
  let from = -1, empty = 0;
  const least = 0.3 * (body[0]?.h || 8);
  for (let x = 0; x <= cover.length; x++) {
    if (x < cover.length && cover[x] > few) { if (from < 0) from = x; empty = 0; } else if (from >= 0 && (++empty >= least || x === cover.length)) { cols.push([from + x0, x - empty + 1 + x0]); from = -1; empty = 0; }
  }
  return { cols, enough: Math.max(2, 0.6 * most) };
}

/**
 * The table under or over a caption, as rows of strings, or null if none can be made out.
 * `items` are the page's text pieces as PDF.js gives them. `wide` reads across the whole page, not just one column.
 */
export function readTable(items, label, quote, wide = false) {
  const want = norm(label), key = norm(quote);
  let cap = null, boxes = [];
  for (const dir of [0, 1, -1]) {
    const b = turn(items, dir);
    for (const r of rowsOf(b)) for (const c of r.cells) {
      const s = norm(c.s);
      if (!s.startsWith(want) || !(key.startsWith(s) || s.startsWith(key.slice(0, 30)))) continue;
      if (!cap || s.length > cap.n) { cap = { ...c, y: r.y, n: s.length }; boxes = b; }
    }
    if (cap) break;
  }
  if (!cap) return null;
  const L = Math.min(...boxes.map((b) => b.x0)), R = Math.max(...boxes.map((b) => b.x1)), mid = (L + R) / 2;
  let lo = L, hi = R, split = false;
  // Papers in two columns: most lines leave the middle of the page free.
  const all = rowsOf(boxes), over = all.filter((r) => r.items.some((b) => b.x0 < mid - 5 && b.x1 > mid + 5)).length;
  if (over < 0.35 * all.length && (cap.x1 < mid + cap.h || cap.x0 > mid - cap.h)) { split = true; if (!wide) { if (cap.x1 < mid + cap.h) hi = mid; else lo = mid; } }
  const rows = rowsOf(boxes.filter((b) => (b.x0 + b.x1) / 2 >= lo && (b.x0 + b.x1) / 2 <= hi));
  // The line's height was measured across both columns; here it counts for this one.
  const own = rows.find((r) => r.cells.some((c) => c.items.includes(cap.items[0])));
  if (own) cap.y = own.y;
  const size = (l) => l.reduce((n, r) => n + (r.cells.length > 1 ? r.cells.length : 0), 0);
  const below = walk(rows, cap, 1, hi - lo), above = walk(rows, cap, -1, hi - lo);
  // With tables stacked on a page, the caption's own is the nearer one.
  const best = above.length < 2 ? below : below.length < 2 ? above
    : above.gap < 0.8 * below.gap ? above : below.gap < 0.8 * above.gap ? below : size(above) > 1.3 * size(below) ? above : below;
  if (best.length < 2) return null;
  let { cols, enough } = columnsOf(best);
  // Columns set so close that their words ran together as one cell.
  if (cols.length < 2) ({ cols, enough } = columnsOf(best, true));
  if (cols.length < 2) return null;
  const at = (x) => { let k = 0; for (let i = 1; i < cols.length; i++) if (x >= (cols[i - 1][1] + cols[i][0]) / 2) k = i; return k; };
  const grid = best.map((r) => {
    const out = cols.map(() => []);
    for (const c of r.cells) {
      const first = at(c.x0 + 0.1 * c.h), last = at(c.x1 - 0.1 * c.h);
      const words = c.s.split(" ");
      // Several headings in one piece, two cells printed close together, or one heading over several columns.
      if (last > first && words.length === last - first + 1 && r.cells.length >= enough) words.forEach((w, i) => out[first + i].push({ ...c, s: w }));
      else if (last > first && r.cells.length >= enough && c.items.length > 1) for (const b of c.items) out[at((b.x0 + b.x1) / 2)].push(b);
      else out[last > first ? first : at((c.x0 + c.x1) / 2)].push(...c.items);
    }
    return out.map(join);
  }).filter((r) => r.some(Boolean));
  return { rows: grid, split };
}

/** CSV that spreadsheets open as text and numbers, never as formulas. */
export function csv(rows) {
  const cell = (s) => { const t = /^[=@]/.test(s) || /^[+-](?![\d.])./.test(s) ? "'" + s : s; return /[",\n\r]/.test(t) ? `"${t.replaceAll('"', '""')}"` : t; };
  return rows.map((r) => r.map(cell).join(",")).join("\r\n") + "\r\n";
}
