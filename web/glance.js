// Pointing at "Figure 3" or "Section 4.1" in the text shows it, without leaving the page.
import { hidePop, popAt } from "./app.js";
import { el } from "./ui.js";
import { linesOf } from "./outline.js";
import { mentions, sectionOf, figureOf, figureBox, sectionBox } from "./refs.js";

const pop = document.getElementById("pop");
const shown = () => !pop.hidden && pop.classList.contains("glance");

/** `of` gives the open PDF, its sections and its figures; `go` goes to a place: {page, quote} or {section}. */
export function createGlance(box, of, go) {
  let over = null, timer = 0, turn = 0;
  const pictures = new Map(), texts = new Map();

  function close() { turn++; clearTimeout(timer); over = null; if (shown()) hidePop(); }
  function reset() { close(); pictures.clear(); texts.clear(); }

  function targetOf({ kind, num }) {
    if (kind === "section") { const s = sectionOf(of.sections(), num); return s && { section: s, page: s.page, title: s.title }; }
    const f = figureOf(of.figures(), kind, num);
    return f && { figure: f, page: f.page, title: f.label };
  }

  /** Mark the mentions on a page that lead somewhere. The marks lie under the pointer but take no clicks, so the text can still be selected. */
  function draw(page) {
    page.querySelector(".refLayer")?.remove();
    const layer = page.querySelector(".textLayer");
    if (!layer || !(of.sections().length || of.figures().length)) return;
    const at = [], walk = document.createTreeWalker(layer, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
    let text = "";
    for (let n; (n = walk.nextNode());) {
      if (n.nodeName === "BR") { text += "\n"; at.push(null); }
      if (n.nodeType === Node.TEXT_NODE) for (let i = 0; i < n.data.length; i++) { text += n.data[i]; at.push([n, i]); }
    }
    const sheet = page.getBoundingClientRect(), range = document.createRange(), marks = [];
    for (const m of mentions(text)) {
      const to = targetOf(m);
      if (!to) continue;
      for (let a = m.from; a < m.to;) {
        if (!at[a]) { a++; continue; }
        let b = a;
        while (b + 1 < m.to && at[b + 1]?.[0] === at[a][0]) b++;
        if (text.slice(a, b + 1).trim()) {
          range.setStart(...at[a]);
          range.setEnd(at[b][0], at[b][1] + 1);
          const r = range.getBoundingClientRect(), pc = (v, t) => (100 * v) / t + "%";
          const i = el("i", { style: `left:${pc(r.left - sheet.left, sheet.width)};top:${pc(r.top - sheet.top, sheet.height)};width:${pc(r.width, sheet.width)};height:${pc(r.height, sheet.height)}` });
          i.to = to;
          i.of = m;
          if (r.width) marks.push(i);
        }
        a = b + 1;
      }
    }
    if (marks.length) page.append(el("div", { class: "refLayer" }, marks));
  }

  function hit(e) {
    for (const i of e.target.closest?.(".page")?.querySelectorAll(".refLayer i") || []) {
      const r = i.getBoundingClientRect();
      if (e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom) return { to: i.to, key: i.of, x: r.left, y: r.bottom };
    }
    return null;
  }

  async function linesAt(n) {
    if (!texts.has(n)) texts.set(n, linesOf((await (await of.doc().getPage(n)).getTextContent()).items, n));
    return texts.get(n);
  }
  /** The part of the page that is asked for, as a picture `wide` pixels across. */
  async function picture(to, wide) {
    const d = of.doc(), page = await d.getPage(to.page), plain = page.getViewport({ scale: 1 }), near = [];
    for (let n = Math.max(1, to.page - 1); n <= Math.min(d.numPages, to.page + 1); n++) near.push(...await linesAt(n));
    const lines = await linesAt(to.page);
    let part = null;
    if (to.figure) part = figureBox(lines, to.figure, page.view, near);
    else { const [x, y] = plain.convertToPdfPoint(to.section.x * plain.width, to.section.y * plain.height); part = sectionBox(lines, to.section.x ? x : null, y, page.view, near); }
    // A page that is turned, or a caption that can't be found: show all of it.
    if (!part || page.rotate % 360) part = page.view;
    const [ax, ay] = plain.convertToViewportPoint(part[0], part[1]), [bx, by] = plain.convertToViewportPoint(part[2], part[3]), x0 = Math.max(0, Math.min(ax, bx)), y0 = Math.max(0, Math.min(ay, by));
    const w = Math.min(plain.width, Math.max(ax, bx)) - x0, h = Math.min(plain.height, Math.max(ay, by)) - y0;
    const scale = (wide * Math.min(2, devicePixelRatio || 1)) / w, canvas = document.createElement("canvas");
    canvas.width = Math.round(w * scale);
    canvas.height = Math.round(h * scale);
    await page.render({ canvas, viewport: page.getViewport({ scale, offsetX: -x0 * scale, offsetY: -y0 * scale }), background: "#fff" }).promise;
    return trimmed(canvas);
  }

  async function open(h, touch) {
    const me = ++turn, { to } = h, key = to.figure || to.section;
    // Something the user is writing in stays.
    if (!pop.hidden && !shown()) return;
    const wide = Math.min(560, innerWidth - 40);
    const draw = (body) => popAt(h.x, h.y - 8, to.title, "glance", el("div", { class: "row" }, el("strong", {}, to.title), el("span", { class: "small soft" }, "p. " + to.page), el("span", { class: "gap" }),
      el("button", { class: "text small", onclick: () => { close(); go(to); } }, "Go there")), body);
    if (touch || !pictures.has(key)) draw(el("p", { class: "small soft", role: "status" }, "Loading…"));
    try {
      if (!pictures.has(key)) {
        const p = await picture(to, wide);
        if (me !== turn) return;
        if (pictures.size > 15) pictures.delete(pictures.keys().next().value);
        pictures.set(key, p);
      }
      if (me === turn) draw(pictures.get(key));
    } catch { if (me === turn) draw(el("p", { class: "small soft" }, "It could not be shown here.")); }
  }

  const later = (ms, f) => { clearTimeout(timer); timer = setTimeout(f, ms); };
  const leave = () => { if (over) { over = null; later(250, close); } };
  box.addEventListener("pointermove", (e) => {
    if (e.pointerType !== "mouse") return;
    const h = e.buttons ? null : hit(e);
    if (!h) return leave();
    if (over === h.key) return;
    over = h.key;
    later(250, () => open(h));
  });
  box.addEventListener("pointerleave", leave);
  box.addEventListener("scroll", () => { if (over || shown()) close(); }, { passive: true });
  pop.addEventListener("pointerenter", () => { if (shown()) clearTimeout(timer); });
  pop.addEventListener("pointerleave", (e) => { if (shown() && e.pointerType === "mouse") { over = null; later(250, close); } });

  /** A click on the page. The mouse has seen the preview, so it goes there; a finger sees it first. */
  function click(e) {
    const h = hit(e);
    if (!h) return false;
    clearTimeout(timer);
    if (e.pointerType === "touch" || e.pointerType === "pen") { over = h.key; open(h, true); } else { close(); go(h.to); }
    return true;
  }
  return { draw, click, reset };
}

/** Without the empty paper around it. */
function trimmed(c) {
  const { width: w, height: h } = c, d = new Uint32Array(c.getContext("2d").getImageData(0, 0, w, h).data.buffer), pad = 8;
  let x0 = w, x1 = 0, y0 = h, y1 = 0;
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if ((d[y * w + x] & 0xf0f0f0) !== 0xf0f0f0) { if (x < x0) x0 = x; if (x > x1) x1 = x; if (y < y0) y0 = y; y1 = y; }
  if (x1 <= x0 || y1 <= y0) return c;
  x0 = Math.max(0, x0 - pad); y0 = Math.max(0, y0 - pad); x1 = Math.min(w, x1 + pad); y1 = Math.min(h, y1 + pad);
  const out = el("canvas", { width: x1 - x0, height: y1 - y0 });
  out.getContext("2d").drawImage(c, -x0, -y0);
  c.width = c.height = 0;
  return out;
}
