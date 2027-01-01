import { toPage } from "./app.js";

/** Build an element. Strings become text nodes, so nothing from outside is ever parsed as HTML. */
export function el(tag, attrs = {}, ...kids) { return make(document.createElement(tag), attrs, kids); }
export function svg(tag, attrs = {}, ...kids) { return make(document.createElementNS("http://www.w3.org/2000/svg", tag), attrs, kids); }
function make(n, attrs, kids) {
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue;
    if (k.startsWith("on")) n[k] = v;
    else if (k === "value") n.value = v, n.setAttribute("value", v);
    else n.setAttribute(k, v === true ? "" : v);
  }
  n.append(...clean(kids));
  return n;
}
const clean = (kids) => kids.flat(3).filter((k) => k != null && k !== false && k !== "");
export const fill = (n, ...kids) => n.replaceChildren(...clean(kids));

export async function api(path, body, method) {
  const form = body instanceof FormData;
  let r;
  try {
    r = await fetch("/api" + path, {
      method: method || (body ? "POST" : "GET"),
      headers: { "x-papercow": "1", ...(body && !form ? { "content-type": "application/json" } : {}) },
      body: body ? (form ? body : JSON.stringify(body)) : undefined,
    });
  } catch { throw new Error("PaperCow is not running. Start it again, then reload this page."); }
  const d = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(d.error || (r.status === 413 ? "That file is larger than 100 MB" : `Something went wrong (${r.status})`));
  return d;
}

/** Save something made on this page as a file. */
export function download(blob, name) {
  const url = URL.createObjectURL(blob);
  el("a", { href: url, download: name }).click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
export const fileName = (s, max = 200) => s.replace(/[^\p{L}\p{N}_.-]+/gu, "-").slice(0, max).toLowerCase().replace(/^-+|[-.]+$/g, "") || "paper";

export const norm = (s) => String(s ?? "").normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
export const plural = (n, w) => `${(+n).toLocaleString()} ${w}${+n === 1 ? "" : "s"}`;
export const safeUrl = (u) => /^https?:\/\//i.test(u || "");
export const year = (w) => w.year || "";
export const openKey = (w) => w.doi || (w.arxiv && "arXiv:" + w.arxiv) || w.id || w.s2_id || w.title;
export const pageChip = (page, quote) => el("button", { class: "pg", title: "Show this in the paper", onclick: () => toPage(page, quote) }, `p. ${page}`);

export const STANCE = { supports: "Backs it up", disputes: "Pushes back", mentions: "Only mentions it" };

/** One paper in a list. */
export function work(w, { open, pick, author, ref } = {}) {
  const shown = w.authors.slice(0, 4);
  return el("li", { "data-no": w.ref_no },
    el("div", { class: "head" }, ref && w.ref_no && el("span", { class: "no" }, `[${w.ref_no}]`), el("button", { class: "text t", onclick: () => (pick || open)(w) }, w.title)),
    el("span", { class: "small" }, shown.map((a, i) => [i > 0 && ", ", author && a.id?.startsWith("A") ? el("button", { class: "text", onclick: () => author(a.id) }, a.name) : a.name]), w.authors.length > 4 && ` and ${w.authors.length - 4} more`),
    el("span", { class: "small soft" }, [w.venue, w.year, w.cited_by != null && plural(w.cited_by, "citation"), w.influential && "relies on this paper heavily"].filter(Boolean).join(", "),
      w.retracted && el("strong", { class: "nof" }, " Retracted")),
    w.reasons?.length > 0 && el("span", { class: "why" }, [...new Set(w.reasons)].join("; ")),
    w.stance && w.stance !== "mentions" && el("span", { class: "small" }, el("span", { class: "tag " + w.stance }, STANCE[w.stance]), w.stance_why && " " + w.stance_why),
    w.context && el("blockquote", { title: "How it mentions this paper" }, w.context.length > 320 ? w.context.slice(0, 320) + "…" : w.context),
    safeUrl(w.landing) && el("span", { class: "small" }, el("a", { href: w.landing, target: "_blank", rel: "noopener noreferrer" }, w.doi ? "DOI page" : "Website"), safeUrl(w.pdf_urls?.[0]) && [", ", el("a", { href: w.pdf_urls[0], target: "_blank", rel: "noopener noreferrer" }, "free PDF")]));
}

const box = document.getElementById("tip");
export function tip(e, text) {
  if (!text) { box.hidden = true; return; }
  const t = box;
  // An open dialog covers everything outside it.
  const home = document.querySelector("dialog[open]") || document.body;
  if (t.parentNode !== home) home.append(t);
  t.textContent = text;
  t.hidden = false;
  t.style.left = Math.min(e.clientX + 12, innerWidth - t.offsetWidth - 8) + "px";
  t.style.top = (e.clientY + t.offsetHeight + 24 > innerHeight ? e.clientY - t.offsetHeight - 10 : e.clientY + 16) + "px";
}
addEventListener("scroll", () => tip(), true);

/** Handlers for a mark in a chart: point at it to read what it is, click to open it. A finger can't point,
 *  so there the first tap tells what it is and the second opens it. */
let tapped = null;
export const hint = (text, go) => ({
  onpointermove: (e) => { if (e.pointerType !== "touch") tip(e, text); },
  onpointerleave: (e) => { if (e.pointerType !== "touch") tip(); },
  onclick: (e) => {
    if (e.pointerType === "touch" && tapped !== e.currentTarget) { tapped = e.currentTarget; return tip(e, text + (go ? " Tap again to open." : "")); }
    if (go) { tip(); go(); }
  },
});
addEventListener("pointerdown", (e) => { tip(); if (!tapped?.contains(e.target)) tapped = null; }, true);
