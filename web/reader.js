import { el, norm } from "./ui.js";
import { outlineOf, headings, current } from "./outline.js";
import { createGlance } from "./glance.js";
import { createSteady } from "./steady.js";
import { highlightOf, inkOf } from "./annotate.js";

const V = new URL("./vendor/pdfjs/", import.meta.url).href;

/** Where PDF.js finds its fonts and decoders. */
export const SOURCES = { cMapUrl: V + "cmaps/", cMapPacked: true, standardFontDataUrl: V + "standard_fonts/", wasmUrl: V + "wasm/", iccUrl: V + "iccs/" };

/** Give a scanned page the words found by text recognition, in the form PDF.js has for a page's own text.
 *  Selecting, searching and highlighting then work as for any other page. */
function withWords(page, lines) {
  const view = page.getViewport({ scale: 1 }), items = [];
  const at = (x, y) => view.convertToPdfPoint(x * view.width, y * view.height);
  for (const { h, words } of lines) words.forEach(([str, x0, x1, base], i) => {
    // A space reaches to the next word, but the gap between two columns stays one.
    const next = words[i + 1], end = next && (next[1] - x1) * view.width < 0.7 * h * view.height ? Math.max(x1, next[1]) : x1;
    const o = at(x0, base), r = at(end, base), u = at(x0, base - h), width = Math.hypot(r[0] - o[0], r[1] - o[1]) || 1, height = Math.hypot(u[0] - o[0], u[1] - o[1]) || 1;
    items.push({ str: next ? str + " " : str, dir: "ltr", width, height, fontName: "ocr", hasEOL: !next,
      transform: [((r[0] - o[0]) / width) * height, ((r[1] - o[1]) / width) * height, u[0] - o[0], u[1] - o[1], o[0], o[1]] });
  });
  const text = { items, styles: { ocr: { fontFamily: "sans-serif", ascent: 0.8, descent: -0.2, vertical: false } }, lang: null };
  page.getTextContent = async () => text;
  page.streamTextContent = () => new ReadableStream({ start(c) { c.enqueue(text); c.close(); } });
  return page;
}

/** The PDF viewer: page controls, search, and clickable citations. */
export async function createReader(pdfjs, $, on) {
  pdfjs.GlobalWorkerOptions.workerSrc = V + "pdf.worker.min.mjs";
  globalThis.pdfjsLib = pdfjs; // the viewer module reads it from here
  const { EventBus, PDFFindController, PDFLinkService, PDFViewer } = await import("./vendor/pdfjs/pdf_viewer.mjs");
  const bus = new EventBus(), box = $("viewerBox");
  const links = new PDFLinkService({ eventBus: bus, externalLinkTarget: 2, externalLinkRel: "noopener noreferrer" });
  const finder = new PDFFindController({ eventBus: bus, linkService: links });
  const viewer = new PDFViewer({ container: box, viewer: $("viewer"), eventBus: bus, linkService: links, findController: finder });
  links.setViewer(viewer);
  const steady = createSteady(viewer, box, bus);

  /** The papers read last, by id, kept open so that going back to one is quick: {id, url, doc, task, linked, sections, previews}. The last is the newest. */
  const kept = new Map(), KEEP = 3;
  function forget(id) {
    const p = kept.get(id);
    if (!p) return;
    kept.delete(id);
    steady.drop(p);
    p.task.destroy();
  }

  let doc = null, paper = null, loading = null, linked = false, cites = { max: 0 }, turn = 0, pending = null, key = 0, back = null, settled = null, source = "", figures = [];

  /** Where the user is: page, how far down it (in page heights), sideways, and zoom. */
  function here() {
    const page = doc && viewer.pagesCount && box.clientHeight && viewer.getPageView(viewer.currentPageNumber - 1)?.div;
    if (!page?.offsetHeight) return null;
    const p = page.getBoundingClientRect();
    return { page: viewer.currentPageNumber, y: (box.getBoundingClientRect().top - p.top) / p.height, x: box.scrollLeft, zoom: viewer.currentScaleValue };
  }
  let noting;
  function flush() { clearTimeout(noting); const h = !back && here(); if (h && key) on.place(key, h); }
  box.addEventListener("scroll", () => { clearTimeout(noting); noting = setTimeout(flush, 250); }, { passive: true });
  addEventListener("pagehide", flush);
  let looking = 0;
  box.addEventListener("scroll", () => { looking ||= requestAnimationFrame(() => { looking = 0; showSection(); }); }, { passive: true });
  function settle(p) {
    const page = viewer.getPageView(Math.min(p.page, doc.numPages) - 1)?.div;
    if (!page?.offsetHeight) return;
    box.scrollTop += page.getBoundingClientRect().top - box.getBoundingClientRect().top + p.y * page.offsetHeight;
    box.scrollLeft = p.x || 0;
    settled = { p, top: box.scrollTop };
  }

  /** Take the paper out of the viewer. */
  function empty() {
    flush();
    steady.leave();
    key = 0;
    back = settled = null;
    turn++;
    pending = null;
    $("back").hidden = true;
    sections = [];
    figures = [];
    glance.reset();
    at = null;
    showSection();
    $("find").value = $("findCount").textContent = "";
    viewer.setDocument(null);
    links.setDocument(null);
    finder.setDocument(null);
    loading?.destroy();
    doc = paper = loading = null;
  }
  function close() {
    empty();
    steady.uncover();
    for (const k of [...kept.keys()]) forget(k);
  }

  /** `id` and `place` say which paper it is and where to go on reading. */
  async function open(url, needText, style, words = {}, id = 0, place = null) {
    const again = key === id;
    steady.hold();
    empty();
    if (again || kept.get(id)?.url !== url) forget(id); // opened again because something about it changed
    key = id;
    back = place;
    cites = style;
    source = url;
    const me = turn;
    let p = kept.get(id);
    if (!p) {
      const task = loading = pdfjs.getDocument({ url, ...SOURCES });
      try {
        const d = await task.promise, plain = d.getPage.bind(d);
        if (me !== turn) return;
        d.getPage = async (n) => { const q = await plain(n); return words[n] ? withWords(q, words[n]) : q; };
        p = { id, url, doc: d, task, linked: false, sections: null, previews: new Map() };
        // If the PDF already has clickable citations, use those instead of adding our own.
        for (let i = 1; i <= Math.min(3, d.numPages) && !p.linked; i++) {
          const a = await (await d.getPage(i)).getAnnotations();
          p.linked = a.filter((x) => x.subtype === "Link" && x.dest).length > 3;
        }
      } catch (e) { if (me !== turn) return; steady.uncover(); throw e; }
      if (me !== turn) return;
      loading = null;
    }
    kept.delete(id);
    kept.set(id, p);
    for (const k of [...kept.keys()].slice(0, -KEEP)) forget(k);
    const d = doc = p.doc;
    paper = p;
    linked = p.linked;
    viewer.setDocument(d);
    links.setDocument(d);
    $("pageMax").textContent = d.numPages;
    $("pageNo").value = 1;
    // The paper can be read without these.
    findSections(d, me).catch(() => {});
    on.figures().then((list) => { if (me === turn) { figures = list; drawRefs(); } }).catch(() => {});
    if (needText) {
      const pages = [];
      for (let i = 1; i <= d.numPages; i++) {
        const c = await (await d.getPage(i)).getTextContent();
        if (me !== turn) return;
        pages.push(c.items.map((t) => (t.str || "") + (t.hasEOL ? "\n" : "")).join(""));
      }
      on.text(pages).catch(() => {});
    }
  }

  bus.on("pagesinit", () => {
    viewer.currentScaleValue = back?.zoom || "page-width";
    if (back && !pending) settle(back);
    back = null;
    if (pending) { const p = pending; pending = null; jump(...p); }
    steady.use(paper);
  });
  // Until now every page was taken to be as large as the first. Go again if that moved things and the user hasn't.
  bus.on("pagesloaded", () => { if (settled && Math.abs(box.scrollTop - settled.top) < 2) settle(settled.p); settled = null; });
  bus.on("pagechanging", (e) => { $("pageNo").value = e.pageNumber; });

  const find = (query, extra = {}) => bus.dispatch("find", { source: window, type: "", query, caseSensitive: false, entireWord: false, highlightAll: false, findPrevious: false, matchDiacritics: false, ...extra });
  let countFor = "";
  const count = ({ matchesCount: m }) => { $("findCount").textContent = countFor && m?.total ? `${m.current} of ${m.total}` : ""; };
  bus.on("updatefindmatchescount", count);
  bus.on("updatefindcontrolstate", (e) => { if (countFor && e.state === 1) $("findCount").textContent = "Not found"; else count(e); });

  function remember() {
    const at = box.scrollTop;
    $("back").hidden = false;
    $("back").onclick = () => { steady.move(() => { box.scrollTop = at; }); $("back").hidden = true; };
  }

  // ---- sections ----
  /** In order: {title, level, page, x, y}, with y in page heights and x in page widths. `at` is the one last gone to, until the user scrolls. */
  let sections = [], at = null;
  async function findSections(d, me) {
    const p = paper;
    if (p.sections) { sections = p.sections; showSection(); return drawRefs(); }
    const found = [], sizes = new Map();
    const put = async (o, page, x, y) => {
      if (!sizes.has(page)) sizes.set(page, (await d.getPage(page)).getViewport({ scale: 1 }));
      const v = sizes.get(page), [px, py] = v.convertToViewportPoint(x ?? v.viewBox[0], y ?? v.viewBox[3]), part = (n) => Math.max(0, Math.min(1, n)) || 0;
      found.push({ title: o.title, level: o.level, dest: typeof o.dest === "string" ? o.dest : "", page, x: x == null ? 0 : part(px / v.width), y: y == null ? 0 : part(py / v.height) });
    };
    for (const o of await outlineOf(d)) {
      try {
        const dest = typeof o.dest === "string" ? await d.getDestination(o.dest) : o.dest, kind = dest?.[1]?.name;
        if (!dest) continue;
        const page = (typeof dest[0] === "object" ? await d.getPageIndex(dest[0]) : dest[0]) + 1;
        await put(o, page, kind === "XYZ" || kind === "FitR" ? dest[2] : null, kind === "XYZ" ? dest[3] : kind === "FitR" ? dest[5] : kind === "FitH" || kind === "FitBH" ? dest[2] : null);
      } catch { /* an entry that leads nowhere */ }
      if (me !== turn) return;
    }
    // Without an outline, or with one that only names the paper, look at the headings themselves.
    if (found.length < 3) {
      const pages = [];
      for (let i = 1; i <= d.numPages; i++) {
        pages.push((await (await d.getPage(i)).getTextContent()).items);
        if (me !== turn) return;
      }
      const heads = headings(pages);
      if (heads.length > found.length) { found.length = 0; for (const h of heads) await put(h, h.page, h.x, h.y); }
    }
    if (me !== turn) return;
    sections = p.sections = found.sort((a, b) => a.page - b.page);
    showSection();
    drawRefs();
  }
  const EDGE = 8; // room left above a heading
  const topOf = (s) => { const p = viewer.getPageView(s.page - 1)?.div; return p ? p.offsetTop + p.clientTop + s.y * p.clientHeight - EDGE : 0; };
  function sectionNow() {
    if (!sections.length || !viewer.pagesCount) return -1;
    if (at && Math.abs(box.scrollTop - at.top) < 3) return at.i;
    at = null;
    return current(sections.map(topOf), box.scrollTop + 48);
  }
  function showSection() { on.section(sections, sectionNow()); }
  function goSection(i, keep = true) {
    const s = sections[i], page = s && viewer.pagesCount && viewer.getPageView(s.page - 1)?.div;
    if (!page) return;
    if (keep) remember();
    steady.move(() => {
      box.scrollTop = topOf(s);
      // Zoomed in, the heading may be in a column that is out of sight.
      const x = page.offsetLeft + page.clientLeft + s.x * page.clientWidth;
      if (x < box.scrollLeft || x > box.scrollLeft + 0.8 * box.clientWidth) box.scrollLeft = x - 24;
    });
    at = { i, top: box.scrollTop };
    showSection();
  }
  /** One section on (1) or back (-1). Back goes to the start of this section first, unless already there. */
  function stepSection(by) {
    const now = sectionNow(), was = at;
    if (by < 0 && !was && now >= 0 && box.scrollTop - topOf(sections[now]) > 48) return goSection(now);
    goSection(now + by, !was); // "Back to where I was" is where the stepping began
  }

  // ---- what the text points to ----
  const glance = createGlance(box, { doc: () => doc, sections: () => sections, figures: () => figures }, (to) => (to.section ? goSection(sections.indexOf(to.section)) : jump(to.page, to.figure.quote)));
  function drawRefs() { for (const p of $("viewer").querySelectorAll(".page")) glance.draw(p); }
  bus.on("textlayerrendered", ({ source }) => glance.draw(source.div));

  /** Go to a page and highlight a passage on it. */
  function jump(page, quote) {
    if (!doc) return;
    if (!viewer.pagesCount) { pending = [page, quote]; return; }
    remember();
    steady.move(() => { viewer.currentPageNumber = Math.min(page, doc.numPages); });
    countFor = "";
    $("find").value = $("findCount").textContent = "";
    if (!quote) return find("");
    // A long passage can be broken by figures and columns, so look for its first words.
    const words = quote.split("...")[0].trim().split(/\s+/);
    let q = "";
    for (const w of words) { if ((q + w).length > 55 || (q.length > 15 && /[^\x20-\x7e]/.test(w))) break; q += (q ? " " : "") + w; }
    find(q);
  }

  // ---- highlights ----
  let marks = [];
  const HL = ".hlLayer";

  /** Letters and digits of a page's text layer in reading order, each with where it is. */
  function letters(layer) {
    const at = [];
    let hay = "";
    const walk = document.createTreeWalker(layer, NodeFilter.SHOW_TEXT);
    for (let n; (n = walk.nextNode());) {
      let i = 0;
      for (const c of n.data) {
        for (const x of norm(c)) { hay += x; for (let k = 0; k < x.length; k++) at.push([n, i, i + c.length]); }
        i += c.length;
      }
    }
    return { hay, at };
  }
  const squash = (s) => Array.from(s, (c) => norm(c)).join("");

  function drawMarks(page, number) {
    page.querySelector(HL)?.remove();
    const layer = page.querySelector(".textLayer"), mine = marks.filter((m) => m.page === number && m.quote);
    if (!layer || !mine.length) return;
    const over = el("div", { class: "hlLayer" }), box = page.getBoundingClientRect(), { hay, at } = letters(layer), range = document.createRange();
    for (const m of mine) {
      const q = squash(m.quote);
      if (!q) continue;
      let i = hay.indexOf(q);
      const first = i;
      for (let k = 0; k < m.nth && i >= 0; k++) i = hay.indexOf(q, i + 1);
      if (i < 0) i = first;
      if (i < 0) continue;
      // One box per piece of text, so nothing between columns is painted.
      for (let a = i, end = i + q.length; a < end;) {
        let b = a;
        while (b + 1 < end && at[b + 1][0] === at[a][0]) b++;
        range.setStart(at[a][0], at[a][1]);
        range.setEnd(at[b][0], at[b][2]);
        for (const r of range.getClientRects()) {
          if (!r.width) continue;
          const pc = (v, t) => (100 * v) / t + "%";
          over.append(el("i", { class: "hl-" + m.color, "data-id": m.id, style: `left:${pc(r.left - box.left, box.width)};top:${pc(r.top - box.top, box.height)};width:${pc(r.width, box.width)};height:${pc(r.height, box.height)}` }));
        }
        a = b + 1;
      }
    }
    layer.before(over);
  }
  bus.on("textlayerrendered", ({ source, pageNumber }) => drawMarks(source.div, pageNumber));
  bus.on("pagerendered", ({ source, pageNumber }) => on.page(source.div, pageNumber));

  function setMarks(list) {
    marks = list;
    for (const p of $("viewer").querySelectorAll(".page")) drawMarks(p, +p.dataset.pageNumber);
  }

  /** Lay the words of a page out off the screen with the highlights on them, and hand over the highlights' boxes, in parts of the page. */
  async function boxesOn(n, page, use) {
    const { width, height } = page.getViewport({ scale: 1 });
    const layer = el("div", { class: "textLayer" }), holder = el("div", { style: `position:fixed;left:-30000px;top:0;width:${width}px;height:${height}px;--scale-factor:1;--user-unit:1;--total-scale-factor:1` }, layer);
    document.body.append(holder);
    try {
      await new pdfjs.TextLayer({ textContentSource: page.streamTextContent({ includeMarkedContent: true, disableNormalization: true }), container: layer, viewport: page.getViewport({ scale: 1 }) }).render();
      drawMarks(holder, n);
      for (const i of holder.querySelectorAll(HL + " i")) use(i, ...["left", "top", "width", "height"].map((k) => parseFloat(i.style[k]) / 100));
    } finally { holder.remove(); }
  }

  /** A copy of the PDF with the highlights, their notes and the lines of the pen in it. `lost` counts highlights whose words weren't found. */
  async function annotated(lines, inks) {
    if (!doc) throw new Error("the PDF is still opening");
    const d = doc, mine = marks.filter((m) => m.page && m.quote), all = [];
    let lost = 0;
    for (const n of new Set([...mine, ...lines].map((m) => m.page))) {
      if (n > d.numPages) { lost += mine.filter((m) => m.page === n).length; continue; }
      const page = await d.getPage(n), view = page.getViewport({ scale: 1 }), at = (x, y) => view.convertToPdfPoint(x, y), boxes = new Map();
      const here = mine.filter((m) => m.page === n);
      if (here.length) await boxesOn(n, page, (i, x, y, w, h) => {
        const id = +i.dataset.id;
        if (!boxes.has(id)) boxes.set(id, []);
        boxes.get(id).push({ x: x * view.width, y: y * view.height, w: w * view.width, h: h * view.height });
      });
      for (const m of here) boxes.has(m.id) ? all.push(highlightOf(m, boxes.get(m.id), at)) : lost++;
      for (const l of lines) if (l.page === n) all.push(inkOf(l, inks[l.color], view, at));
    }
    // A second copy of the file, so that the one on the screen stays as it is.
    const other = pdfjs.getDocument({ url: source, ...SOURCES });
    try {
      const c = await other.promise;
      all.forEach((a, i) => c.annotationStorage.setValue(`pdfjs_internal_editor_${i}`, a));
      return { bytes: await c.saveDocument(), lost };
    } finally { other.destroy(); }
  }

  /** A page as a picture for the printer, sharp enough for small print. Sizes are in points. */
  async function sheet(n, withMarks) {
    const d = doc, page = await d.getPage(n), { width, height } = page.getViewport({ scale: 1 });
    // 200 dots an inch, and fewer for a poster, which would not fit in memory.
    const viewport = page.getViewport({ scale: Math.min(200 / 72, Math.sqrt(16e6 / (width * height))) });
    const canvas = document.createElement("canvas");
    canvas.width = Math.round(viewport.width);
    canvas.height = Math.round(viewport.height);
    await page.render({ canvas, viewport, intent: "print", background: "#fff" }).promise;
    if (withMarks && marks.some((m) => m.page === n && m.quote)) {
      const g = canvas.getContext("2d");
      g.setTransform(1, 0, 0, 1, 0, 0);
      g.globalCompositeOperation = "multiply";
      await boxesOn(n, page, (i, x, y, w, h) => {
        g.fillStyle = getComputedStyle(i).backgroundColor;
        g.fillRect(x * canvas.width, y * canvas.height, w * canvas.width, h * canvas.height);
      });
    }
    if (withMarks) on.paint(canvas.getContext("2d"), n, canvas.width, canvas.height);
    const blob = await new Promise((r) => canvas.toBlob(r));
    canvas.width = canvas.height = 0; // gives the memory back right away
    if (!blob) throw new Error("page " + n + " is too large");
    return { blob, width, height };
  }

  /** What is selected in the PDF: one piece per page, as {page, quote, nth}. */
  function selected() {
    const s = getSelection();
    if (!s.rangeCount || s.isCollapsed) return [];
    const range = s.getRangeAt(0), out = [];
    for (const page of $("viewer").querySelectorAll(".page")) {
      const layer = page.querySelector(".textLayer");
      if (!layer || !range.intersectsNode(layer)) continue;
      let quote = "", from = null;
      const walk = document.createTreeWalker(layer, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
      for (let n; (n = walk.nextNode());) {
        if (!range.intersectsNode(n)) continue;
        // A line ends here. A word split over two lines is put back together.
        if (n.nodeName === "BR") { quote = /\p{L}-$/u.test(quote) ? quote.slice(0, -1) : quote + " "; continue; }
        if (n.nodeType !== Node.TEXT_NODE) continue;
        const a = n === range.startContainer ? range.startOffset : 0, b = n === range.endContainer ? range.endOffset : n.data.length;
        if (a >= b) continue;
        from ??= [n, a];
        quote += n.data.slice(a, b);
      }
      quote = quote.replace(/\s+/g, " ").trim();
      const q = squash(quote);
      if (!q) continue;
      const { hay, at } = letters(layer);
      let start = at.findIndex(([n, i]) => n === from[0] && i >= from[1]);
      if (start < 0) start = at.findIndex(([n]) => from[0].compareDocumentPosition(n) & Node.DOCUMENT_POSITION_FOLLOWING);
      let nth = 0;
      for (let i = hay.indexOf(q); i >= 0 && i < start; i = hay.indexOf(q, i + 1)) nth++;
      out.push({ page: +page.dataset.pageNumber, quote, nth });
    }
    return out;
  }
  /** A picture of the selection as base64 PNG, or "" when it runs over several pages. */
  function picture() {
    const s = getSelection();
    if (!s.rangeCount || s.isCollapsed) return "";
    const range = s.getRangeAt(0), pages = [...$("viewer").querySelectorAll(".page")].filter((p) => { const l = p.querySelector(".textLayer"); return l && range.intersectsNode(l); });
    const from = pages.length === 1 && pages[0].querySelector(".canvasWrapper canvas");
    if (!from) return "";
    const c = from.getBoundingClientRect(), rects = [...range.getClientRects()].filter((r) => r.width > 0 && r.width < 0.98 * c.width);
    if (!rects.length) return "";
    const pad = 8, x0 = Math.max(c.left, Math.min(...rects.map((r) => r.left)) - pad), x1 = Math.min(c.right, Math.max(...rects.map((r) => r.right)) + pad);
    const y0 = Math.max(c.top, Math.min(...rects.map((r) => r.top)) - pad), y1 = Math.min(c.bottom, Math.max(...rects.map((r) => r.bottom)) + pad);
    const k = from.width / c.width, w = (x1 - x0) * k, h = (y1 - y0) * k, fit = Math.min(1, 1500 / Math.max(w, h));
    const out = document.createElement("canvas");
    out.width = Math.max(1, Math.round(w * fit));
    out.height = Math.max(1, Math.round(h * fit));
    try { out.getContext("2d").drawImage(from, (x0 - c.left) * k, (y0 - c.top) * k, w, h, 0, 0, out.width, out.height); return out.toDataURL("image/png").split(",")[1] || ""; } catch { return ""; }
  }
  let down = false, soon, by = "";
  const offer = (after = 200) => {
    clearTimeout(soon);
    soon = setTimeout(() => {
      if (down || !doc) return;
      const s = getSelection();
      if (!s.rangeCount || s.isCollapsed || !box.contains(s.anchorNode)) return;
      const parts = selected();
      if (!parts.length) return;
      const rects = s.getRangeAt(0).getClientRects(), r = rects[rects.length - 1];
      on.select(parts, r.left, r.bottom + (by === "touch" ? 20 : 0)); // clear of the handles a finger drags
    }, after);
  };
  box.addEventListener("pointerdown", (e) => { down = true; by = e.pointerType; });
  // Dragging the handles of a selection made with a finger sends no pointer events, only this.
  document.addEventListener("selectionchange", () => { if (by === "touch") offer(500); });
  // Holding a finger or the pen down opens the browser's menu, on top of ours.
  box.addEventListener("contextmenu", (e) => { if (by === "touch" || by === "pen") e.preventDefault(); });
  addEventListener("pointerup", () => { if (down) { down = false; offer(); } });
  addEventListener("pointercancel", () => { down = false; });
  box.addEventListener("keyup", (e) => { if (e.shiftKey || e.key === "Shift") offer(); });
  // The marks lie under the text so it can still be selected; find the one under a click.
  function markAt(page, x, y) {
    for (const i of page?.querySelectorAll(HL + " i") || []) {
      const r = i.getBoundingClientRect();
      if (x < r.left || x > r.right || y < r.top || y > r.bottom) continue;
      const mark = marks.find((m) => m.id === +i.dataset.id);
      if (mark) return { mark, bottom: r.bottom };
    }
    return null;
  }
  box.addEventListener("click", (e) => {
    if (!getSelection().isCollapsed || e.target.closest("a, button")) return;
    const m = markAt(e.target.closest(".page"), e.clientX, e.clientY);
    if (m) on.mark(m.mark, e.clientX, m.bottom);
    else glance.click(e);
  });

  // ---- two fingers zoom the page, not the whole window ----
  let pinch = null, frame = 0;
  const spread = ([a, b]) => ({ d: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) || 1, x: (a.clientX + b.clientX) / 2, y: (a.clientY + b.clientY) / 2 });
  box.addEventListener("touchstart", (e) => {
    pinch = null;
    if (e.touches.length !== 2 || by === "pen" || !doc || !viewer.pagesCount) return;
    if (e.cancelable) e.preventDefault();
    const s = spread(e.touches);
    pinch = { d: s.d, scale: viewer.currentScale, at: s, now: s, free: false };
  }, { passive: false });
  box.addEventListener("touchmove", (e) => {
    if (!pinch || e.touches.length !== 2) return;
    // When the browser is already scrolling with these fingers, leave the moving to it.
    pinch.free = e.cancelable;
    if (e.cancelable) e.preventDefault();
    pinch.now = spread(e.touches);
    frame ||= requestAnimationFrame(() => {
      frame = 0;
      if (!pinch || !doc) return;
      const { d, scale, at, now, free } = pinch;
      const want = Math.max(0.25, Math.min(8, (scale * now.d) / d));
      viewer.updateScale({ drawingDelay: 300, scaleFactor: want / viewer.currentScale, origin: [now.x, now.y], pan: free ? [now.x - at.x, now.y - at.y] : null });
      pinch.at = now;
    });
  }, { passive: false });
  for (const t of ["touchend", "touchcancel"]) box.addEventListener(t, () => { pinch = null; });

  // ---- citations in the text ----
  bus.on("textlayerrendered", ({ source, pageNumber }) => {
    if (linked || !cites.max) return;
    const page = source.div, layer = page.querySelector(".textLayer");
    if (!layer) return;
    page.querySelector(".citeLayer")?.remove();
    const over = el("div", { class: "citeLayer" }), at = page.getBoundingClientRect();
    const walk = document.createTreeWalker(layer, NodeFilter.SHOW_TEXT), range = document.createRange();
    for (let n; (n = walk.nextNode());) {
      for (const m of n.data.matchAll(cites.round ? /\((\d{1,3}(?:\s*[,;–-]\s*\d{1,3})*)\)/g : /\[(\d{1,3}(?:\s*[,–-]\s*\d{1,3})*)\]/g)) {
        for (const d of m[1].matchAll(/\d+/g)) {
          const from = m.index + 1 + d.index, no = +d[0];
          if (!no || no > cites.max) continue;
          range.setStart(n, from);
          range.setEnd(n, from + d[0].length);
          const r = range.getBoundingClientRect();
          if (!r.width) continue;
          const pc = (v, t) => (100 * v) / t + "%";
          over.append(el("button", { "aria-label": "Reference " + no, "data-n": no, style: `left:${pc(r.left - at.left - 1, at.width)};top:${pc(r.top - at.top, at.height)};width:${pc(r.width + 2, at.width)};height:${pc(r.height, at.height)}`, onclick: (e) => on.cite(no, e.clientX || r.left, e.clientY || r.bottom) }));
        }
      }
    }
    page.append(over);
  });

  // Links the authors put in the PDF: show the reference instead of jumping away.
  box.addEventListener("click", async (e) => {
    const a = e.target.closest?.(".annotationLayer a");
    const href = a?.getAttribute("href") || "";
    if (!href.startsWith("#") || href.length < 2) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    let dest = decodeURIComponent(href.slice(1));
    if (dest.startsWith("[")) try { dest = JSON.parse(dest); } catch { /* a named destination */ }
    const move = async () => { remember(); steady.hold(700); await links.goToDestination(dest); steady.move(() => {}); };
    try {
      const near = await textAt(dest);
      const pick = (all) => {
        // The entry starts right at the link's target, so the earliest title wins.
        let best = null, pos = 260;
        for (const x of all) {
          const t = norm(x.w ? x.w.title : x.r.text.slice(0, 60));
          const i = t.length > 7 ? near.indexOf(t) : -1;
          if (i >= 0 && i < pos) { pos = i; best = x; }
        }
        return best;
      };
      if (!near || !(await on.cite(pick, e.clientX, e.clientY, move))) move();
    } catch { move(); }
  }, true);

  async function textAt(dest) {
    const d = typeof dest === "string" ? await doc.getDestination(dest) : dest;
    if (!d) return "";
    const index = typeof d[0] === "object" ? await doc.getPageIndex(d[0]) : d[0];
    if (index < doc.numPages * 0.35) return ""; // figures and sections, not the reference list
    const page = await doc.getPage(index + 1), kind = d[1]?.name;
    const y = kind === "XYZ" ? d[3] : kind === "FitH" || kind === "FitBH" ? d[2] : null;
    const x = kind === "XYZ" ? d[2] || 0 : 0;
    if (y == null) return "";
    const width = page.view[2] - page.view[0], half = width / 2;
    const items = (await page.getTextContent()).items.filter((t) => {
      const [, , , , tx, ty] = t.transform || [];
      const column = x > half - 20 ? tx > half - 20 : true;
      return ty <= y + 3 && ty > y - 80 && tx >= x - 30 && column;
    });
    return norm(items.map((t) => t.str).join(""));
  }

  // ---- controls ----
  const turnTo = (n) => { if (doc) steady.move(() => { viewer.currentPageNumber = Math.max(1, Math.min(doc.numPages, n || 1)); }); };
  $("prev").onclick = () => turnTo(viewer.currentPageNumber - 1);
  $("next").onclick = () => turnTo(viewer.currentPageNumber + 1);
  $("pageNo").onchange = () => turnTo(+$("pageNo").value);
  $("zin").onclick = () => doc && viewer.increaseScale();
  $("zout").onclick = () => doc && viewer.decreaseScale();
  $("fit").onclick = () => { if (doc) viewer.currentScaleValue = "page-width"; };
  $("find").oninput = () => { countFor = $("find").value; if (doc) find(countFor, { highlightAll: true }); if (!countFor) $("findCount").textContent = ""; };
  $("find").onkeydown = (e) => { if (e.key === "Enter" && doc && $("find").value) { e.preventDefault(); find($("find").value, { type: "again", highlightAll: true, findPrevious: e.shiftKey }); } };
  let sizing;
  new ResizeObserver(() => { clearTimeout(sizing); sizing = setTimeout(() => { if (doc && viewer.pagesCount && viewer.currentScaleValue === "page-width") viewer.currentScaleValue = "page-width"; }, 120); }).observe(box);

  return { open, close, flush, forgetOthers: () => { for (const k of [...kept.keys()]) if (k !== key) forget(k); }, jump, goSection, stepSection, setMarks, markAt, selected, picture, sheet, annotated, count: () => doc?.numPages || 0, marked: () => marks.some((m) => m.page && m.quote), pageNow: () => (doc ? viewer.currentPageNumber : 1),
    items: async (n) => { if (!doc) throw new Error("no PDF"); return (await (await doc.getPage(n)).getTextContent()).items; } };
}
