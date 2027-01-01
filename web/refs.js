// Mentions of figures, tables and sections in the text, what they stand for, and where that is on its page.
// Nothing here touches the page itself, so it can be tested alone.

const WORD = /(?<![\p{L}\d])((?:[Ff]igure|FIGURE|[Tt]able|TABLE|[Aa]lgorithm|[Ll]isting|[Ss]cheme|[Ss]ection|SECTION|[Aa]ppendi)(?:x|ces|s|S)?|(?:[Ff]ig|FIG|Tab|Alg|Sec|Sect)s?\.|Fig|§§?)[\s\u00a0]*/gu;
const NUM = "(?:[A-Z][.-]?)?\\d{1,3}(?:[.-]\\d{1,2}){0,3}|[IVX]{1,5}(?:[-.][A-Z]\\d?)?|[A-Z](?:\\.\\d{1,2}){0,2}";
const FIRST = new RegExp(`^(${NUM})(?:\\(?[a-z]\\)?)?(?![\\p{L}\\d])`, "u"), MORE = new RegExp(`^\\s*(?:,\\s*(?:and\\s+)?|and\\s+|&\\s*|[–-]\\s*|to\\s+)(${NUM})(?:\\(?[a-z]\\)?)?(?![\\p{L}\\d])`, "u");
const kindOf = (w) => ({ f: "figure", t: "table", s: "section", "§": "section", l: "listing" })[w[0].toLowerCase()] || (/^alg/i.test(w) ? "algorithm" : "section");

/** Where a text speaks of "Figure 3" or "Sections 2 and 4.1": {kind, num, from, to}. */
export function mentions(text) {
  const out = [];
  for (const m of text.matchAll(WORD)) {
    const kind = /^sch/i.test(m[1]) ? "scheme" : kindOf(m[1]);
    let from = m.index, pos = from + m[0].length, n = FIRST.exec(text.slice(pos, pos + 30));
    if (!n) continue;
    // "Figure 3:" at the start of a line is the caption itself.
    if (kind !== "section" && /(?:^|\n)\s*$/.test(text.slice(0, from)) && /^\s*[:.|—–]/.test(text.slice(pos + n[0].length))) continue;
    const many = /(?:s|S|ces|s\.|§§)$/.test(m[1]);
    while (n) {
      out.push({ kind, num: n[1], from, to: pos + n[0].length });
      pos += n[0].length;
      n = many && MORE.exec(text.slice(pos, pos + 30));
      if (n) from = pos + n[0].indexOf(n[1]);
    }
  }
  return out;
}

const tidy = (num) => num.toUpperCase().replace(/^([IVX]+)[.-]([A-Z])/, "$1-$2").replace(/^([A-Z])[.-](?=\d)/, "$1.");

/** The section a number stands for. Numbers come from the titles, or from the names LaTeX gives their places. */
export function sectionOf(sections, num) {
  const want = tidy(num), byName = [], byTitle = [];
  let top = "";
  for (const s of sections) {
    const name = /^(?:(?:sub)*section|appendix|chapter)\.(?:0\.)?([\dA-Z][\d.A-Z]*)$/.exec(s.dest || "");
    if (name && tidy(name[1]) === want) byName.push(s);
    const t = /^(?:appendix\s+)?((?:\d{1,2}|[A-Z])(?:\.\d{1,2})*|[IVX]+(?:-[A-Z]\d?)?)(?=[.:\s]|$)/i.exec(s.title)?.[1];
    if (!t || /^[a-z]/.test(t)) continue;
    if (!s.level) top = /^[IVX]+$/.test(t) ? t : "";
    if (tidy(s.level && top && /^[A-Z]$/.test(t) ? top + "-" + t : t) === want) byTitle.push(s);
  }
  return byTitle.find((s) => byName.includes(s)) || byName[0] || byTitle[0] || null;
}

/** The figure or table a mention stands for, out of the list the server made. */
export function figureOf(items, kind, num) {
  const want = num.toUpperCase();
  return items.find((i) => {
    const m = /^(fig|tab|alg|lis|sch)\D*?\s*\.?\s*([A-Z]{0,2}[.-]?\d[\d.-]*|[IVXL]+)$/i.exec(i.label);
    return m && kind.startsWith(m[1].toLowerCase()) && m[2].toUpperCase() === want;
  }) || null;
}

const CAPTION = /^(?:supplementary\s+)?(?:fig(?:ure)?|table|algorithm|listing|scheme)\.?\s*[A-Z]?[\dIVX]+(?:[.-]\d+)?\s*(?:[.:|—–]|$)/i;
const norm = (s) => s.normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");

/** How the running text is set: its font and size, how wide its lines are, and where the columns lie. `near` may hold lines of other pages. */
export function setting(lines, near = lines) {
  const used = new Map();
  for (const l of near) for (const [f, n] of l.fonts) { const k = f + " " + l.h.toFixed(1); used.set(k, (used.get(k) || 0) + n); }
  const most = [...used].sort((a, b) => b[1] - a[1])[0]?.[0] || " 0", cut = most.lastIndexOf(" "), font = most.slice(0, cut), h = +most.slice(cut + 1);
  const long = (l) => l.fonts.has(font) && Math.abs(l.h - h) < 0.6 && l.s.length > 24;
  const body = near.filter(long), widths = body.map((l) => l.x1 - l.x).sort((a, b) => a - b), wide = widths[Math.floor(widths.length * 0.75)] || 0;
  const left = Math.min(...body.map((l) => l.x)), right = Math.max(...body.map((l) => l.x1));
  return { left, right, mid: (left + right) / 2, two: wide < 0.6 * (right - left), body: body.length > 3, text: (l) => long(l) && l.gap < 1.2 && l.x1 - l.x > 0.6 * wide };
}

/** The part of a page with a figure or table and its caption, as [x0, y0, x1, y1] in the PDF's units. Null when the caption isn't found. */
export function figureBox(lines, item, view, near) {
  const label = norm(item.label), quote = norm(item.quote);
  const at = lines.findIndex((l) => { const s = norm(l.s); return s.startsWith(label) && (quote.startsWith(s.slice(0, 24)) || s.startsWith(quote.slice(0, 24))); });
  if (at < 0) return null;
  const c = lines[at], own = [c], look = setting(lines, near), high = view[3] - view[1];
  for (const l of lines.slice(at + 1, at + 14)) {
    const last = own.at(-1);
    if (last.y - l.y <= 0.2 * c.h || last.y - l.y > 1.6 * c.h || Math.abs(l.h - c.h) > 1 || l.x > last.x1 || l.x1 < c.x) break;
    own.push(l);
  }
  const x0 = Math.min(...own.map((l) => l.x)), x1 = Math.max(...own.map((l) => l.x1)), center = (x0 + x1) / 2, full = look.right - look.left;
  let [a, b] = [Math.min(look.left, x0), Math.max(look.right, x1)];
  // In two columns, the caption says whether it is about one of them or both.
  if (look.body && look.two && !(x0 < look.mid - 0.05 * full && x1 > look.mid + 0.05 * full)) [a, b] = center < look.mid ? [a, look.mid - 8] : [look.mid + 8, b];
  if (!look.body) [a, b] = [view[0], view[2]];
  const top = c.y + c.h, low = own.at(-1).y - 0.5 * c.h, rest = lines.filter((l) => !own.includes(l) && Math.min(l.x1, b) - Math.max(l.x, a) > 0.5 * Math.min(l.x1 - l.x, b - a));
  const stops = rest.filter((l) => look.text(l) || CAPTION.test(l.s));
  const upTo = (s, most) => Math.min(view[3], top + most * high, ...s.filter((l) => l.y >= top - 1).map((l) => l.y - 0.3 * l.h));
  const downTo = (s, most) => Math.max(view[1], low - most * high, ...s.filter((l) => l.y + l.h <= low + c.h).map((l) => l.y + l.h));
  let over = upTo(stops, 0.75), under = downTo(stops, 0.75);
  const above = over - top > 5 * c.h, below = low - under > 5 * c.h, filled = rest.some((l) => l.y < low && l.y > under);
  // What is shown is itself set like running text, such as an example or a prompt: take a fair part of the page.
  if (!above && !below) { const s = stops.filter((l) => CAPTION.test(l.s)); over = upTo(s, 0.3); under = downTo(s, 0.3); }
  // Figures stand over their caption; tables and listings mostly under it.
  const up = item.kind === "figure" ? above || !below : !(below && filled) && above;
  return [a - 8, up ? low : under, b + 8, up ? over : top + 0.2 * c.h];
}

/** The start of a section: its heading and some lines after it. `x` is null when only the height is known. */
export function sectionBox(lines, x, y, view, near) {
  const look = setting(lines, near);
  let [a, b] = look.body ? [look.left, look.right] : [view[0], view[2]];
  if (look.body && look.two && x != null) [a, b] = x < look.mid - 4 ? [a, look.mid - 8] : [look.mid + 8, b];
  return [Math.max(view[0], a - 8), Math.max(view[1], y - 0.24 * (view[3] - view[1])), Math.min(view[2], b + 8), Math.min(view[3], y + 4)];
}
