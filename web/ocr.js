// Text recognition for scanned pages, with Tesseract running in this window.
import * as pdfjs from "./vendor/pdfjs/pdf.min.mjs";
import { S, say, flash, show, pageNow } from "./app.js";
import { api, el, fill, plural } from "./ui.js";
import { SOURCES } from "./reader.js";

const V = new URL("./vendor/tesseract/", import.meta.url).href;
let job = null, langs = null;

/** What to show where a panel needs text and the paper has none. */
export const noText = (without) => S.paper.has_pdf ? el("div", {}, el("p", { class: "warn" }, "This PDF has no readable text. It is probably a scan."), scanBar()) : el("p", { class: "warn" }, without);

/** Pages of the open paper that look like pictures. A few in a normal paper are just full-page figures. */
function missing() {
  const s = S.scan;
  if (!S.paper.has_pdf) return null;
  if (!s.pages) return "all"; // the PDF gave no text at all
  return s.blank.length * 2 >= s.pages || (s.read.length && s.blank.length) ? s.blank : null;
}

/** Offers text recognition, shows how far it is, or says what was read. Empty for papers with real text. */
export function scanBar() {
  const bar = el("div", { class: "ocrBar" });
  draw(bar);
  return bar;
}
const redraw = () => document.querySelectorAll(".ocrBar").forEach(draw);

function draw(bar) {
  const s = S.scan, gone = missing();
  if (job?.id === S.id) {
    return fill(bar, el("div", { class: "warn" }, el("p", {}, job.total ? `Reading page ${Math.min(job.done + 1, job.total)} of ${job.total}…` : "Getting ready to read…"),
      el("progress", { max: job.total || 1, value: job.done, "aria-label": "Pages read" }),
      el("p", { class: "small soft" }, "You can go on using PaperCow, but keep it open. Pages already read are kept if you stop."),
      el("button", { class: "btn", disabled: job.stop, onclick: () => { job.stop = true; redraw(); } }, job.stop ? "Stopping…" : "Stop")));
  }
  if (!gone && !s.read.length) return fill(bar);
  const pick = el("select", { "aria-label": "Language of the paper" });
  const options = () => fill(pick, langs.map(([k, t]) => el("option", { value: k, selected: k === (s.lang || "eng") }, t)));
  if (langs) options(); else api("/settings").then((d) => { langs = d.ocr_languages; options(); }).catch((e) => say(e.message, true));
  const start = (pages) => () => run(S.id, pick.value || "eng", pages);
  const busy = job && el("p", { class: "small soft" }, "Another paper is being read. Wait until it is done.");
  if (gone) {
    return fill(bar, el("div", { class: "warn" }, el("p", {}, gone === "all" || gone.length === s.pages ? "This PDF is a scan: its pages are pictures without text." : `${plural(gone.length, "page")} of this PDF ${gone.length === 1 ? "is a picture" : "are pictures"} without text.`),
      el("p", { class: "small" }, "Text recognition makes them searchable, and lets you highlight, chat and use the other panels. It runs on this computer and takes several seconds a page."),
      el("div", { class: "row" }, el("label", {}, "Language ", pick), el("button", { class: "solid", disabled: !!job, onclick: start(gone) }, "Recognize the text")), busy));
  }
  const again = el("details", { class: "small" }, el("summary", {}, `Text recognized on ${plural(s.read.length, "page")}`),
    el("p", {}, "Recognized text has mistakes, above all in formulas, numbers and names. Check it against the page.", s.confidence != null && s.confidence < 75 && " This scan was hard to read, so expect many."),
    el("div", { class: "row" }, el("label", {}, "Language ", pick), el("button", { class: "btn", disabled: !!job, onclick: start(s.read) }, "Recognize again")), busy);
  fill(bar, again);
}

async function run(id, lang, pages) {
  if (job) return;
  const me = job = { id, done: 0, total: 0, stop: false }, title = S.paper.work.title;
  redraw();
  let doc = null, workers = [], problem = "";
  try {
    const { createWorker } = (await import("./vendor/tesseract/tesseract.esm.min.js")).default;
    doc = await pdfjs.getDocument({ url: `/api/papers/${id}/pdf`, ...SOURCES }).promise;
    const list = pages === "all" ? Array.from({ length: doc.numPages }, (_, i) => i + 1) : [...pages];
    me.total = list.length;
    redraw();
    const open = async () => {
      let why = "";
      const w = await createWorker(lang, 1, { workerPath: V + "worker.min.js", corePath: V + "tesseract-core-simd-lstm.wasm.js", langPath: new URL("/api/ocr", location.href).href, workerBlobURL: false, cacheMethod: "none", errorHandler: (e) => { why = String(e?.message || e); } })
        .catch((e) => { throw new Error(/traineddata|fetch|network/i.test(why + e) ? "The language data could not be loaded. Languages other than English are downloaded the first time, so check your connection." : "Text recognition could not start: " + (e?.message || e || why)); });
      workers.push(w);
      // Find columns and paragraphs by itself; the default expects one block of text.
      await w.setParameters({ tessedit_pageseg_mode: "3" });
      return w;
    };
    const work = async (w) => {
      for (let n; !me.stop && (n = list.shift());) {
        const { lines, confidence } = await read(w, await doc.getPage(n));
        await api(`/papers/${id}/ocr`, { page: n, total: doc.numPages, lang, confidence, lines });
        me.done++;
        redraw();
      }
    };
    // Several pages at a time, leaving most of the computer free. Each reader takes a few hundred MB.
    const n = Math.min(list.length, Math.max(1, Math.min(4, Math.floor(navigator.hardwareConcurrency / 4))));
    await Promise.all(Array.from({ length: n }, async () => work(await open())));
  } catch (e) { problem = e?.message || String(e); me.stop = true; }
  await Promise.allSettled(workers.map((w) => w.terminate()));
  doc?.destroy?.();
  job = null;
  if (me.done && S.id === id) {
    try {
      const r = await api("/papers/" + id);
      if (S.id === id) { S.jumpTo = { id, page: pageNow() }; show(r); }
    } catch (e) { problem ||= e.message; }
  } else redraw();
  if (problem) return say("Text recognition stopped. " + problem, true);
  if (me.done) flash(`${me.stop ? "Stopped. " : ""}Text recognized on ${plural(me.done, "page")}${S.id === id ? "" : ` of “${title}”`}.`);
}

/** Read one page. Places come back as fractions of the page, so they fit at any zoom. */
async function read(worker, page) {
  const one = page.getViewport({ scale: 1 }), long = Math.max(one.width, one.height);
  // 300 dots per inch, or less for very large pages.
  const viewport = page.getViewport({ scale: Math.min(300 / 72, 4000 / long) });
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(viewport.width);
  canvas.height = Math.round(viewport.height);
  await page.render({ canvas, viewport }).promise;
  const { data } = await worker.recognize(canvas, {}, { blocks: true, text: false });
  const W = canvas.width, H = canvas.height, lines = [];
  canvas.width = canvas.height = 0; // gives the memory back right away
  let sum = 0, letters = 0;
  for (const b of data.blocks || []) for (const p of b.paragraphs) for (const l of p.lines) {
    const words = l.words.filter((w) => w.text.trim() && (w.confidence >= 40 || (w.confidence >= 15 && /[\p{L}\p{N}]{2}/u.test(w.text)))); // specks and lines in figures
    if (!words.length) continue;
    const { x0, y0, x1, y1 } = l.baseline, base = (x) => (x1 > x0 ? y0 + ((x - x0) * (y1 - y0)) / (x1 - x0) : l.bbox.y1);
    const h = l.rowAttributes?.rowHeight || l.rowAttributes?.row_height || l.bbox.y1 - l.bbox.y0;
    lines.push({ h: h / H, words: words.map((w) => [w.text.trim(), w.bbox.x0 / W, w.bbox.x1 / W, base(w.bbox.x0) / H]) });
    for (const w of words) { sum += w.confidence * w.text.length; letters += w.text.length; }
  }
  return { lines, confidence: letters ? sum / letters : 0 };
}
