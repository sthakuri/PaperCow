import { el, norm } from "./ui.js";

const V = new URL("./vendor/pdfjs/", import.meta.url).href;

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

  let doc = null, task = null, linked = false, cites = { max: 0 }, turn = 0, pending = null;

  function close() {
    turn++;
    pending = null;
    $("back").hidden = true;
    $("find").value = $("findCount").textContent = "";
    viewer.setDocument(null);
    links.setDocument(null);
    finder.setDocument(null);
    task?.destroy();
    doc = task = null;
  }

  async function open(url, needText, style) {
    close();
    cites = style;
    const me = turn;
    task = pdfjs.getDocument({ url, cMapUrl: V + "cmaps/", cMapPacked: true, standardFontDataUrl: V + "standard_fonts/", wasmUrl: V + "wasm/", iccUrl: V + "iccs/" });
    let d;
    try { d = await task.promise; } catch (e) { if (me !== turn) return; throw e; }
    if (me !== turn) return;
    doc = d;
    linked = false;
    // If the PDF already has clickable citations, use those instead of adding our own.
    for (let i = 1; i <= Math.min(3, d.numPages) && !linked; i++) {
      const a = await (await d.getPage(i)).getAnnotations();
      linked = a.filter((x) => x.subtype === "Link" && x.dest).length > 3;
    }
    if (me !== turn) return;
    viewer.setDocument(d);
    links.setDocument(d);
    $("pageMax").textContent = d.numPages;
    $("pageNo").value = 1;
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

  bus.on("pagesinit", () => { viewer.currentScaleValue = "page-width"; if (pending) { const p = pending; pending = null; jump(...p); } });
  bus.on("pagechanging", (e) => { $("pageNo").value = e.pageNumber; });

  const find = (query, extra = {}) => bus.dispatch("find", { source: window, type: "", query, caseSensitive: false, entireWord: false, highlightAll: false, findPrevious: false, matchDiacritics: false, ...extra });
  let countFor = "";
  const count = ({ matchesCount: m }) => { $("findCount").textContent = countFor && m?.total ? `${m.current} of ${m.total}` : ""; };
  bus.on("updatefindmatchescount", count);
  bus.on("updatefindcontrolstate", (e) => { if (countFor && e.state === 1) $("findCount").textContent = "Not found"; else count(e); });

  function remember() {
    const at = box.scrollTop;
    $("back").hidden = false;
    $("back").onclick = () => { box.scrollTop = at; $("back").hidden = true; };
  }

  /** Go to a page and highlight a passage on it. */
  function jump(page, quote) {
    if (!doc) return;
    if (!viewer.pagesCount) { pending = [page, quote]; return; }
    remember();
    viewer.currentPageNumber = Math.min(page, doc.numPages);
    countFor = "";
    $("find").value = $("findCount").textContent = "";
    if (!quote) return find("");
    // A long passage can be broken by figures and columns, so look for its first words.
    const words = quote.split("...")[0].trim().split(/\s+/);
    let q = "";
    for (const w of words) { if ((q + w).length > 55 || (q.length > 15 && /[^\x20-\x7e]/.test(w))) break; q += (q ? " " : "") + w; }
    find(q);
  }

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
    const move = () => { remember(); links.goToDestination(dest); };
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
  const turnTo = (n) => { if (doc) viewer.currentPageNumber = Math.max(1, Math.min(doc.numPages, n || 1)); };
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

  return { open, close, jump };
}
