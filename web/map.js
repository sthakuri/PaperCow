// The library as a network in space, to turn, move and zoom.
import { ic } from "./icons.js";
import { groupColor } from "./charts.js";
import { el, svg, hint, tip, plural } from "./ui.js";

const W = 900, H = 600, EYE = 3; // how far away the viewer is, in radii of the map

/** Places in a ball of radius 1, from a force simulation started from fixed places, so the same library always gets the same map. */
function layout(count, links, rank) {
  const order = [...Array(count).keys()].sort((i, j) => rank(i) - rank(j) || i - j), p = new Array(count);
  // Start on a sphere, groups next to each other.
  order.forEach((i, r) => { const z = 1 - (2 * r + 1) / count, a = r * 2.39996, s = Math.sqrt(1 - z * z); p[i] = [200 * s * Math.cos(a), 200 * s * Math.sin(a), 200 * z]; });
  const k = 330 / Math.cbrt(Math.max(count, 1));
  for (let it = 0, steps = 300; it < steps; it++) {
    const t = 60 * (1 - it / steps) + 0.5, mv = p.map(() => [0, 0, 0]);
    const push = (i, j, f) => { for (let c = 0; c < 3; c++) { const v = (p[i][c] - p[j][c]) * f; mv[i][c] += v; mv[j][c] -= v; } };
    const far = (i, j) => Math.max(Math.hypot(p[i][0] - p[j][0], p[i][1] - p[j][1], p[i][2] - p[j][2]), 0.5);
    for (let i = 0; i < count; i++) for (let j = i + 1; j < count; j++) { const d = far(i, j); push(i, j, (k * k) / d / d); }
    for (const l of links) push(l.a, l.b, (-far(l.a, l.b) / k) * l.w);
    for (let i = 0; i < count; i++) {
      for (let c = 0; c < 3; c++) mv[i][c] -= p[i][c] * 0.05; // a light pull to the middle keeps loners in view
      const m = Math.hypot(...mv[i]) || 1, s = Math.min(m, t) / m;
      for (let c = 0; c < 3; c++) p[i][c] += mv[i][c] * s;
    }
  }
  // Papers with no links drift far off. Draw distant ones in, so that they don't squeeze the rest into a dot.
  const half = (l) => l.sort((a, b) => a - b)[l.length >> 1] || 0;
  const mid = [0, 1, 2].map((c) => half(p.map((v) => v[c]))), q = p.map((v) => v.map((x, c) => x - mid[c]));
  const usual = half(q.map((v) => Math.hypot(...v))) || 1, near = q.map((v) => v.map((x) => x / (Math.hypot(...v) + usual)));
  const r = Math.max(...near.map((v) => Math.hypot(...v))) || 1;
  return near.map((v) => v.map((x) => x / r));
}

/**
 * Filled dots are your papers, coloured by group and sized by how many of your
 * other papers cite them; lines are direct citations. Hollow dots are papers
 * several of yours cite that aren't in the library. What is nearer is larger
 * and stronger. Drag turns the map; Shift or two fingers move it.
 */
export function libraryMap(d, { open, openMissing }) {
  const N = d.nodes.length, all = N + d.missing.length;
  const links = d.edges.map((e) => ({ a: e.from, b: e.to, w: (e.cites ? 1 : 0) + e.shared * 2, cites: e.cites }));
  d.missing.forEach((m, k) => m.by.forEach((i) => links.push({ a: N + k, b: i, w: 0.4, missing: true })));
  const place = layout(all, links, (i) => (i < N ? d.nodes[i].group ?? 99 : 100));

  const START = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
  let turn = START, zoom = 1, shift = [0, 0];

  const cites = links.filter((l) => l.cites).length;
  const s = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "group", tabindex: "0", "aria-label": `Map of ${plural(N, "paper")} in ${plural(d.groups.length, "group")}, with ${plural(cites, "citation")} between them. Arrow keys turn it, plus and minus zoom. The lists below give the same groups.` });
  const lineLayer = svg("g"), dotLayer = svg("g"), nameLayer = svg("g", { style: "pointer-events:none" });
  s.append(lineLayer, dotLayer, nameLayer);

  // Shared references shape the layout but aren't drawn.
  const lines = links.filter((l) => l.cites || l.missing).map((l) => {
    const n = svg("line", { stroke: l.missing ? "var(--line)" : "var(--soft)", "stroke-dasharray": l.missing ? "3 3" : null });
    lineLayer.append(n);
    return { ...l, n };
  });
  const dots = place.map((_, i) => {
    const m = i >= N && d.missing[i - N], n = d.nodes[i], w = m ? m.work : n.work;
    const r = m ? Math.min(12, 5 + 1.5 * Math.sqrt(m.by.length)) : Math.min(14, 5 + 2 * Math.sqrt(n.cited_in));
    const text = `${w.title} (${w.year || "n.d."}). ` + (m ? `Cited by ${m.by.length} of your papers, not in your library.`
      : `${n.group != null ? d.groups[n.group]?.name : "Not in a group"}${n.cited_in ? `. Cited by ${n.cited_in} of your papers` : ""}.`);
    const go = () => (m ? openMissing(w) : open(n.id));
    const look = m ? { fill: "var(--sheet)", stroke: "var(--soft)", "stroke-width": 1.5, "stroke-dasharray": "2 2" } : { fill: groupColor(n.group), stroke: "var(--sheet)", "stroke-width": 1.5 };
    const g = svg("g", { class: "dot", tabindex: "0", role: "button", "aria-label": text, ...hint(text, go), onkeydown: (e) => { if (e.key === "Enter") { e.stopPropagation(); go(); } } },
      svg("circle", { r: r + 6, fill: "transparent" }), svg("circle", { r, ...look }));
    dotLayer.append(g);
    return g;
  });
  // The three coloured groups carry their name, above their highest paper.
  const names = d.groups.slice(0, 3).map((g) => ({ mine: d.nodes.flatMap((n, i) => (n.group === g.n ? [i] : [])), n: svg("text", { "text-anchor": "middle", class: "glabel" }, g.name) })).filter((g) => g.mine.length);
  nameLayer.append(...names.map((g) => g.n));

  let front = "";
  function draw() {
    // The nearest a dot can come still leaves it inside the frame.
    const size = (H / 2 - 40) * Math.sqrt(1 - 1 / EYE ** 2) * zoom;
    const at = place.map((p) => {
      const [x, y, z] = turn.map((r) => r[0] * p[0] + r[1] * p[1] + r[2] * p[2]), near = EYE / (EYE - z);
      return { x: W / 2 + shift[0] + x * size * near, y: H / 2 + shift[1] + y * size * near, z, k: near * Math.sqrt(zoom), fade: 0.45 + 0.55 * ((z + 1) / 2) };
    });
    for (const l of lines) {
      const a = at[l.a], b = at[l.b];
      for (const [k, v] of [["x1", a.x], ["y1", a.y], ["x2", b.x], ["y2", b.y]]) l.n.setAttribute(k, v.toFixed(1));
      l.n.setAttribute("opacity", (((a.fade + b.fade) / 2) * (l.missing ? 1 : 0.6)).toFixed(2));
      l.n.setAttribute("stroke-width", (0.6 * (a.k + b.k)).toFixed(2));
    }
    at.forEach((q, i) => { dots[i].setAttribute("transform", `translate(${q.x.toFixed(1)} ${q.y.toFixed(1)}) scale(${q.k.toFixed(3)})`); dots[i].setAttribute("opacity", q.fade.toFixed(2)); });
    // Nearer dots go over farther ones. Moving a dot in the page takes the keyboard off it, so give that back.
    const order = at.map((_, i) => i).sort((a, b) => at[a].z - at[b].z), key = order.join();
    if (key !== front) { front = key; const f = document.activeElement; dotLayer.append(...order.map((i) => dots[i])); if (dots.includes(f)) f.focus({ preventScroll: true }); }
    for (const g of names) {
      const xs = g.mine.map((i) => at[i]);
      g.n.setAttribute("x", Math.max(80, Math.min(W - 80, xs.reduce((a, q) => a + q.x, 0) / xs.length)).toFixed(1));
      g.n.setAttribute("y", Math.max(16, Math.min(H - 8, Math.min(...xs.map((q) => q.y)) - 20)).toFixed(1));
    }
  }
  let frame = 0;
  const redraw = () => { frame ||= requestAnimationFrame(() => { frame = 0; draw(); }); };
  /** Turn by angles around the screen's own axes, whichever way the map is facing. */
  function rotate(ax, ay) {
    const [c, n] = [Math.cos(ay), Math.sin(ay)], [C, S] = [Math.cos(ax), Math.sin(ax)], [x, y, z] = turn;
    const x1 = x.map((v, i) => c * v + n * z[i]), z1 = z.map((v, i) => c * v - n * x[i]);
    turn = [x1, y.map((v, i) => C * v - S * z1[i]), z1.map((v, i) => C * v + S * y[i])];
    redraw();
  }
  const scale = (f) => { zoom = Math.max(0.5, Math.min(6, zoom * f)); redraw(); };
  const reset = () => { turn = START; zoom = 1; shift = [0, 0]; redraw(); };

  // ---- mouse, pen and fingers ----
  const held = new Map();
  let from = null, moving = false;
  const unit = () => { const r = s.getBoundingClientRect(); return 1 / Math.min(r.width / W, r.height / H); }; // units of the drawing in a pixel
  s.onpointerdown = (e) => {
    if (e.button) return;
    held.set(e.pointerId, [e.clientX, e.clientY]);
    if (held.size === 1) { from = [e.clientX, e.clientY]; moving = false; }
  };
  s.onpointermove = (e) => {
    const was = held.get(e.pointerId);
    if (!was) return;
    if (!moving) {
      if (Math.hypot(e.clientX - from[0], e.clientY - from[1]) < 5 && held.size < 2) return; // still a click
      moving = true;
      s.classList.add("moving");
    }
    try { s.setPointerCapture(e.pointerId); } catch { /* it has just left */ }
    tip();
    const now = [e.clientX, e.clientY], dx = now[0] - was[0], dy = now[1] - was[1];
    if (held.size === 1 && !e.shiftKey) rotate(-dy * 0.008, dx * 0.008);
    else {
      const u = unit() / held.size;
      shift = [shift[0] + dx * u, shift[1] + dy * u];
      const other = [...held].find(([id]) => id !== e.pointerId)?.[1];
      if (other) scale(Math.hypot(now[0] - other[0], now[1] - other[1]) / (Math.hypot(was[0] - other[0], was[1] - other[1]) || 1));
      redraw();
    }
    held.set(e.pointerId, now);
  };
  const up = (e) => { held.delete(e.pointerId); if (!held.size) s.classList.remove("moving"); };
  s.onpointerup = s.onpointercancel = up;
  s.onpointerleave = (e) => { if (!moving) up(e); };
  // A pinch on a touchpad comes as a wheel with Ctrl. A plain wheel goes on scrolling the page.
  s.addEventListener("wheel", (e) => { if (e.ctrlKey) { e.preventDefault(); scale(Math.exp(-Math.max(-50, Math.min(50, e.deltaY)) * 0.01)); } }, { passive: false });
  s.onkeydown = (e) => {
    const t = { ArrowLeft: [0, -0.15], ArrowRight: [0, 0.15], ArrowUp: [0.15, 0], ArrowDown: [-0.15, 0] }[e.key];
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (t) rotate(...t);
    else if (e.key === "+" || e.key === "=") scale(1.25);
    else if (e.key === "-") scale(0.8);
    else return;
    e.preventDefault();
  };
  draw();

  const others = d.nodes.some((n) => n.group == null || n.group >= 3);
  const button = (icon, label, onclick) => el("button", { class: "btn", onclick }, ic(icon, label));
  return el("figure", { class: "map" }, el("div", { class: "row mapTools" }, button("zoomOut", "Zoom out", () => scale(0.8)), button("zoomIn", "Zoom in", () => scale(1.25)), button("undo", "Back to the first view", reset)), s, el("figcaption", { class: "key" },
    d.groups.slice(0, 3).map((g) => el("span", {}, el("i", { style: `background:${groupColor(g.n)}` }), `${g.name} (${g.size})`)),
    others && el("span", {}, el("i", { style: "background:var(--gother)" }), "Other papers"),
    d.missing.length > 0 && el("span", {}, el("i", { style: "background:transparent;border:1.5px dashed var(--soft)" }), "Often cited by yours, not in your library"),
    el("span", {}, "Lines: one paper cites the other. Larger dots are nearer, or cited by more of your papers.")));
}
