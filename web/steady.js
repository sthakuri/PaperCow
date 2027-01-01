// Nothing blank while reading: pages near the one showing are drawn ahead, every other page has a small picture
// of itself until it is drawn, and the paper being left stays in sight until the next one is ready.
import { el } from "./ui.js";

const AHEAD = 2; // pages drawn on each side of the ones in sight. PDF.js keeps ten in all.
const REACH = 60; // pages on each side that get a small picture
const WIDTH = 800; // of the small picture, in pixels
const PATIENCE = { paper: 2500, page: 700 }; // how long what is being left may stay in sight, in ms
const NEAR = 4; // pages on each side that have their small picture in place, ready to be seen
const SETTLE = 120; // from a page being drawn to its being on the screen, in ms
const FINISHED = 3; // PDF.js's word for a page that is drawn

export function createSteady(viewer, box, bus) {
  let cover = null, late = 0, now = null, busy = false, task = null;

  const pages = () => Array.from({ length: viewer.pagesCount }, (_, i) => viewer.getPageView(i));
  function inSight() {
    const b = box.getBoundingClientRect();
    return pages().filter(({ div }) => { const r = div.getBoundingClientRect(); return r.height && r.bottom > b.top && r.top < b.bottom; });
  }

  // ---- drawing ahead. PDF.js itself only does the next page in the direction of scrolling. ----
  const queue = viewer.renderingQueue, first = queue.getHighestPriority.bind(queue);
  queue.getHighestPriority = (visible, views, ...rest) => {
    const view = first(visible, views, ...rest);
    if (view || !visible.views.length) return view;
    const ids = visible.views.map((v) => v.id), top = Math.min(...ids), end = Math.max(...ids);
    for (let k = 1; k <= AHEAD; k++) for (const n of [end + k, top - k]) if (views[n - 1] && !queue.isViewFinished(views[n - 1])) return views[n - 1];
    return null;
  };

  // ---- small pictures. Kept as files, and unpacked for the pages nearby: the browser would do that too late. ----
  const placed = new Map(); // page view -> its small picture
  const ready = (view) => view.renderingState === FINISHED || !!placed.get(view)?.isConnected;
  async function put(view) {
    const blob = now?.previews.get(view.id);
    if (!blob || ready(view)) return;
    const bitmap = await createImageBitmap(blob).catch(() => null);
    if (!bitmap) return;
    if (!ready(view) && view.div.isConnected) {
      const small = el("canvas", { class: "small" });
      small.width = bitmap.width;
      small.height = bitmap.height;
      small.getContext("2d").drawImage(bitmap, 0, 0);
      placed.set(view, small);
      view.div.prepend(small);
    }
    bitmap.close();
    check();
  }
  function take(view) {
    const small = placed.get(view);
    if (!small) return;
    placed.delete(view);
    small.remove();
    small.width = small.height = 0;
  }
  function tend() {
    if (!now || !viewer.pagesCount) return;
    const at = viewer.currentPageNumber;
    for (const v of [...placed.keys()]) if (Math.abs(v.id - at) > 2 * NEAR) take(v);
    for (let n = Math.max(1, at - NEAR); n <= Math.min(viewer.pagesCount, at + NEAR); n++) put(viewer.getPageView(n - 1));
  }
  bus.on("updateviewarea", tend);
  async function keep(canvas, paper, n) {
    const blob = await new Promise((r) => canvas.toBlob(r, "image/webp", 0.8));
    canvas.width = canvas.height = 0; // gives the memory back right away
    if (!blob || paper.gone || paper.previews.has(n)) return;
    paper.previews.set(n, blob);
    if (paper === now && viewer.pagesCount && Math.abs(n - viewer.currentPageNumber) <= NEAR) put(viewer.getPageView(n - 1));
  }
  /** Draw small pictures of the pages that have none, the nearest first, whenever the viewer has nothing to draw. */
  async function fill() {
    if (busy) return;
    busy = true;
    const failed = new Set();
    try {
      for (let paper; (paper = now) && viewer.pagesCount;) {
        const at = viewer.currentPageNumber, todo = pages().map((v) => v.id).filter((n) => Math.abs(n - at) <= REACH && !paper.previews.has(n) && !failed.has(paper.doc.fingerprints[0] + n));
        if (!todo.length) break;
        await new Promise((r) => setTimeout(r, 60));
        if (document.hidden || !box.clientHeight) break; // goes on at the next page turned or drawn
        if (paper !== now || pages().some((v) => Math.abs(v.id - viewer.currentPageNumber) <= AHEAD && v.renderingState !== FINISHED)) continue;
        const n = todo.reduce((a, b) => (Math.abs(b - at) < Math.abs(a - at) ? b : a));
        const canvas = document.createElement("canvas");
        try {
          const page = await paper.doc.getPage(n), viewport = page.getViewport({ scale: WIDTH / page.getViewport({ scale: 1 }).width });
          if (paper !== now) continue;
          canvas.width = WIDTH;
          canvas.height = Math.min(4 * WIDTH, Math.round(viewport.height));
          task = page.render({ canvas, viewport, background: "#fff" });
          await task.promise;
          await keep(canvas, paper, n);
          // What PDF.js remembers of a page far away only takes up memory.
          if (paper === now && !viewer.getPageView(n - 1)?.canvas) page.cleanup();
        } catch (e) { if (e?.name !== "RenderingCancelledException") failed.add(paper.doc.fingerprints[0] + n); } finally { task = null; }
      }
    } finally { busy = false; }
  }
  // A page that is wanted at full size goes first.
  bus.on("pagerender", () => task?.cancel());
  bus.on("pagechanging", fill);
  bus.on("pagerendered", ({ source, pageNumber, isDetailView, error }) => {
    if (isDetailView) return;
    const from = source.canvas;
    if (now && from?.width && !error && !now.previews.has(pageNumber)) {
      const small = document.createElement("canvas");
      small.width = WIDTH;
      small.height = Math.min(4 * WIDTH, Math.round((WIDTH * from.height) / from.width));
      small.getContext("2d").drawImage(from, 0, 0, small.width, small.height);
      keep(small, now, pageNumber);
    }
    // The drawing reaches the screen a little after PDF.js is done with it.
    setTimeout(() => { if (source.renderingState === FINISHED) take(source); check(); }, SETTLE);
    fill();
  });

  /** `paper` is {doc, previews}: the one in the viewer, whose pages have just been laid out. */
  function use(paper) {
    now = paper;
    inSight().forEach(put);
    tend();
  }
  function leave() { task?.cancel(); now = null; for (const v of [...placed.keys()]) take(v); }
  function drop(paper) {
    paper.gone = true;
    paper.previews.clear();
  }

  // ---- from one place to another ----
  /** Take the still picture away once there is something to see under it. */
  function check() { if (cover && now && viewer.pagesCount && inSight().every((v) => placed.has(v) || (v.renderingState === FINISHED && v.canvas))) uncover(); }
  /** Go to another place in the paper with `go`. */
  function move(go) {
    if (now) hold(PATIENCE.page);
    go();
    if (!cover || !now) return;
    const there = inSight();
    if (there.every((v) => v.renderingState === FINISHED)) return uncover();
    there.forEach(put);
    check();
  }
  /** Keep a still picture of what is in sight on top, until the next page or paper can be seen. */
  function hold(time = PATIENCE.paper) {
    clearTimeout(late);
    late = setTimeout(uncover, time);
    if (cover) return; // the one before never got to show
    const b = box.getBoundingClientRect(), still = [];
    for (const { div } of viewer.pagesCount && b.height ? inSight() : []) {
      const p = div.getBoundingClientRect(), at = (r, o) => `position:absolute;margin:0;left:${r.left - o.left}px;top:${r.top - o.top}px;width:${r.width}px;height:${r.height}px`;
      const page = el("div", { class: "page", style: at(p, b) });
      for (const c of [...div.querySelectorAll("canvas.small"), ...div.querySelectorAll(".canvasWrapper canvas")]) {
        if (!c.width) continue;
        const copy = el("canvas", { style: at(c.getBoundingClientRect(), p) });
        copy.width = c.width;
        copy.height = c.height;
        copy.getContext("2d").drawImage(c, 0, 0);
        page.append(copy);
      }
      for (const layer of div.querySelectorAll(".hlLayer, .inkLayer")) page.append(layer.cloneNode(true));
      still.push(page);
    }
    if (!still.length) return;
    cover = el("div", { class: "cover pdfViewer", "aria-hidden": "true", style: `width:${box.clientWidth}px;height:${box.clientHeight}px` }, still);
    box.after(cover);
  }
  function uncover() {
    clearTimeout(late);
    for (const c of cover?.querySelectorAll("canvas") || []) c.width = c.height = 0;
    cover?.remove();
    cover = null;
  }

  return { use, leave, drop, move, hold, uncover };
}
