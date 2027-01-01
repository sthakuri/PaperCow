// The sections of a paper: from the PDF's own outline, or found by how the headings are numbered and set.
// Nothing here touches the page itself, so it can be tested alone.

const NAMED = /^(?:abstract|introduction|background|related works?|(?:materials and )?methods?|methodology|approach|evaluation|experiments?|results?(?: and discussion)?|discussion|limitations?|threats to validity|conclusions?|conclusions? and future work|future work|acknowledge?ments?|data availability(?: statement)?|references|bibliography|literature cited|appendix|appendices)[.:]?$/i;
// Names that are also used for columns of a table. Where sections have numbers, one of these without a number is no section.
const COLUMN = /^(?:background|related works?|(?:materials and )?methods?|methodology|approach|evaluation|experiments?|results?(?: and discussion)?|discussion)[.:]?$/i;
const NUMBER = /^(\d{1,2}(?:\.\d{1,2}){0,3})\.?\s+(\p{L}.*)$/u;
const ROMAN = /^([IVX]{1,5})\.\s+(\p{L}.*)$/u;
const LETTER = /^([A-Z](?:\.\d{1,2}){0,2})\.?\s+(\p{L}.*)$/u;
const roman = (s) => [...s].reduce((n, c, i) => { const v = { I: 1, V: 5, X: 10 }, a = v[c]; return n + (a < (v[s[i + 1]] || 0) ? -a : a); }, 0);
const size = (t) => Math.hypot(t.transform[2], t.transform[3]) || t.height || 10;
const shouts = (s) => /\p{Lu}.*\p{Lu}/u.test(s) && !/\p{Ll}/u.test(s);

/** Titles in an outline can hold marks that take no room, and line breaks. */
export const tidy = (s) => String(s ?? "").replace(/[\u200b-\u200f\u2060\ufeff\u00ad\u0000]/g, "").replace(/\s+/g, " ").trim();

/** An outline as one list, in order, each entry with how deep it is. A paper's title around everything else is left out. */
export function flatten(outline) {
  let top = outline || [];
  if (top.length === 1 && top[0].items?.length > 1) top = top[0].items;
  const walk = (list, level) => list.flatMap((o) => [{ title: tidy(o.title), dest: o.dest, level }, ...walk(o.items || [], level + 1)]);
  return walk(top, 0).filter((o) => o.title && o.dest);
}

/** The outline of an open PDF. A damaged one counts as none, so that the headings are looked at instead. */
export async function outlineOf(doc) {
  try { return flatten(await doc.getOutline()); } catch { return []; }
}

/** Text pieces as lines, in the order they come in. `gap` is the widest space in a line, in line heights: wide in the row of a table. */
export function linesOf(items, page) {
  const out = [];
  let l = null, ended = true;
  for (const t of items) {
    if (!t.transform) continue;
    const blank = !t.str.trim(), h = size(t), x = t.transform[4], y = t.transform[5];
    if (!blank) {
      // The number of a heading can be a piece of its own, some way before the words.
      const goes = l && Math.abs(y - l.y) < 0.3 * l.h && x >= l.x1 - 1 && x - l.x1 < 3 * l.h;
      if (!goes && (ended || Math.abs(y - l.y) > 0.6 * l.h)) out.push(l = { page, x, y, x1: x, h: 0, s: "", fonts: new Map(), lead: "", gap: 0 });
      else if (x - l.x1 > 0.15 * l.h && !/\s$/.test(l.s)) l.s += " ";
      // "3.1 Speed. We measured": the words up to the full stop are the heading, when the type changes there.
      if (!l.lead && l.fonts.size && !l.fonts.has(t.fontName) && /\p{L}{2}.*\.\s*$/u.test(l.s)) { l.lead = tidy(l.s); l.by = [...l.fonts.keys()]; }
      l.gap = Math.max(l.gap, (x - l.x1) / l.h || 0);
      l.h = Math.max(l.h, h);
      l.x1 = x + t.width;
      l.fonts.set(t.fontName, (l.fonts.get(t.fontName) || 0) + t.str.trim().length);
      l.s += t.str;
      ended = false;
    }
    if (blank && l && !ended) l.s += " ";
    if (t.hasEOL) ended = true;
  }
  for (const l of out) l.s = tidy(l.s);
  return out;
}

/** Leaves out what stands at the same height on several pages and differs only in its numbers: the line with the page number. */
function withoutRunning(lines) {
  const same = new Map(), key = (l) => l.s.replace(/\d+/g, "#");
  for (const l of lines) { const k = key(l); if (!same.has(k)) same.set(k, []); same.get(k).push(l); }
  return lines.filter((l) => new Set(same.get(key(l)).filter((o) => Math.abs(o.y - l.y) < 0.5 * l.h).map((o) => o.page)).size < 3);
}

/** Headings of a PDF without an outline. `pages` holds the text pieces of each page.
 *  Gives {title, level, page, x, y}, with x and the top of the line y in the PDF's own units. */
export function headings(pages) {
  const lines = withoutRunning(pages.flatMap((items, i) => {
    const own = linesOf(items, i + 1);
    return own.some((l) => /^(?:table of )?contents$/i.test(l.s)) ? [] : own; // it lists the headings, but isn't where they are
  })), used = new Map();
  for (const l of lines) for (const [f, n] of l.fonts) { const k = f + " " + l.h.toFixed(1); used.set(k, (used.get(k) || 0) + n); }
  if (!used.size) return [];
  const [most] = [...used].sort((a, b) => b[1] - a[1])[0], cut = most.lastIndexOf(" "), body = most.slice(0, cut), high = +most.slice(cut + 1);
  // Recognized text has one font and rough sizes, so there only the wording can tell.
  const flat = new Set(lines.flatMap((l) => [...l.fonts.keys()])).size === 1;
  const apart = (l) => l.h > 0.88 * high && (!l.fonts.has(body) || l.h > 1.08 * high || shouts(l.s));
  const titled = (s) => { const w = s.split(" "); return w.filter((x) => /^\p{Lu}/u.test(x) || x.length < 4).length * 2 >= w.length && !/[.,;]$/.test(s); };
  const fits = (l, words) => l.s.length < 120 && /\p{L}{2}/u.test(words) && !/[{};=]/.test(words) && (flat ? titled(words) && words.length < 70 : apart(l));
  const style = (l) => [...l.fonts.keys()].sort().join() + " " + l.h.toFixed(1) + shouts(l.s);

  // The head of a table: words set alike, side by side. Two headings side by side are in two columns, so half a page apart.
  const width = Math.max(...lines.map((l) => l.x1)) - Math.min(...lines.map((l) => l.x));
  const inTable = (l) => lines.some((o) => o !== l && o.page === l.page && Math.abs(o.y - l.y) < 0.3 * l.h && Math.abs(o.x - l.x) < 0.4 * width && style(o) === style(l));
  const named = (l) => NAMED.test(l.s) && (flat || (apart(l) && !inTable(l)));
  // Lines of code are numbered without a gap: 4, 5, 6. Between two headings there is text.
  const inCode = (i, m) => /^\d+$/.test(m[1]) && [-1, 1].some((d) => lines[i + d]?.page === lines[i].page && +/^\d+(?![.\d])/.exec(lines[i + d].s)?.[0] === +m[1] + d);

  // Numbers have to go up one by one, which leaves out list items and axis labels. One may be missed.
  const after = (n, last) => n > last && n <= last + 2;
  const out = [], at = [0, 0, 0, 0];
  let kind = "", tail = false;
  const add = (l, i, level) => {
    const next = lines[i + 1];
    let title = l.lead ? l.lead.replace(/\.$/, "") : l.s;
    // A long heading goes on in the next line.
    if (!flat && !l.lead && next && next.page === l.page && style(next) === style(l) && l.y - next.y > 0 && l.y - next.y < 1.6 * l.h && !NAMED.test(next.s) && ![NUMBER, ROMAN, LETTER].some((r) => r.test(next.s)) && title.length + next.s.length < 160)
      title = /\p{L}-$/u.test(title) ? title.slice(0, -1) + next.s : title + " " + next.s;
    out.push({ title, level, page: l.page, x: l.x, y: l.y + l.h });
  };
  const count = (nums) => {
    const d = nums.length - 1;
    if (nums.slice(0, d).some((n, k) => n !== at[k]) || !after(nums[d], at[d])) return false;
    at[d] = nums[d];
    at.fill(0, d + 1);
    return true;
  };
  let numbered = 0;
  lines.forEach((l, i) => {
    if (named(l)) {
      add(l, i, 0);
      if (/^(?:ref|bib|lit|append)/i.test(l.s) && !tail) { tail = true; at.fill(0); }
      return;
    }
    let m;
    if (kind !== "roman" && !tail && (m = NUMBER.exec(l.lead || l.s)) && !inCode(i, m) && (fits(l, m[2]) || (l.lead && m[1].includes(".") && !l.by.includes(body) && l.h > 0.88 * high)) && count(m[1].split(".").map(Number))) kind = "number";
    else if (kind !== "number" && !tail && (m = ROMAN.exec(l.s)) && fits(l, m[2]) && count([roman(m[1])])) kind = "roman";
    else if (kind === "roman" && (m = LETTER.exec(l.s)) && !m[1].includes(".") && fits(l, m[2]) && count([at[0], m[1].charCodeAt(0) - 64])) { /* A. under I. */ }
    // After the references come appendices.
    else if (kind === "number" && tail && (m = LETTER.exec(l.s)) && fits(l, m[2]) && count(m[1].split(".").map((p, k) => (k ? +p : p.charCodeAt(0) - 64)))) { /* A, A.1 */ }
    else return;
    numbered++;
    add(l, i, kind === "roman" && !ROMAN.test(l.s) ? 1 : kind === "roman" ? (at[1] ? 1 : 0) : m[1].split(".").length - 1);
  });
  if (numbered > 1) return out.filter((h) => !COLUMN.test(h.title));
  if (flat) return out;

  // No numbers: headings are set like the well-known ones, such as Results.
  const known = lines.filter((l) => named(l) && !/^abstract/i.test(l.s)), looks = new Set(known.map(style)), times = new Map();
  for (const l of lines) times.set(l.s, (times.get(l.s) || 0) + 1);
  if (known.length < 2) return out;
  out.length = 0;
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i], known = named(l);
    if (!known && (!looks.has(style(l)) || inTable(l) || !/\p{L}{3}/u.test(l.s) || l.s.length > 120 || times.get(l.s) > 2)) continue;
    const was = out.length && out.at(-1);
    if (was && was.page === l.page && !known && was.title.endsWith(l.s)) continue; // the second line of the one before
    add(l, i, 0);
  }
  return out;
}

/** Which section is being read: the one before the first that is still to come. -1 before the first.
 *  `tops` says how far down each one starts. In two columns a later section can start higher up the page. */
export function current(tops, top) {
  const i = tops.findIndex((t) => t > top);
  return (i < 0 ? tops.length : i) - 1;
}
