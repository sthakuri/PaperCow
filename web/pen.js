// The pen on the PDF: select, highlight, draw and erase. Fingers scroll, zoom and, held down, select. The mouse works as before.
import { ic } from "./icons.js";
import { S, say, flash, tell } from "./app.js";
import { api, el, fill, svg } from "./ui.js";
import { highlight, penColors, unhighlight } from "./notes.js";
import { rgb } from "./annotate.js";

const TOOLS = { select: "Select text", highlight: "Highlight", draw: "Draw", erase: "Erase" };
const FACES = { select: "select", highlight: "highlight", draw: "pencil", erase: "eraser" };
const INKS = { black: "#1b2733", blue: "#1d5fd1", red: "#c8281e", green: "#1d7a3a" };
const WIDTHS = { 2: "Thin", 3.5: "Medium", 7: "Thick" }; // thousandths of the page's width
const RUB = 9, SLOP = 5; // in pixels: how far the eraser reaches, and how far a tap may wander

const kept = (k, all, or) => { try { return localStorage[k] in all ? localStorage[k] : or; } catch { return or; } };
const keep = (k, v) => { try { localStorage[k] = v; } catch { /* private mode */ } };

/** A line as pieces of even width, following the pressure. `w` and `h` are the page's size in the units wanted. */
function pieces({ points: p, width }, w, h) {
  const out = [];
  for (let i = 0; i < p.length; i += 3) {
    const level = Math.round(p[i + 2] * 8), at = [p[i] * w, p[i + 1] * h], last = out.at(-1);
    if (last?.level === level) { last.at.push(at); continue; }
    out.push({ level, width: ((width * w) / 1000) * (0.5 + level / 8), at: last ? [last.at.at(-1), at] : [at] });
  }
  // A dot needs some length to be drawn.
  if (out.length === 1 && out[0].at.length === 1) { const [x, y] = out[0].at[0]; out[0].at.push([x + 0.01, y]); }
  return out;
}

export function createPen($, reader) {
  const box = $("viewerBox"), bar = $("penBar");
  let tool = kept("penTool", TOOLS, "select"), ink = kept("ink", INKS, "black"), width = kept("inkWidth", WIDTHS, "3.5");
  let lines = [], past = [], paper = 0, act = null, quiet = false;

  // ---- the bar, shown only while a pen is in use: its tools do nothing for a mouse ----
  function controls() {
    fill(bar, Object.entries(TOOLS).map(([k, name]) => el("button", { class: "btn", "aria-pressed": String(k === tool), onclick: () => { tool = k; keep("penTool", k); controls(); } }, ic(FACES[k], name))),
      tool === "highlight" && penColors(controls),
      tool === "draw" && [el("span", { class: "swatches", role: "group", "aria-label": "Pen color" }, Object.entries(INKS).map(([k, c]) =>
        el("button", { class: "swatch", style: "background:" + c, title: k, "aria-label": k, "aria-pressed": String(k === ink), onclick: () => { ink = k; keep("ink", k); controls(); } }))),
        el("select", { "aria-label": "Line width", onchange: (e) => { width = e.target.value; keep("inkWidth", width); } }, Object.entries(WIDTHS).map(([k, name]) => el("option", { value: k, selected: k === width }, name)))],
      el("span", { class: "gap" }), el("button", { class: "btn", disabled: !past.length, onclick: undo }, ic("undo", "Undo")));
  }
  let penAt = 0, moved = 0;
  function seen(e) {
    if (e.pointerType === "pen") {
      penAt = e.timeStamp;
      moved = 0;
      if (bar.hidden) { controls(); bar.hidden = false; }
    } else if (e.pointerType === "mouse" && !bar.hidden && !act && e.timeStamp - penAt > 500) {
      // Only when the mouse is really moved. Lifting the pen can leave a stray mouse event behind.
      moved += Math.abs(e.movementX) + Math.abs(e.movementY);
      if (moved > 10 || e.type === "pointerdown") bar.hidden = true;
    }
    // Fingers change nothing: they scroll the page between two strokes of the pen.
  }
  addEventListener("pointermove", seen);
  addEventListener("pointerdown", seen);
  try { localStorage.removeItem("pen"); } catch { /* private mode */ } // earlier versions showed the bar for good

  function did(steps) { if (steps.length) { past.push(steps); if (past.length > 100) past.shift(); controls(); } }
  async function undo() {
    const steps = past.pop();
    controls();
    for (const s of steps?.reverse() || []) await s();
  }
  addEventListener("keydown", (e) => {
    if (!(e.ctrlKey || e.metaKey) || e.shiftKey || e.altKey || e.key.toLowerCase() !== "z" || !past.length || act || $("desk").hidden || $("dlg").open || e.target.closest?.("input, textarea, select")) return;
    e.preventDefault();
    undo();
  });

  // ---- lines ----
  const pageOf = (n) => box.querySelector(`.page[data-page-number="${n}"]`);
  function trace(l, layer) {
    const h = layer.viewBox.baseVal.height;
    l.node ??= svg("g", { stroke: INKS[l.color] });
    l.node.replaceChildren(...pieces(l, 1000, h).map((p) => svg("polyline", { "stroke-width": p.width.toFixed(2), points: p.at.map(([x, y]) => x.toFixed(2) + "," + y.toFixed(2)).join(" ") })));
    if (l.node.parentNode !== layer) layer.append(l.node);
  }
  /** Put a page's lines on it, after it was drawn or its lines changed. */
  function draw(page, n) {
    page.querySelector(".inkLayer")?.remove();
    const mine = lines.filter((l) => l.page === n);
    if (!mine.length) return;
    const layer = layerOf(page);
    for (const l of mine) trace(l, layer);
  }
  function layerOf(page) {
    let s = page.querySelector(".inkLayer");
    if (!s) page.append(s = svg("svg", { class: "inkLayer", viewBox: `0 0 1000 ${(1000 * page.clientHeight) / page.clientWidth}`, preserveAspectRatio: "none", "aria-hidden": "true" }));
    return s;
  }
  /** Lines on the picture of a page that goes to the printer. */
  function paint(g, n, w, h) {
    g.save();
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.globalCompositeOperation = "source-over";
    g.lineCap = g.lineJoin = "round";
    for (const l of lines) if (l.page === n) for (const p of pieces(l, w, h)) {
      g.strokeStyle = INKS[l.color];
      g.lineWidth = p.width;
      g.beginPath();
      p.at.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y)));
      g.stroke();
    }
    g.restore();
  }
  function show(l) {
    if (!lines.includes(l)) lines.push(l);
    const page = pageOf(l.page);
    if (page?.querySelector("canvas")) trace(l, layerOf(page));
  }
  function hide(l) { lines = lines.filter((x) => x !== l); l.node?.remove(); }

  async function save(l) {
    const id = paper;
    show(l);
    l.saved = api(`/papers/${id}/ink`, { page: l.page, color: l.color, width: l.width, points: l.points }).then((d) => { l.id = d.id; });
    try { await l.saved; tell(id, "ink"); } catch (e) { if (paper === id) hide(l); say("That line could not be saved: " + e.message, true); }
  }
  async function drop(l) {
    const id = paper;
    hide(l);
    try {
      await l.saved?.catch(() => {}); // it may still be on its way
      const old = l.id;
      if (old) await api(`/papers/${id}/ink/${old}`, null, "DELETE");
      if (old) tell(id, "ink");
      if (l.id === old) l.id = 0; // unless it was brought back meanwhile
    } catch (e) { if (paper === id) show(l); say("That line could not be erased: " + e.message, true); }
  }

  async function load() {
    const id = S.id;
    if (paper !== id) { for (const l of lines) l.node?.remove(); lines = []; past = []; act = null; if (!bar.hidden) controls(); }
    paper = id;
    const known = new Set(lines.map((l) => l.id).filter(Boolean));
    try {
      const d = await api(`/papers/${id}/ink`);
      if (paper !== id) return;
      // Keep what was drawn while the answer was on its way.
      const have = new Set(lines.map((l) => l.id)), still = new Set(d.lines.map((l) => l.id));
      // Lines erased elsewhere, where the same paper is open too.
      for (const l of lines.filter((l) => known.has(l.id) && !still.has(l.id))) hide(l);
      lines = [...d.lines.filter((l) => !have.has(l.id)), ...lines];
      for (const page of box.querySelectorAll(".page")) if (page.querySelector("canvas")) draw(page, +page.dataset.pageNumber);
    } catch (e) { say(e.message, true); }
  }

  // ---- what the pen does while it is down ----
  const clamp = (v) => Math.round(Math.max(0, Math.min(1, v)) * 1e5) / 1e5;
  function stroke(e) {
    const r = act.rect, p = act.line.points;
    for (const m of e.getCoalescedEvents?.().length ? e.getCoalescedEvents() : [e]) {
      const x = clamp((m.clientX - r.left) / r.width), y = clamp((m.clientY - r.top) / r.height), n = p.length;
      if (n && Math.hypot((x - p[n - 3]) * r.width, (y - p[n - 2]) * r.height) < 0.7) continue;
      p.push(x, y, Math.round((m.pressure || 0.5) * 100) / 100);
    }
    act.frame ||= requestAnimationFrame(() => { if (act?.line) { act.frame = 0; show(act.line); } });
  }

  function rub(e) {
    const { page, n, steps } = act, r = page.getBoundingClientRect();
    for (const m of e.getCoalescedEvents?.().length ? e.getCoalescedEvents() : [e]) {
      const x = m.clientX - r.left, y = m.clientY - r.top;
      for (const l of lines.filter((l) => l.page === n)) {
        if (!near(l, x, y, r)) continue;
        drop(l);
        steps.push(() => save(l));
      }
      const hit = reader.markAt(page, m.clientX, m.clientY)?.mark;
      if (!hit || act.gone.has(hit.id)) continue;
      act.gone.add(hit.id);
      if (hit.note) { flash("That highlight has a note, so it was kept. Tap it to delete it."); continue; }
      unhighlight(hit);
      steps.push(() => highlight([{ page: hit.page, quote: hit.quote, nth: hit.nth }], hit.color));
    }
  }
  function near({ points: p, width }, x, y, r) {
    const reach = RUB + (width * r.width) / 2000;
    for (let i = 0; i < p.length; i += 3) {
      const j = Math.max(0, i - 3), ax = p[j] * r.width, ay = p[j + 1] * r.height, dx = p[i] * r.width - ax, dy = p[i + 1] * r.height - ay;
      const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
      if (Math.hypot(ax + t * dx - x, ay + t * dy - y) <= reach) return true;
    }
    return false;
  }

  /** The place in the text nearest to a point, as [node, offset, distance]. `seen` keeps where the words of each page are. The browser's own answer is wrong between lines and columns. */
  function caret(x, y, seen) {
    const page = [...box.querySelectorAll(".page")].find((p) => { const r = p.getBoundingClientRect(); return y >= r.top && y <= r.bottom; }), layer = page?.querySelector(".textLayer");
    if (!layer) return null;
    let words = seen.get(page);
    if (!words) {
      words = [];
      const walk = document.createTreeWalker(layer, NodeFilter.SHOW_TEXT);
      for (let n; (n = walk.nextNode());) { const r = n.parentElement.getBoundingClientRect(); if (r.width && n.data.trim()) words.push([n, r]); }
      seen.set(page, words);
    }
    let best = null, least = Infinity;
    for (const [n, r] of words) {
      const d = Math.max(r.left - x, x - r.right, 0) + 3 * Math.max(r.top - y, y - r.bottom, 0);
      if (d < least) { least = d; best = n; }
    }
    if (!best) return null;
    const range = document.createRange(), right = (i) => { if (!i) return best.parentElement.getBoundingClientRect().left; range.setStart(best, 0); range.setEnd(best, i); return range.getBoundingClientRect().right; };
    let a = 0, b = best.data.length;
    while (a < b) { const m = (a + b) >> 1; if ((right(m) + right(m + 1)) / 2 < x) a = m + 1; else b = m; }
    if (/[\udc00-\udfff]/.test(best.data[a] || "")) a++; // not in the middle of a character
    return [best, a, least];
  }
  function sweep(e) {
    act.from ??= caret(act.x, act.y, act.words);
    const to = caret(e.clientX, e.clientY, act.words);
    if (act.from && to) getSelection().setBaseAndExtent(act.from[0], act.from[1], to[0], to[1]);
  }

  function begin(e) {
    const page = e.target.closest?.(".page");
    if (!page || act) return;
    // The other end of the pen erases. The side button selects, or highlights when the pen already selects.
    const does = e.buttons & 32 ? "erase" : e.buttons & 2 ? (tool === "select" ? "highlight" : "select") : tool;
    e.preventDefault();
    document.activeElement?.blur?.();
    getSelection().removeAllRanges();
    act = { does, page, n: +page.dataset.pageNumber, pointer: e.pointerId, x: e.clientX, y: e.clientY, rect: page.getBoundingClientRect(), steps: [], gone: new Set(), words: new Map(), moved: false };
    if (does === "draw") { act.line = { page: act.n, color: ink, width: +width, points: [] }; stroke(e); hold(); }
    if (does === "erase") { rub(e); hold(); }
  }
  /** From here on this is a stroke, not a tap. */
  function hold() {
    act.moved = quiet = true;
    try { box.setPointerCapture(act.pointer); } catch { /* the pen has just left */ }
  }
  box.addEventListener("pointerdown", (e) => {
    quiet = false;
    if (e.pointerType === "touch") box.classList.remove("pen");
    if (e.pointerType === "pen" && e.pressure) begin(e);
  });
  box.addEventListener("pointermove", (e) => {
    if (e.pointerType !== "pen") return;
    // Seen above the page before it lands, so that the page doesn't scroll under it.
    if (!act) box.classList.toggle("pen", !!e.target.closest?.(".page"));
    // With the side button held, the pen can land without a pointerdown of its own.
    if (!act && e.buttons && e.pressure) begin(e);
    if (!act || e.pointerId !== act.pointer) return;
    if (!act.moved) { if (Math.hypot(e.clientX - act.x, e.clientY - act.y) < SLOP) return; hold(); }
    (act.does === "draw" ? stroke : act.does === "erase" ? rub : sweep)(e);
  });
  box.addEventListener("pointerleave", (e) => { if (e.pointerType === "pen" && !act) box.classList.remove("pen"); });
  // Some browsers scroll with a pen all the same; a tap still has to become a click, so stop only the moving.
  box.addEventListener("touchmove", (e) => { if (act && e.cancelable) e.preventDefault(); }, { passive: false });
  async function end(e) {
    if (!act || e.pointerId !== act.pointer) return;
    const a = act;
    act = null;
    setTimeout(() => { if (!act) quiet = false; }, 60); // the click, if any, comes right away
    cancelAnimationFrame(a.frame);
    if (a.line) { did([() => drop(a.line)]); return save(a.line); }
    if (a.does === "erase") return did(a.steps);
    if (!a.moved) return;
    if (!a.from) return flash("There is no text here to select");
    if (a.does !== "highlight") return; // the reader offers what to do with a selection
    const parts = reader.selected();
    getSelection().removeAllRanges();
    if (e.type === "pointercancel" || !parts.length) return;
    const id = paper, made = await highlight(parts);
    // Undo leaves a highlight alone once it has a note.
    if (made && paper === id) did([async () => { for (const n of made) if (S.data.notes?.notes.some((x) => x.id === n.id && !x.note)) await unhighlight(n); }]);
  }
  addEventListener("pointerup", end);
  addEventListener("pointercancel", end);
  // A stroke that ends on a link or a highlight is not a click on it.
  $("reader").addEventListener("click", (e) => { if (quiet && box.contains(e.target)) { quiet = false; e.preventDefault(); e.stopImmediatePropagation(); } }, true);

  // ---- a finger held down selects the word under it, and more when it then moves ----
  let held = null, timer = 0, from = [0, 0];
  const LETTER = /[\p{L}\p{N}\p{M}'’-]/u;
  function word(x, y) {
    const words = new Map(), at = caret(x, y, words);
    if (!at || at[2] > 12) return;
    const [node, i] = at, t = node.data;
    let a = i, b = i;
    while (a > 0 && LETTER.test(t[a - 1])) a--;
    while (b < t.length && LETTER.test(t[b])) b++;
    if (a === b) return;
    getSelection().setBaseAndExtent(node, a, node, b);
    held = { words, node, a, b };
  }
  box.addEventListener("touchstart", (e) => {
    clearTimeout(timer);
    held = null;
    const t = e.touches[0];
    if (e.touches.length !== 1 || act || t.target.closest?.("a, button")) return;
    timer = setTimeout(() => { if (!act) word(t.clientX, t.clientY); }, 450);
    from = [t.clientX, t.clientY];
  }, { passive: true });
  box.addEventListener("touchmove", (e) => {
    const t = e.touches[0];
    if (!held) { if (Math.hypot(t.clientX - from[0], t.clientY - from[1]) > 8) clearTimeout(timer); return; }
    if (e.cancelable) e.preventDefault(); // select, don't scroll
    if (Math.hypot(t.clientX - from[0], t.clientY - from[1]) < 8) return;
    const to = caret(t.clientX, t.clientY, held.words);
    if (!to) return;
    // Going back, keep the first word by starting from its end.
    const back = to[0] === held.node ? to[1] < held.a : !!(held.node.compareDocumentPosition(to[0]) & Node.DOCUMENT_POSITION_PRECEDING);
    getSelection().setBaseAndExtent(held.node, back ? held.b : held.a, to[0], to[1]);
  }, { passive: false });
  // Lifting the finger would count as a tap, which clears the selection.
  box.addEventListener("touchend", (e) => { clearTimeout(timer); if (held && e.cancelable) e.preventDefault(); held = null; }, { passive: false });
  box.addEventListener("touchcancel", () => { clearTimeout(timer); held = null; });

  return { load, draw, paint, drawn: () => lines.length > 0,
    /** The lines as they are saved, and the colors by name, for a copy of the PDF. */
    lines: () => lines, inks: Object.fromEntries(Object.entries(INKS).map(([k, c]) => [k, rgb(c)])) };
}
