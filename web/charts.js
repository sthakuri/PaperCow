import { el, svg, hint, plural } from "./ui.js";

/** The paper's place in time: each dot is a paper, by year. Ochre came before, blue came after. */
export function lineage(me, refs, cites, total, open) {
  const y0 = me.year || new Date().getFullYear();
  const dated = (l) => l.filter((w) => w.year);
  const early = y0 - 24; // older work is gathered in the first column
  const cols = new Map();
  const put = (w, kind) => {
    const y = Math.max(w.year, early), k = y + kind;
    if (!cols.has(k)) cols.set(k, { y, kind, items: [] });
    cols.get(k).items.push(w);
  };
  dated(refs).forEach((w) => put(w, "past"));
  dated(cites).forEach((w) => put(w, "future"));
  const ys = [...cols.values()].map((c) => c.y).concat(y0);
  const lo = Math.min(...ys), hi = Math.max(...ys), W = 440, pad = 14, step = 10.5, cap = 12;
  const pitch = (W - 2 * pad) / Math.max(hi - lo + 1, 8);
  const x = (y) => pad + (y - lo + 0.5) * pitch;
  const tall = Math.min(cap + 1, Math.max(4, ...[...cols.values()].map((c) => c.items.length))) * step;
  const base = tall + 20, s = svg("svg", { viewBox: `0 0 ${W} ${base + 22}`, role: "img", "aria-label": `${refs.length} papers it cites and ${cites.length} papers citing it, by year. The References and Cited by tabs list them.` });
  s.append(svg("line", { x1: pad, x2: W - pad, y1: base, y2: base, stroke: "var(--line)" }));
  s.append(svg("rect", { x: x(y0) - 2, y: 12, width: 4, height: base - 12, fill: "var(--ink)" }));
  const near = x(y0) > W / 2;
  s.append(svg("text", { x: x(y0) + (near ? -6 : 6), y: 10, "text-anchor": near ? "end" : "start", style: "fill:var(--ink);font-weight:700" }, "This paper"));
  const r = Math.min(4.2, pitch / 2 - 0.6);
  for (const c of cols.values()) {
    const both = cols.has(c.y + "past") && cols.has(c.y + "future");
    const beside = c.y === y0 || both; // keep clear of the marker and of the other colour
    const cx = x(c.y) + (beside ? (c.kind === "past" ? -1 : 1) * (c.y === y0 ? r + 3.5 : r + 0.5) : 0);
    c.items.sort((a, b) => (b.cited_by || 0) - (a.cited_by || 0));
    c.items.slice(0, cap).forEach((w, i) => {
      const cy = base - step * (i + 0.5) - 1;
      s.append(svg("g", { class: "dot", ...hint(`${w.title} (${w.year}${w.cited_by != null ? `, ${plural(w.cited_by, "citation")}` : ""})`, () => open(w)) },
        svg("rect", { x: cx - 5, y: cy - step / 2, width: 10, height: step, fill: "transparent" }), svg("circle", { cx, cy, r, fill: `var(--${c.kind})` })));
    });
    if (c.items.length > cap) s.append(svg("text", { x: cx, y: base - step * cap - 4, "text-anchor": "middle", style: "font-size:9px" }, `+${c.items.length - cap}`));
  }
  const label = (y, t = y) => svg("text", { x: x(y), y: base + 15, "text-anchor": "middle" }, String(t));
  const old = refs.some((w) => w.year < early);
  s.append(label(lo, old ? `≤${lo}` : lo));
  if (y0 - lo > 3 && hi - y0 > 2) s.append(label(y0));
  if (hi - lo > 2) s.append(label(hi));
  const more = total > cites.length ? ` (${cites.length} most cited of ${total.toLocaleString()})` : "";
  return el("figure", {}, s, el("figcaption", { class: "key" },
    el("span", {}, el("i", { style: "background:var(--past)" }), "Papers it cites"), el("span", {}, el("i", { style: "background:var(--future)" }), "Papers that cite it" + more)));
}

/** Simple yearly columns. `part` marks a year that is still running. */
export function bars(data, title, color = "var(--ink)") {
  if (!data?.length) return null;
  const lo = Math.max(data[0].year, data.at(-1).year - 24), hi = data.at(-1).year;
  const by = new Map(data.map((d) => [d.year, d]));
  const all = Array.from({ length: hi - lo + 1 }, (_, i) => by.get(lo + i) || { year: lo + i, count: 0 });
  const W = 440, H = 96, top = 14, w = Math.min(34, W / all.length), max = Math.max(1, ...all.map((d) => d.count));
  const s = svg("svg", { viewBox: `0 0 ${W} ${H + 18}`, role: "img", "aria-label": `${title}: ${all.map((d) => `${d.year} ${d.count}`).join(", ")}` });
  const best = all.reduce((a, b) => (b.count > a.count ? b : a));
  all.forEach((d, i) => {
    const h = d.count ? Math.max(2, (d.count / max) * (H - top)) : 0, x = i * w, rr = Math.min(4, h, (w - 2) / 2), bw = Math.max(1, w - 2);
    s.append(svg("g", hint(`${d.year}: ${d.count.toLocaleString()}${d.part ? " so far" : ""}`),
      svg("rect", { x, y: 0, width: w, height: H, fill: "transparent" }),
      h > 0 && svg("path", { d: `M${x},${H}v${-(h - rr)}q0,${-rr} ${rr},${-rr}h${bw - 2 * rr}q${rr},0 ${rr},${rr}v${h - rr}z`, fill: color, opacity: d.part ? 0.5 : 1 })));
    if (d === best) s.append(svg("text", { x: x + bw / 2, y: H - h - 4, "text-anchor": i === 0 ? "start" : "middle" }, d.count.toLocaleString()));
    if (i === 0 || i === all.length - 1) s.append(svg("text", { x: i ? x + bw : x, y: H + 14, "text-anchor": i ? "end" : "start" }, String(d.year)));
  });
  s.append(svg("line", { x1: 0, x2: all.length * w, y1: H, y2: H, stroke: "var(--line)" }));
  return el("figure", { class: "sec" }, el("h3", {}, title), s, all.some((d) => d.part) && el("figcaption", { class: "small soft" }, "The lighter column is the current year so far."));
}

/** Where a group's colour comes from. Only the three largest groups get one; the rest are grey. */
export const groupColor = (g) => (g != null && g < 3 ? `var(--g${g})` : "var(--gother)");
