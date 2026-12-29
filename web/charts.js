import { el, svg, tip, plural } from "./ui.js";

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
      s.append(svg("g", { class: "dot", onclick: () => { tip(); open(w); }, onpointermove: (e) => tip(e, `${w.title} (${w.year}${w.cited_by != null ? `, ${plural(w.cited_by, "citation")}` : ""})`), onpointerleave: () => tip() },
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
    s.append(svg("g", { onpointermove: (e) => tip(e, `${d.year}: ${d.count.toLocaleString()}${d.part ? " so far" : ""}`), onpointerleave: () => tip() },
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

/**
 * The library as a network. Filled dots are your papers, coloured by group and
 * sized by how many of your other papers cite them; lines are direct citations.
 * Hollow dots are papers several of yours cite that aren't in the library.
 * The layout is a force simulation started from fixed places, so the same
 * library is always drawn the same way.
 */
export function libraryMap(d, { open, openMissing }) {
  const W = 900, H = 540, pad = 34;
  const N = d.nodes.length, all = N + d.missing.length;
  const links = d.edges.map((e) => ({ a: e.from, b: e.to, w: (e.cites ? 1 : 0) + e.shared * 2, cites: e.cites }));
  d.missing.forEach((m, k) => m.by.forEach((i) => links.push({ a: N + k, b: i, w: 0.4, missing: true })));

  // Start on a circle, groups next to each other.
  const order = [...Array(all).keys()].sort((i, j) => key(i) - key(j) || i - j);
  function key(i) { return i < N ? (d.nodes[i].group ?? 99) : 100; }
  const p = new Array(all);
  order.forEach((i, r) => { const a = (2 * Math.PI * r) / all; p[i] = { x: Math.cos(a) * W * 0.35, y: Math.sin(a) * H * 0.35 }; });
  const k = Math.sqrt((W * H) / Math.max(all, 1)) * 0.55;
  for (let it = 0, steps = 320; it < steps; it++) {
    const t = (W / 12) * (1 - it / steps) + 0.5, mv = p.map(() => ({ x: 0, y: 0 }));
    for (let i = 0; i < all; i++) for (let j = i + 1; j < all; j++) {
      const dx = p[i].x - p[j].x, dy = p[i].y - p[j].y, dd = Math.max(Math.hypot(dx, dy), 0.5), f = (k * k) / dd / dd;
      mv[i].x += dx * f; mv[i].y += dy * f; mv[j].x -= dx * f; mv[j].y -= dy * f;
    }
    for (const l of links) {
      const dx = p[l.a].x - p[l.b].x, dy = p[l.a].y - p[l.b].y, dd = Math.max(Math.hypot(dx, dy), 0.5), f = (dd / k) * l.w;
      mv[l.a].x -= dx * f; mv[l.a].y -= dy * f; mv[l.b].x += dx * f; mv[l.b].y += dy * f;
    }
    for (let i = 0; i < all; i++) {
      mv[i].x -= p[i].x * 0.03; mv[i].y -= p[i].y * 0.03 * (W / H); // a light pull to the middle keeps loners in view
      const m = Math.hypot(mv[i].x, mv[i].y) || 1, s = Math.min(m, t) / m;
      p[i].x += mv[i].x * s; p[i].y += mv[i].y * s;
    }
  }
  const xs = p.map((q) => q.x), ys = p.map((q) => q.y);
  const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const sc = Math.min((W - 2 * pad) / (x1 - x0 || 1), (H - 2 * pad) / (y1 - y0 || 1));
  // A flat layout gets a shorter map rather than empty bands above and below.
  const Hv = Math.round(Math.max(260, Math.min(H, (y1 - y0) * sc + 2 * pad)));
  const at = p.map((q) => ({ x: W / 2 + (q.x - (x0 + x1) / 2) * sc, y: Hv / 2 + (q.y - (y0 + y1) / 2) * sc }));

  const cites = links.filter((l) => l.cites).length;
  const s = svg("svg", { viewBox: `0 0 ${W} ${Hv}`, role: "img", "aria-label": `Map of ${plural(N, "paper")} in ${plural(d.groups.length, "group")}, with ${plural(cites, "citation")} between them. The lists below give the same groups.` });
  for (const l of links) {
    if (!l.cites && !l.missing) continue; // shared references shape the layout but aren't drawn
    s.append(svg("line", { x1: at[l.a].x, y1: at[l.a].y, x2: at[l.b].x, y2: at[l.b].y, stroke: l.missing ? "var(--line)" : "var(--soft)", "stroke-width": l.missing ? 1 : 1.2, "stroke-dasharray": l.missing ? "3 3" : null, opacity: l.missing ? 1 : 0.55 }));
  }
  const hover = (g, text, go) => {
    g.setAttribute("tabindex", "0");
    g.setAttribute("aria-label", text);
    g.onpointermove = (e) => tip(e, text);
    g.onpointerleave = () => tip();
    g.onclick = () => { tip(); go(); };
    g.onkeydown = (e) => { if (e.key === "Enter") go(); };
  };
  const groupName = (g) => d.groups[g]?.name;
  d.missing.forEach((m, j) => {
    const q = at[N + j], r = Math.min(12, 5 + 1.5 * Math.sqrt(m.by.length));
    const g = svg("g", { class: "dot" }, svg("circle", { cx: q.x, cy: q.y, r: r + 6, fill: "transparent" }),
      svg("circle", { cx: q.x, cy: q.y, r, fill: "var(--sheet)", stroke: "var(--soft)", "stroke-width": 1.5, "stroke-dasharray": "2 2" }));
    hover(g, `${m.work.title} (${m.work.year || "n.d."}). Cited by ${m.by.length} of your papers, not in your library.`, () => openMissing(m.work));
    s.append(g);
  });
  d.nodes.forEach((n, i) => {
    const q = at[i], r = Math.min(14, 5 + 2 * Math.sqrt(n.cited_in));
    const g = svg("g", { class: "dot" }, svg("circle", { cx: q.x, cy: q.y, r: r + 6, fill: "transparent" }),
      svg("circle", { cx: q.x, cy: q.y, r, fill: groupColor(n.group), stroke: "var(--sheet)", "stroke-width": 2 }));
    const where = n.group != null ? groupName(n.group) : "Not in a group";
    hover(g, `${n.work.title} (${n.work.year || "n.d."}). ${where}${n.cited_in ? `. Cited by ${n.cited_in} of your papers` : ""}.`, () => open(n.id));
    s.append(g);
  });
  // Name the coloured groups on the map, above their highest paper.
  for (const grp of d.groups.slice(0, 3)) {
    const mine = d.nodes.map((n, i) => [n, at[i]]).filter(([n]) => n.group === grp.n);
    if (!mine.length) continue;
    const cx = mine.reduce((a, [, q]) => a + q.x, 0) / mine.length, top = Math.min(...mine.map(([, q]) => q.y));
    s.append(svg("text", { x: Math.max(70, Math.min(W - 70, cx)), y: Math.max(14, top - 18), "text-anchor": "middle", class: "glabel" }, grp.name));
  }
  const others = d.nodes.some((n) => n.group == null || n.group >= 3);
  return el("figure", { class: "map" }, s, el("figcaption", { class: "key" },
    d.groups.slice(0, 3).map((g) => el("span", {}, el("i", { style: `background:${groupColor(g.n)}` }), `${g.name} (${g.size})`)),
    others && el("span", {}, el("i", { style: "background:var(--gother)" }), "Other papers"),
    d.missing.length > 0 && el("span", {}, el("i", { style: "background:transparent;border:1.5px dashed var(--soft)" }), "Often cited by yours, not in your library"),
    el("span", {}, "Lines: one paper cites the other. Larger dots are cited by more of your papers.")));
}
