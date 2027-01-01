import * as pdfjs from "./vendor/pdfjs/pdf.min.mjs";
import { el, fill, svg, api, download, fileName, work, openKey, year, tip, norm, plural, pageChip, safeUrl, STANCE } from "./ui.js";
import { ic } from "./icons.js";
import { createReader } from "./reader.js";
import { lineage, bars } from "./charts.js";
import { renderChat, events } from "./chat.js";
import { openSettings } from "./settings.js";
import { searchView, compareView, askView, mapView } from "./across.js";
import { notesView, loadNotes, notesChanged, offerHighlight, openMark } from "./notes.js";
import { citeDialog } from "./cite.js";
import { followButton, followingView, updatesBar } from "./follow.js";
import { reviewsView, reviewView } from "./review.js";
import { view, scope, filterBar, organize, moveDialog, chips, NONE } from "./organize.js";
import { restoreButton } from "./backup.js";
import { figuresView } from "./figures.js";
import { termsView } from "./terms.js";
import { explainView } from "./explain.js";
import { noText, scanBar } from "./ocr.js";
import { printDialog } from "./print.js";
import { createPen } from "./pen.js";
import { wirePaper } from "./paper.js";
import { sectionIs, wireSections } from "./sections.js";
import * as tabs from "./tabs.js";

const $ = (id) => document.getElementById(id);
/** True in the frame that shows the second of two papers side by side. Other papers are then opened by the window around it. */
export const SIDE = location.search === "?side" && parent !== window;
document.body.classList.toggle("side", SIDE);
export const S = { id: 0, paper: null, watch: null, preprint: false, notes: [], tab: "overview", data: {} };

const TABS = [
  ["paper", "Paper", "paper"], ["overview", "Overview", "info"], ["notes", "Notes", "note"], ["chat", "Chat", "chat"], ["figures", "Figures", "figure"], ["terms", "Terms", "book"], ["method", "Method", "flask"], ["score", "Score", "gauge"], ["checks", "Checks", "shield"],
  ["references", "References", "list"], ["citations", "Cited by", "incoming"], ["similar", "Similar", "overlap"], ["people", "People", "people"],
  ["timeline", "Timeline", "clock"], ["news", "News", "news"], ["activity", "Current work", "pulse"],
];

// ---- status line ----
let statusTimer;
export function say(text, bad = false) {
  clearTimeout(statusTimer);
  const s = $("status");
  s.className = bad ? "bad" : "";
  if (!text) return fill(s);
  fill(s, text, bad && el("button", { class: "btn", onclick: () => say("") }, ic("close", "Dismiss")));
}
export const flash = (t) => { say(t); statusTimer = setTimeout(() => say(""), 3500); };

// ---- opening papers ----
let opening = 0;
async function run(label, job) {
  const me = ++opening;
  // Most papers open at once, and a line that comes and goes would push the page down and up.
  const slow = setTimeout(() => { if (me === opening) say(label); }, 400);
  try {
    const r = await job();
    if (me !== opening) return;
    say("");
    if (r.choices) return choose(r.choices, (w) => openPaper(openKey(w)));
    show(r);
  } catch (e) { if (me === opening) say(e.message, true); } finally { clearTimeout(slow); }
}
export const openPaper = (input) => SIDE ? parent.papercow.open(input) : run("Looking up the paper and fetching its PDF…", () => api("/open", { input }));

function uploadPdf(file) {
  if (!file) return;
  if (SIDE) return parent.papercow.upload(file);
  const f = new FormData();
  f.append("file", file);
  run(`Reading ${file.name}…`, async () => { const r = await api("/upload", f); reader.forgetOthers(); return r; }); // one of them may have a new PDF
}

export function choose(list, then) {
  const d = $("dlg");
  fill(d, el("h2", {}, "Which paper did you mean?"),
    el("ul", { class: "works" }, list.map((w) => work(w, { open: () => { d.close(); then(w); } }))),
    el("div", { class: "end" }, el("button", { class: "btn", onclick: () => d.close() }, "Cancel")));
  d.showModal();
}

export function show(r) {
  const same = S.id === r.paper.id;
  if (!same) reader.flush();
  Object.assign(S, { id: r.paper.id, paper: r.paper, watch: r.watch, labels: r.labels, preprint: r.preprint, scan: r.scan, notes: r.notes || [], data: {} });
  if (!same) S.tab = VIEWS[tabs.place(S.id)?.tab] ? tabs.place(S.id).tab : "overview";
  if (S.tab.startsWith("author:")) S.tab = "people";
  $("library").hidden = true;
  $("desk").hidden = false;
  document.title = r.paper.work.title + " | PaperCow";
  const want = "#paper=" + S.id;
  if (location.hash !== want) history.pushState(null, "", want);
  SIDE ? parent.papercow.beside(r.paper) : tabs.seen(r.paper);
  $("q").value = "";
  if (!same) reader.setMarks([]);
  loadNotes();
  pen.load();
  loadPdf();
  go(S.tab);
}
const reload = async (r) => show(await r);

async function route() {
  const h = location.hash.slice(1), i = h.indexOf("=");
  const [k, v] = i < 0 ? [h, ""] : [h.slice(0, i), h.slice(i + 1)];
  if (k === "open" && v) { history.replaceState(null, "", "#"); await library(); return openPaper(decodeURIComponent(v)); }
  if (k === "paper" && v) return run("Opening…", () => api("/papers/" + encodeURIComponent(v)));
  if (k === "search") {
    const cut = v.indexOf("&");
    return across((b) => searchView(b, decodeURIComponent(cut < 0 ? v : v.slice(0, cut)), cut < 0 ? "" : v.slice(cut + 1)), "Search");
  }
  if (k === "compare" && v) return across((b) => compareView(b, v), "Compare papers");
  if (k === "ask" && v) return across((b) => askView(b, v), "Ask these papers");
  if (k === "following") return across(followingView, "Following");
  if (k === "reviews") return across(reviewsView, "Systematic reviews");
  if (k === "review" && v) return across((b) => reviewView(b, v), "Review");
  if (k === "map") return across((b) => mapView(b, v), "Map of your library");
  library();
}

/** A page about the whole library, shown where the library list goes. */
function across(view, title) {
  readingMode(false);
  reader.close();
  hidePop();
  S.id = 0;
  tabs.draw();
  say("");
  document.title = title + " | PaperCow";
  $("desk").hidden = true;
  const box = $("library");
  box.hidden = false;
  box.scrollTop = 0;
  view(box);
}

/** Open a paper in the library at a page, highlighting a passage there. */
export function openAt(id, page, quote) {
  S.jumpTo = { id, page, quote };
  if (S.id === id) return toPage(page, quote);
  location.hash = "#paper=" + id;
}

// ---- library ----
/** Papers ticked in the library, for comparing or asking. Kept while the page is open. */
const sel = new Set();

export async function library() {
  readingMode(false);
  reader.close();
  hidePop();
  S.id = 0;
  tabs.draw();
  document.title = "PaperCow";
  $("desk").hidden = true;
  const box = $("library");
  box.hidden = false;
  if (location.hash) history.pushState(null, "", "#");
  let d;
  try { d = await api("/library"); } catch (e) { return say(e.message, true); }
  if (S.id || box.hidden || location.hash.length > 1) return; // another page was opened meanwhile
  if (d.notice) say(d.notice, true);
  const papers = d.papers;
  tabs.prune(papers.map((p) => p.id));
  if (!papers.length) {
    return fill(box, el("h1", {}, "Open your first paper"),
      el("p", { class: "sub" }, "Paste a DOI, arXiv ID, link or title above, or drop a PDF anywhere on this page."), zoteroBar(),
      el("div", { class: "start" }, el("span", { class: "soft" }, "Or try one of these:"),
        [["10.1109/tse.2025.3641486", "C2SaferRust (DOI)"], ["1706.03762", "Attention Is All You Need (arXiv)"]]
          .map(([k, t]) => el("button", { class: "text", onclick: () => openPaper(k) }, t))),
      el("div", { class: "start" }, el("span", { class: "soft" }, "Moving from another computer?"), restoreButton("text")));
  }
  for (const id of sel) if (!papers.some((p) => p.id === id)) sel.delete(id);
  const filters = filterBar(d, () => { sel.clear(); library(); }), part = scope(), of = (p) => d.labels[p.id] || NONE;
  const shown = papers.filter((p) => { const l = of(p); return (!view.collection || l.collections.includes(+view.collection)) && (!view.tag || l.tags.includes(view.tag)) && (!view.status || l.status === view.status); });
  const more = part && "&" + part;
  const q = el("input", { type: "search", placeholder: part ? "Search the text and notes of these papers" : "Search the text of all your papers, and your notes", "aria-label": "Search your papers" });
  const bar = el("div", { class: "selbar", role: "region", "aria-label": "Chosen papers" });
  const all = el("input", { type: "checkbox", onchange: () => tickAll(all.checked) });
  const tickAll = (on) => {
    sel.clear();
    if (on) shown.forEach((p) => sel.add(p.id));
    box.querySelectorAll(".shelf input").forEach((c) => { c.checked = on; });
    drawBar();
  };
  const drawBar = () => {
    const n = sel.size, ids = [...sel].join(",");
    all.checked = n > 0 && n === shown.length;
    all.indeterminate = n > 0 && n < shown.length;
    bar.hidden = !n;
    fill(bar, el("span", {}, `${plural(n, "paper")} chosen`),
      el("button", { class: "solid", disabled: n < 2 || n > 8, title: n < 2 ? "Choose at least two" : null, onclick: () => { location.hash = "#compare=" + ids; } }, ic("columns", "Compare")),
      el("button", { class: "btn", disabled: n > 8, onclick: () => { location.hash = "#ask=" + ids; } }, ic("chat", n === 1 ? "Ask this paper" : "Ask these papers")),
      el("button", { class: "text", onclick: () => tickAll(false) }, ic("close", "Clear selection")),
      el("button", { class: "btn", onclick: () => moveDialog([...sel], () => { sel.clear(); library(); }) }, ic("folder", "Move to collection")),
      el("button", { class: "btn", onclick: () => organize([...sel], () => { sel.clear(); library(); }) }, ic("tag", "Organize")),
      el("button", { class: "btn", onclick: () => citeDialog(n === 1 ? "Cite this paper" : `Cite ${n} papers`, "ids=" + ids) }, ic("quote", "Cite")),
      el("button", { class: "btn", onclick: () => confirmRemove(papers.filter((p) => sel.has(p.id))) }, ic("trash", "Remove")),
      n > 8 && el("span", { class: "small soft" }, "Compare and Ask take at most 8."));
  };
  fill(box, el("h1", {}, "Your library"), el("p", { class: "sub soft" }, `${plural(papers.length, "paper")}, newest first`), zoteroBar(), updatesBar(),
    el("div", { class: "row tools" },
      el("form", { class: "row find", role: "search", onsubmit: (e) => { e.preventDefault(); const v = q.value.trim(); if (v) location.hash = "#search=" + encodeURIComponent(v) + more; } }, q, el("button", { class: "btn" }, ic("search", "Search"))),
      el("button", { class: "btn", onclick: () => { location.hash = "#map" + (part && "=" + part); } }, ic("map", part ? "Map of these papers" : "Map of your library"))),
    el("div", { class: "row links" }, el("a", { href: "#following" }, ic("bell", "Following")), el("a", { href: "#reviews" }, ic("clipboard", "Systematic reviews")),
      el("button", { class: "text", onclick: () => part ? citeDialog("Cite these papers", part) : citeDialog("Cite your whole library", "") }, ic("quote", "Export citations")), el("a", { href: "/api/notes.md", download: "", onclick: saveNotes }, ic("download", "Export notes"))),
    el("p", { class: "small soft" }, "Tick papers to compare them side by side, ask them a question together, sort them into collections, or remove them."),
    filters, bar,
    !shown.length && el("p", { class: "none" }, view.collection && !view.tag && !view.status ? "This collection is empty. Under All, tick papers and choose Move to collection or Organize to add them." : "No papers match."),
    shown.length > 0 && el("div", { class: "row all" }, el("label", { class: "check" }, all, part ? `Select these ${plural(shown.length, "paper")}` : `Select all ${plural(shown.length, "paper")}`),
      !part && el("button", { class: "text small", onclick: () => confirmRemove(papers, true) }, "Clear library")),
    el("ul", { class: "shelf" }, shown.map((p) => el("li", {},
      el("input", { type: "checkbox", checked: sel.has(p.id), "aria-label": "Choose " + (p.work.title || "this paper"), onchange: (e) => { e.target.checked ? sel.add(p.id) : sel.delete(p.id); drawBar(); } }),
      el("span", { class: "yr" }, p.work.year || "n.d."),
      el("div", {}, el("a", { class: "t", href: "#paper=" + p.id }, p.work.title || "Untitled"),
        el("div", { class: "small soft" }, [names(p.work.authors), p.work.venue, !p.has_pdf && "no PDF yet", !p.matched && "not matched to a record"].filter(Boolean).join(", ")), chips(of(p), !view.collection)),
      el("button", { class: "btn", "aria-label": "Remove " + p.work.title, onclick: () => confirmRemove([p]) }, ic("trash", "Remove"))))));
  drawBar();
}
const names = (a) => a.length > 3 ? `${a[0].name} and ${a.length - 1} others` : a.map((x) => x.name).join(", ");

/** Say so when there is nothing to save, instead of downloading an error. */
async function saveNotes(e) {
  if (e.currentTarget.dataset.ok) return void delete e.currentTarget.dataset.ok;
  e.preventDefault();
  const a = e.currentTarget, r = await fetch("/api/notes.md").catch(() => null);
  if (!r?.ok) return say((await r?.json().catch(() => null))?.error || "The notes could not be read", true);
  a.dataset.ok = 1;
  a.click();
}

// ---- Zotero ----
function zoteroBar() {
  const bar = el("p", { class: "zbar small soft" });
  api("/settings").then(({ zotero: z, bib_problem }) => {
    if (bib_problem) say("Your .bib file is out of date. " + bib_problem, true);
    const pick = el("button", { class: "text", onclick: pickCollection }, z.collection ? "Change" : "Link a Zotero collection");
    if (!z.mode) return fill(bar, el("button", { class: "text", onclick: () => $("settings").click() }, "Connect Zotero"), " to bring in the papers of one of your collections.");
    if (!z.collection) return fill(bar, pick);
    fill(bar, "Linked to the Zotero collection ", el("strong", {}, z.collection_name), z.group_name && [" in ", el("strong", {}, z.group_name)], ". ",
      el("button", { class: "text", onclick: () => zoteroSync() }, ic("refresh", "Sync now")), " · ", el("button", { class: "text", onclick: () => confirmAgain(z.collection_name) }, "Import everything again"), " · ", pick);
  }).catch(() => {});
  return bar;
}

async function pickCollection() {
  const d = $("dlg");
  say("Asking Zotero for your libraries…");
  let z;
  try { z = (await api("/settings")).zotero; } catch (e) { return say(e.message, true); }
  const groups = await api("/zotero/groups").then((r) => r.groups).catch(() => null);
  say("");
  const known = (groups || []).some((g) => g.id === z.group);
  const lib = el("select", { "aria-label": "Zotero library" }, el("option", { value: "" }, "My Library"),
    (groups || []).map((g) => el("option", { value: g.id, selected: g.id === z.group }, g.name)),
    el("option", { value: "other", selected: !!z.group && !known }, "Another group, by its ID…"));
  const gid = el("input", { inputmode: "numeric", autocomplete: "off", placeholder: "Group ID, such as 1234567", value: known ? "" : z.group });
  const gidRow = el("form", { class: "row", onsubmit: (e) => { e.preventDefault(); show(); } }, gid, el("button", { class: "btn" }, "Show collections"));
  const note = el("p", { class: "small soft" }), list = el("ul", { class: "works" });
  const chosen = () => (lib.value === "other" ? gid.value.trim() : lib.value);
  async function show() {
    gidRow.hidden = lib.value !== "other";
    const g = chosen();
    fill(list);
    if (lib.value === "other" && !g) return fill(note, "The group ID is the number in the group’s address on zotero.org, as in zotero.org/groups/1234567.");
    fill(note, "Loading collections…");
    let cs;
    try { cs = (await api("/zotero/collections" + (g ? "?group=" + encodeURIComponent(g) : ""))).collections; } catch (e) { if (g === chosen()) fill(note, e.message); return; }
    if (g !== chosen()) return; // the choice changed while loading
    const gname = !g ? "" : lib.value === "other" ? `group ${g}` : lib.selectedOptions[0].textContent;
    fill(note, cs.length ? "" : "This library has no collections yet. Make one in Zotero, then try again.");
    fill(list, cs.map((c) => el("li", {},
      el("button", { class: "text t", onclick: async () => {
        d.close();
        try { await api("/settings", { zotero_group: g, zotero_group_name: gname, zotero_collection: c.key, zotero_collection_name: c.name }); } catch (e) { return say(e.message, true); }
        zoteroSync();
      } }, c.name),
      el("span", { class: "small soft" }, plural(c.items, "item")))));
  }
  lib.onchange = show;
  fill(d, el("h2", {}, "Which Zotero collection?"),
    el("p", { class: "small soft" }, "Its papers and the tags you gave them come into your library now, and new ones each time you press Sync now. Nothing is changed in Zotero."),
    el("label", { class: "f" }, "Library", lib, groups === null && el("span", { class: "small soft" }, "Your groups could not be listed. You can still type a group’s ID.")),
    gidRow, note, list,
    el("div", { class: "end" }, el("button", { class: "btn", onclick: () => d.close() }, "Cancel")));
  d.showModal();
  show();
}

function confirmAgain(name) {
  const d = $("dlg");
  fill(d, el("h2", {}, "Import everything again?"),
    el("p", {}, `Every paper in the Zotero collection “${name}” that is not in your library comes in, including papers you removed. Papers you still have are left as they are.`),
    el("p", { class: "small soft" }, "Tags from Zotero come back too. Notes, chats, collections and reading status deleted with a paper don’t. Nothing is changed in Zotero."),
    el("div", { class: "end" }, el("button", { class: "btn", onclick: () => d.close() }, "Cancel"), el("button", { class: "solid", onclick: () => { d.close(); zoteroSync(true); } }, "Import again")));
  d.showModal();
}

let syncing = false;
/** `again` also brings back papers that were removed here. */
async function zoteroSync(again = false) {
  if (syncing) return;
  syncing = true;
  say("Reading the Zotero collection…");
  let done = null;
  try {
    const r = await fetch("/api/zotero/sync" + (again ? "?again=1" : ""), { method: "POST", headers: { "x-papercow": "1" } });
    if (!r.headers.get("content-type")?.startsWith("text/event-stream")) throw new Error((await r.json().catch(() => ({}))).error || `Something went wrong (${r.status})`);
    for await (const [k, v] of events(r.body)) {
      if (k === "item") say(`Bringing in ${v.n} of ${v.total} from Zotero: ${v.title}`);
      if (k === "done") done = v;
    }
    if (!done) throw new Error("The connection dropped during the sync. Press " + (again ? "Import everything again" : "Sync now") + " to carry on.");
  } catch (e) { syncing = false; return say(e.message, true); }
  syncing = false;
  if (!S.id) await library();
  const out = [done.added ? `Added ${plural(done.added, "paper")} from Zotero.` : "No new papers from Zotero."];
  if (done.tagged) out.push(`Added new tags to ${plural(done.tagged, "paper")} you already had.`);
  const miss = done.missing;
  if (miss.length) out.push(`${plural(miss.length, "item")} could not be found: ${miss.slice(0, 3).map((m) => `“${m.title}” (${m.why})`).join("; ")}${miss.length > 3 ? `; and ${miss.length - 3} more` : ""}. Open them by DOI or upload their PDFs.`);
  if (done.problem) out.push(`Stopped early: ${done.problem}`);
  miss.length || done.problem ? say(out.join(" "), true) : flash(out.join(" "));
}

/** `whole` when it is the entire library. */
function confirmRemove(list, whole = false) {
  const d = $("dlg"), n = list.length, ids = list.map((p) => p.id), go = el("button", { class: "solid" }, n === 1 ? "Remove" : `Remove ${plural(n, "paper")}`);
  const zotero = el("p", { class: "small soft" });
  fill(d, el("h2", {}, whole ? "Clear your library?" : n === 1 ? "Remove this paper?" : `Remove ${plural(n, "paper")}?`),
    el("p", {}, n === 1 ? `“${list[0].work.title}”, its saved PDF, notes and chat will be deleted from this computer.`
      : `${whole ? `All ${plural(n, "paper")}` : `These ${plural(n, "paper")}`}, with their saved PDFs, notes and chats, will be deleted from this computer. This can’t be undone.`),
    n > 1 && !whole && el("ul", { class: "picks small" }, list.map((p) => el("li", {}, p.work.title || "Untitled"))),
    n > 1 && el("p", { class: "small soft" }, "Your collections and systematic reviews stay. To be able to go back, save a backup in Settings first."), zotero,
    el("form", { method: "dialog", onsubmit: async (e) => {
      e.preventDefault();
      go.disabled = true;
      try { await api("/papers", { ids }, "DELETE"); ids.forEach((id) => sel.delete(id)); d.close(); library(); flash(`Removed ${plural(n, "paper")}`); } catch (x) { d.close(); say(x.message, true); }
    } }, el("div", { class: "end" }, el("button", { type: "button", class: "btn", onclick: () => d.close() }, n === 1 ? "Keep it" : "Keep them"), go)));
  api("/settings").then((s) => { if (s.zotero.collection) fill(zotero, "Papers that came from Zotero are not brought back by Sync now. Import everything again, in your library, brings them back."); }).catch(() => {});
  d.showModal();
}

// ---- tabs ----
/** Beside a second paper there is little room, so the panel comes when a tab is chosen, and goes when it is chosen again. */
function pickTab(k) {
  const b = document.body.classList;
  if (b.contains("split") && !narrow() && b.contains("peek") && S.tab === k) return b.remove("peek");
  b.add("peek");
  go(k);
}
function rail() {
  fill($("rail"), TABS.map(([k, t, icon]) => el("button", { class: k === "paper" ? "paperTab" : "", "data-tab": k, onclick: () => pickTab(k) }, ic(icon, t), " ", el("span", { class: "n" }))));
}

/** The number next to each tab, with what it counts. Tabs not listed, or not known yet, have none. */
const COUNTS = {
  notes: (d) => d.notes && [d.notes.notes.length, "highlight or note", "highlights and notes"],
  figures: (d) => d.figures && [d.figures.items.length, "figure or table", "figures and tables"],
  terms: (d) => d.terms && [d.terms.abbreviations.length + d.terms.symbols.length, "abbreviation or symbol", "abbreviations and symbols"],
  score: (d) => d.score?.total != null && [d.score.total, "out of 100", "out of 100"],
  checks: (d) => (d.notices || !S.paper.matched) && (S.paper.text_chars < 500 ? d.notices : d.stats && d.availability) && [
    (d.notices ? d.notices.notices.length + d.notices.refs.length : 0) + (d.stats ? d.stats.inconsistent + d.stats.grim.impossible.length : 0)
      + (d.availability?.links.filter((l) => LINK_STATUS[l.status]?.[1] === "disputes").length || 0), "thing to look at", "things to look at"],
  references: (d) => d.references && [d.references.items.length + d.references.unmatched.length, "reference", "references"],
  citations: (d) => { const n = d["cites:top"]?.total ?? S.paper.work.cited_by; return n != null && [n, "citing paper", "citing papers"]; },
  similar: (d) => d.similar && [d.similar.items.length, "related paper", "related papers"],
  people: (d) => { const n = d.people?.items.length || S.paper.work.authors.length; return n > 0 && [n, "author", "authors"]; },
  timeline: (d) => d.timeline && [d.timeline.events.length, "event", "events"],
  news: (d) => d.news && [d.news.news.length + d.news.talk.length, "news item or discussion", "news items and discussions"],
  activity: (d) => d.activity && [d.activity.papers.length + d.activity.repos.length, "recent paper or repository", "recent papers and repositories"],
};
const short = new Intl.NumberFormat("en", { notation: "compact" });
export function counts() {
  if (!S.id) return;
  for (const b of $("rail").children) {
    const c = COUNTS[b.dataset.tab]?.(S.data);
    b.querySelector(".n").textContent = c ? short.format(c[0]) : "";
    const name = b.querySelector(".sr").textContent;
    b.dataset.tip = c ? `${name}: ${c[0].toLocaleString()} ${c[0] === 1 ? c[1] : c[2]}` : name;
  }
}
/** Gets the numbers that need nothing beyond what the Overview asks for. The other tabs get theirs when they are opened. */
async function early() {
  const id = S.id, store = S.data, p = S.paper;
  if (store.early) return;
  store.early = true;
  const get = (key) => S.data === store ? fetchOnce(id, key, key).catch(() => {}) : null;
  if (p.text_chars >= 500) { get("figures"); get("terms"); }
  // The score is worked out from these two, so it waits for them.
  await Promise.all([get("references"), p.matched && get("notices")]);
  get("score");
}

export function go(tab, then) {
  $("desk").classList.toggle("reading", tab === "paper");
  for (const b of $("rail").children) b.setAttribute("aria-current", b.dataset.tab === tab);
  if (tab === "paper") return;
  S.tab = tab;
  if (VIEWS[tab] && tab !== "explain") tabs.setPlace(S.id, { tab });
  S.stale = false;
  const box = $("panel");
  box.scrollTop = 0;
  fill(box);
  VIEWS[tab](box, then);
  counts();
  early();
}
/** One panel at a time, at the same widths as in app.css. */
export const narrow = () => !SIDE && matchMedia("(max-width:900px),(max-width:1100px) and (orientation:portrait)").matches;

/** Reading mode: only the paper, on the whole screen. */
export function readingMode(on) {
  const b = document.body.classList;
  if (b.contains("focus") === on) return;
  hidePop();
  if (on && narrow()) go("paper");
  b.toggle("focus", on);
  fill($("focus"), ic(on ? "shrink" : "expand", on ? "Leave reading mode" : "Reading mode"));
  $("focus").dataset.tip = on ? "Leave reading mode (Esc)" : "Reading mode: only the paper, on the whole screen (F11)";
  $("focus").setAttribute("aria-pressed", String(on));
  if (window.ipc) window.ipc.postMessage(on ? "fullscreen" : "window"); // the Windows app
  else if (on) document.documentElement.requestFullscreen?.().catch(() => {}); // refused: it fills the window instead
  else if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
  if (!on && S.stale && S.tab === "notes" && $("panel").offsetParent) go("notes");
}
/** Bring back the side panel, for something that opens in it. */
export function showPanel() { readingMode(false); document.body.classList.add("peek"); }
export function toPage(page, quote) {
  if (narrow()) go("paper");
  reader.jump(page, quote);
}

/** Load a panel's data once, then draw it. Ignores answers that arrive after the user moved on. */
export async function load(box, key, path, draw, label = "Loading…") {
  const id = S.id, tab = S.tab;
  const here = () => S.id === id && S.tab === tab;
  if (S.data[key]) return draw(S.data[key]);
  const wait = el("p", { class: "soft", role: "status" }, label);
  box.append(wait);
  try {
    const d = await fetchOnce(id, key, path);
    if (here()) { wait.remove(); draw(d); }
  } catch (e) {
    if (here()) wait.replaceWith(el("div", { class: "warn" }, el("p", {}, e.message), el("button", { class: "text", onclick: () => go(tab) }, ic("refresh", "Try again"))));
  }
}
const flight = {};
function fetchOnce(id, key, path) {
  const store = S.data, k = id + "/" + key + path;
  if (store[key]) return Promise.resolve(store[key]);
  return flight[k] ||= api(`/papers/${id}/${path}`).then((d) => { store[key] = d; if (S.data === store) counts(); return d; }).finally(() => delete flight[k]);
}
const warnings = (d) => (d.warnings || []).length ? el("div", { class: "warn small" }, d.warnings.map((w) => el("p", {}, w))) : null;
const list = (items, opt) => el("ul", { class: "works" }, items.map((w) => work(w, { open: () => openPaper(openKey(w)), author: showAuthor, ...opt })));

const VIEWS = { overview, notes: notesView, chat: (b) => renderChat(b), figures: figuresView, terms: termsView, explain: explainView, method, score, checks, references, citations, similar, people, timeline, news, activity };

function overview(box) {
  const p = S.paper, w = p.work;
  const link = (u, t) => safeUrl(u) && el("a", { href: u, target: "_blank", rel: "noopener noreferrer" }, t);
  const flags = el("div", { class: "flags" }, w.retracted && el("p", { class: "alarm" }, "This paper has been retracted."));
  if (p.matched) fetchOnce(S.id, "notices", "notices").then((d) => {
    if (!flags.isConnected) return;
    fill(flags, d.notices.map(noticeP), d.refs.length > 0 && el("p", { class: "warn" }, refsFlagged(d.refs.length), " ", el("button", { class: "text", onclick: () => go("checks") }, "See Checks")));
  }).catch(() => {});
  const newer = el("div");
  if (S.preprint) fetchOnce(S.id, "published", "published").then((d) => { if (d.work && newer.isConnected) fill(newer, publishedNote(d.work)); }).catch(() => {});
  box.append(...[
    flags, scanBar(), newer,
    el("h1", {}, w.title || "Untitled"),
    labelRow(),
    el("div", { class: "names" }, w.authors.map((a) => a.id ? el("button", { class: "text", onclick: () => showAuthor(a.id) }, a.name) : el("span", {}, a.name))),
    el("p", { class: "soft" }, [w.venue, w.date || w.year, w.kind && w.kind.replaceAll("-", " ")].filter(Boolean).join(", ")),
    ...S.notes.map((n) => el("p", { class: "warn" }, n)),
    !p.matched && el("button", { class: "btn", onclick: matchDialog }, "Match to a record"),
  ].filter(Boolean));
  const fig = el("div");
  box.append(fig);
  if (p.matched) drawLineage(fig);
  box.append(...[
    el("section", { class: "sec" }, el("h2", {}, "Abstract"), el("p", { class: "lead" }, w.abstract || "No abstract on record. Open the PDF to read it.")),
    el("dl", { class: "facts sec" }, [
      ["Cited by", w.cited_by != null && w.cited_by.toLocaleString()], ["References", w.refs.length || null],
      ["Topic", w.topic], ["Keywords", w.keywords.join(", ")], ["License", w.license], ["Funding", w.funders.join(", ")],
      ["DOI", w.doi && link("https://doi.org/" + w.doi, w.doi)], ["arXiv", w.arxiv && link("https://arxiv.org/abs/" + w.arxiv, w.arxiv)],
    ].filter((r) => r[1]).flatMap(([k, v]) => [el("dt", {}, k), el("dd", {}, v)])),
    el("div", { class: "row" },
      el("button", { class: "btn", onclick: () => citeDialog("Cite this paper", "ids=" + S.id) }, ic("quote", "Cite")),
      p.has_pdf && pdfButton("Replace the PDF", "text"),
      link(w.landing, ic("out", "Publisher’s page")),
      p.matched && el("button", { class: "text", onclick: matchDialog }, "Wrong paper?")),
  ].filter(Boolean));
}

/** Status, collections and tags of the open paper. */
function labelRow() {
  const row = el("div", { class: "row small" }), id = S.id;
  const draw = () => fill(row, chips(S.labels), S.labels.collections.length > 0 && el("span", { class: "soft" }, `In ${plural(S.labels.collections.length, "collection")}`),
    el("button", { class: "text", onclick: () => organize([id], (r) => { if (S.id === id) { S.labels = r.labels[id] || NONE; draw(); } }) }, ic("tag", "Organize")));
  draw();
  return row;
}

/** Offered when a preprint in the library has come out somewhere. */
function publishedNote(w) {
  const id = S.id;
  const pick = (use) => async () => {
    try {
      const r = await api(`/papers/${id}/published`, { use });
      if (S.id !== id) return;
      show(r);
      if (use) flash("Now using the published version." + (r.paper.has_pdf ? " If its PDF differs, add it with “Replace the PDF”." : ""));
    } catch (e) { say(e.message, true); }
  };
  return el("div", { class: "warn" }, el("p", {}, "This preprint has been published in ", el("strong", {}, w.venue), w.year && ` (${w.year})`, ". ", w.doi && el("a", { href: "https://doi.org/" + w.doi, target: "_blank", rel: "noopener noreferrer" }, "Published version")),
    el("p", { class: "small soft" }, "Switching changes the details and the citation. Your PDF, notes, chat and BibTeX key stay."),
    el("div", { class: "row" }, el("button", { class: "solid", onclick: pick(true) }, "Use the published version"), el("button", { class: "btn", onclick: pick(false) }, "Keep the preprint")));
}

/** A button that adds a PDF file to the open paper. */
function pdfButton(label, cls) {
  const id = S.id;
  const pick = el("input", { type: "file", accept: "application/pdf,.pdf", hidden: true, onchange: async () => {
    if (!pick.files[0]) return;
    const f = new FormData();
    f.append("file", pick.files[0]);
    try { say("Reading the PDF…"); const r = await api(`/papers/${id}/pdf`, f); reader.forgetOthers(); say(""); if (S.id === id) show(r); } catch (e) { say(e.message, true); }
  } });
  return [el("button", { class: cls, onclick: () => pick.click() }, cls === "text" ? ic("upload", label) : label), pick];
}

function matchDialog() {
  const d = $("dlg"), id = S.id;
  const inp = el("input", { value: S.paper.matched ? "" : S.paper.work.title });
  const err = el("p", { class: "nof", role: "alert" });
  const send = async (input) => {
    err.textContent = "Searching…";
    try {
      const r = await api(`/papers/${id}/match`, { input });
      if (r.choices) return fill(d, el("h2", {}, "Which one is it?"), list(r.choices, { open: undefined, pick: (w) => send(openKey(w)) }), el("button", { class: "btn", onclick: () => d.close() }, "Cancel"), err), err.textContent = "";
      d.close();
      show(r);
    } catch (e) { err.textContent = e.message; }
  };
  fill(d, el("h2", {}, "Match to a record"), el("p", { class: "soft" }, "Your PDF and chat stay as they are. Only the title, authors and citations change."),
    el("form", { onsubmit: (e) => { e.preventDefault(); send(inp.value); } }, el("label", { class: "f" }, "DOI, arXiv ID or title", inp), err,
      el("div", { class: "end" }, el("button", { type: "button", class: "btn", onclick: () => d.close() }, "Cancel"), el("button", { class: "solid" }, "Find record"))));
  d.showModal();
  inp.select();
}

async function drawLineage(box) {
  const id = S.id;
  fill(box, el("p", { class: "soft small" }, "Drawing its place among other papers…"));
  const [r, c] = await Promise.allSettled([fetchOnce(id, "references", "references"), fetchOnce(id, "cites:top", "citations?sort=cited_by_count:desc")]);
  if (!box.isConnected) return;
  const refs = r.value?.items || [], cites = c.value?.items || [];
  if (!refs.length && !cites.length) return fill(box);
  fill(box, lineage(S.paper.work, refs, cites, c.value?.total || cites.length, (w) => openPaper(openKey(w))));
}

export const LABEL = {
  research_questions: "Research questions", methodology: "Methodology", datasets: "Data and benchmarks", test_setup: "How it was tested",
  validation: "How results were validated", results: "Main results", limitations: "Limitations", future_work: "Future work", contributions: "Contributions",
};
function method(box) {
  box.append(el("h2", {}, "How the study was done"));
  if (S.paper.text_chars < 500) return box.append(noText("Add the PDF to see the method."));
  load(box, "method", "method", (d) => {
    const ai = d.mode === "ai";
    const btn = el("button", { class: ai ? "btn" : "solid", onclick: async () => {
      const id = S.id;
      btn.disabled = true;
      btn.textContent = "Reading the paper…";
      try {
        const store = S.data, r = await api(`/papers/${id}/method`, {});
        store.method = r;
        if (S.id === id && S.tab === "method") go("method");
      } catch (e) { btn.disabled = false; btn.textContent = "Try again"; note.textContent = e.message; note.className = "nof"; }
    } }, ai ? "Read again" : "Read with AI");
    const note = el("p", { class: "small soft" }, ai
      ? `Read by ${d.model}${d.whole ? "" : ", from excerpts because the paper is long"}. Every quote was checked against the PDF.`
      : "These sentences were picked by simple rules, so some will be off. An AI model gives a proper summary, with its quotes checked against the PDF.");
    box.append(el("div", { class: "row" }, btn), note, d.summary ? el("p", { class: "lead" }, d.summary) : "");
    for (const [k, t] of Object.entries(LABEL)) {
      const items = d.sections[k] || [];
      box.append(el("section", { class: "sec" }, el("h3", {}, t), items.length
        ? el("ul", { class: "points" }, items.map((i) => el("li", {}, el("div", {}, i.text, " ", i.page && pageChip(i.page, i.quote), i.inferred && el("span", { class: "small soft" }, " Worked out by the AI, not stated directly.")),
          ai && i.quote && el("blockquote", {}, i.quote), ai && !i.page && el("span", { class: "nof" }, i.quote ? "This quote was not found in the PDF. Check it before relying on it." : "No supporting quote given."))))
        : el("p", { class: "soft" }, ai ? "The paper does not say." : "Nothing found.")));
    }
  });
}

function score(box) {
  box.append(el("h2", {}, "Quality score"));
  load(box, "score", "score", (d) => draw(d, false));
  function draw(d, edit) {
    fill(box, el("h2", {}, "Quality score"));
    if (d.retracted) box.append(el("p", { class: "alarm" }, "Retracted papers don’t get a score."));
    else box.append(el("p", {}, el("span", { class: "big" }, d.total ?? "–"), " out of 100"));
    box.append(el("p", { class: "small soft" }, `Based on ${d.coverage}% of the weighted checks${d.coverage < 100 ? "; the rest could not be judged and are left out" : ""}. The score shows what the paper reports and how it was received. It can’t tell whether the findings are right, and checks such as statistics don’t suit every kind of paper.`));
    const inputs = {};
    const save = async (weights) => {
      const id = S.id;
      try {
        await api("/settings", { weights });
        const store = S.data;
        delete store.score;
        const n = await api(`/papers/${id}/score`);
        store.score = n;
        counts();
        if (S.id === id && S.tab === "score") draw(n, false);
      } catch (e) { say(e.message, true); }
    };
    box.append(el("div", { class: "row" }, edit
      ? [el("button", { class: "solid", onclick: () => save(Object.fromEntries(Object.entries(inputs).map(([k, i]) => [k, +i.value || 0]))) }, "Save weights"),
        el("button", { class: "btn", onclick: () => save({}) }, "Use defaults"), el("button", { class: "btn", onclick: () => draw(d, false) }, "Cancel")]
      : el("button", { class: "btn", onclick: () => draw(d, true) }, ic("sliders", "Change weights"))));
    for (const g of [...new Set(d.metrics.map((m) => m.group))]) {
      box.append(el("section", {}, el("h3", {}, g), d.metrics.filter((m) => m.group === g).map((m) => el("div", { class: "metric" },
        el("span", {}, m.name),
        edit ? (inputs[m.id] = el("input", { type: "number", min: 0, max: 100, value: m.weight, "aria-label": "Weight for " + m.name }))
          : el("span", { class: "num" }, m.points == null ? "Not judged" : `${+m.points.toFixed(1)} / 10`),
        el("div", { class: "bar" }, el("i", { style: `width:${(m.points || 0) * 10}%` })),
        el("div", { class: "r small soft" }, `${m.reason}${/[.!?]$/.test(m.reason) ? "" : "."} Weight ${m.weight}. `, m.page && pageChip(m.page, m.quote))))));
    }
  }
}

function references(box, focusNo) {
  box.append(el("h2", {}, "Papers it cites"));
  load(box, "references", "references", (d) => {
    const q = el("input", { type: "search", placeholder: "Filter by title, author or year", "aria-label": "Filter references" });
    const out = el("div");
    const draw = () => {
      const k = norm(q.value);
      const items = d.items.filter((w) => norm(w.title + w.authors.map((a) => a.name).join("") + w.year).includes(k));
      const rest = d.unmatched.filter((r) => norm(r.text).includes(k));
      fill(out, list(items, { ref: true }), rest.length > 0 && el("section", {}, el("h3", { style: "margin-top:1.2rem" }, "Only in the printed list"),
        el("p", { class: "small soft" }, "No database record is linked to these. They are often websites, books or manuals."),
        el("ul", { class: "works" }, rest.map((r) => el("li", { "data-no": r.no }, el("span", {}, el("span", { class: "no" }, `[${r.no}]`), " ", r.text),
          el("div", { class: "row small" }, pageChip(r.page), el("button", { class: "text", onclick: () => openPaper(refTitle(r.text)) }, ic("search", "Search for it"))))))));
    };
    q.oninput = draw;
    const flag = el("div");
    fill(box, el("h2", {}, "Papers it cites"), el("p", { class: "soft" }, plural(d.items.length + d.unmatched.length, "reference")), warnings(d), flag, el("div", {}, q), out);
    if (S.paper.matched) fetchOnce(S.id, "notices", "notices").then((n) => {
      if (flag.isConnected && n.refs.length) fill(flag, el("p", { class: "warn" }, refsFlagged(n.refs.length), " ", el("button", { class: "text", onclick: () => go("checks") }, "See which")));
    }).catch(() => {});
    draw();
    if (focusNo) {
      const li = out.querySelector(`[data-no="${focusNo}"]`);
      li?.scrollIntoView({ block: "center" });
      li?.classList.add("hit");
    }
  }, "Loading references…");
}
/** Best guess at the title inside a printed reference. */
export function refTitle(t) {
  const url = t.match(/10\.\d{4,9}\/\S+/);
  if (url) return url[0];
  const quoted = t.match(/[“"]([^”"]{10,})[”"]/);
  if (quoted) return quoted[1];
  const parts = t.split(/\.\s+/).filter((p) => p.split(" ").length > 2 && !/^([A-Z]\.?[ ,-]*)+/.test(p.slice(0, 3)));
  return (parts[0] || t).slice(0, 200);
}

function citations(box) {
  const sorts = { "cited_by_count:desc": "Most cited", "publication_date:desc": "Newest", "publication_date:asc": "Oldest" };
  let sort = Object.keys(sorts)[0], page = 1, items = [];
  const more = el("button", { class: "btn", onclick: () => { page++; next(); } }, ic("down", "Show more"));
  const out = el("div"), info = el("p", { class: "soft" });
  const sel = el("select", { "aria-label": "Sort", onchange: () => { sort = sel.value; page = 1; items = []; fill(out); next(); } }, Object.entries(sorts).map(([v, t]) => el("option", { value: v }, t)));
  const how = el("section", { class: "how" });
  box.append(el("h2", {}, "Papers that cite it"), how, el("div", { class: "row" }, info, sel, S.paper.work.id && followButton("paper", S.paper.work.id, S.paper.work.title, S.watch, "Follow new ones")), out, more);
  if (S.paper.matched) stanceView(how);
  more.hidden = true;
  let turn = 0;
  async function next() {
    const id = S.id, me = ++turn;
    more.hidden = true;
    info.textContent = "Loading…";
    try {
      const d = await fetchOnce(id, page === 1 && sort.startsWith("cited") ? "cites:top" : `cites:${sort}:${page}`, `citations?sort=${sort}&page=${page}`);
      if (me !== turn || !box.contains(out)) return;
      items = items.concat(d.items);
      info.textContent = d.total ? `${d.total.toLocaleString()} found` : "No citing papers found yet.";
      fill(out, warnings(d), list(items));
      more.hidden = items.length >= d.total || !d.items.length;
    } catch (e) { info.textContent = e.message; more.hidden = page === 1; page = Math.max(1, page - 1); }
  }
  next();
}

/** How citing papers use this one: backing it up, pushing back, or only mentioning it. */
function stanceView(box) {
  const id = S.id;
  load(box, "stance", "stance", draw, "Reading how citing papers mention it…");
  function draw(d) {
    if (!d.with_context) return fill(box, warnings(d));
    const c = d.counts, ai = d.mode === "ai";
    const btn = d.ai_ready && el("button", { class: "btn", onclick: async () => {
      btn.disabled = true;
      btn.textContent = "Sorting…";
      try {
        const store = S.data, n = await api(`/papers/${id}/stance`, {});
        store.stance = n;
        for (const k of Object.keys(store)) if (k.startsWith("cites:")) delete store[k];
        if (S.id === id && S.tab === "citations") go("citations");
      } catch (e) { btn.disabled = false; btn.textContent = "Try again"; say(e.message, true); }
    } }, ai ? "Sort again with AI" : "Sort with AI");
    const group = (k) => {
      const items = d.items.filter((w) => w.stance === k);
      return items.length > 0 && el("details", { open: k === "disputes" && items.length <= 5 }, el("summary", {}, `${STANCE[k]} (${items.length})`), list(items));
    };
    fill(box, el("h3", {}, "How citing papers use it"),
      el("p", { class: "tags" }, el("span", { class: "tag disputes" }, `${c.disputes} push back`), el("span", { class: "tag supports" }, `${c.supports} back it up`), el("span", { class: "tag" }, `${c.mentions} only mention it`)),
      el("p", { class: "small soft" }, `Sorted ${ai ? `by ${d.model}` : "by word rules"} from the sentences in which ${plural(d.with_context, "citing paper")} mention it, as Semantic Scholar has them. `,
        ai ? "Each reason is the model’s reading, so check the sentence before relying on it." : `Word rules miss a lot and can’t always tell which paper a sentence is about.${d.ai_ready ? "" : " Set up an AI model in Settings to sort them more carefully."}`),
      btn && el("div", { class: "row" }, btn), warnings(d), group("disputes"), group("supports"));
  }
}

function similar(box) {
  box.append(el("h2", {}, "Closely related papers"));
  load(box, "similar", "similar", (d) => box.append(...[warnings(d), d.items.length
    ? el("p", { class: "small soft" }, "Ranked by shared references and by what Semantic Scholar and OpenAlex suggest.") : el("p", {}, "No close relatives found."), list(d.items)].filter(Boolean)), "Comparing reference lists…");
}

// ---- checks ----
const WHAT = {
  retraction: "This paper has been retracted", concern: "An expression of concern has been published about this paper",
  correction: "This paper has been corrected", update: "This paper has been updated",
};
const SHORT = { retraction: "Retracted", concern: "Expression of concern", correction: "Corrected", update: "Updated" };
const noticeMore = (x) => [x.date && ` (${x.date})`, ".", x.source === "retraction-watch" && " Reported by Retraction Watch.", x.source === "OpenAlex" && " Marked in OpenAlex.",
  x.doi && [" ", el("a", { href: "https://doi.org/" + x.doi, target: "_blank", rel: "noopener noreferrer" }, "Read the notice")]];
const noticeP = (x) => el("p", { class: x.kind === "retraction" ? "alarm" : "warn" }, WHAT[x.kind] || x.label, noticeMore(x));
const refsFlagged = (n) => `${plural(n, "paper")} it cites ${n === 1 ? "has" : "have"} been retracted, corrected or flagged.`;

function checks(box) {
  const a = el("section", { class: "sec" }), b = el("section", { class: "sec" }), c = el("section", { class: "sec" });
  box.append(el("h2", {}, "Checks"),
    el("p", { class: "small soft" }, "Three things that are easy to miss while reading: notices about the paper and the papers it cites, statistics that don’t add up, and links to code and data that lead nowhere. Each check is mechanical, so read its reasons before drawing conclusions."),
    a, b, c);
  a.append(el("h3", {}, "Retractions and corrections"));
  b.append(el("h3", {}, "Reported statistics"));
  c.append(el("h3", {}, "Code and data"));
  if (S.paper.matched) load(a, "notices", "notices", (d) => a.append(...noticesView(d).filter(Boolean)), "Asking Crossref…");
  else a.append(el("p", { class: "soft" }, "Match this PDF to a record first, so its DOI is known."));
  if (S.paper.text_chars < 500) {
    const why = S.paper.has_pdf ? "This PDF has no readable text, so there is nothing to check." : "Add the PDF to check this.";
    return b.append(el("p", { class: "warn" }, why)), c.append(el("p", { class: "warn" }, why));
  }
  load(b, "stats", "stats", (d) => b.append(...statsView(d).flat().filter(Boolean)), "Recomputing p-values…");
  load(c, "availability", "availability", (d) => c.append(...availabilityView(d).filter(Boolean)), "Visiting the links in the paper…");
}

function noticesView(d) {
  const out = [warnings(d)];
  if (d.notices.length) out.push(...d.notices.map(noticeP));
  else out.push(el("p", {}, d.doi ? "Crossref and OpenAlex list no retraction, correction or expression of concern for this paper." : "This paper has no DOI, so Crossref can’t be asked. OpenAlex lists no retraction."));
  if (d.refs.length) {
    out.push(el("p", { class: "warn" }, refsFlagged(d.refs.length), " Check how much the paper relies on ", d.refs.length === 1 ? "it." : "them."),
      el("ul", { class: "works" }, d.refs.map((r) => {
        const li = work(r.work, { open: () => openPaper(openKey(r.work)), author: showAuthor, ref: true });
        li.append(...r.notices.map((x) => el("span", { class: x.kind === "retraction" ? "nof" : "small" }, SHORT[x.kind] || x.label, noticeMore(x))));
        return li;
      })));
  } else if (d.refs_total) out.push(el("p", { class: "soft" }, `None of the ${plural(d.refs_checked, "reference")} with a DOI has a notice.`));
  out.push(el("p", { class: "small soft" }, "From Crossref, which includes the Retraction Watch database, and from OpenAlex. A notice can be missing if the publisher never registered it."));
  return out;
}

function statsView(d) {
  const out = [];
  if (!d.has_text) out.push(el("p", { class: "warn" }, "Little readable text, so results may be missed."));
  if (!d.tests.length) out.push(el("p", {}, "No test results written out in the text, such as “t(28) = 2.20, p = .04”, were found. Papers without significance tests, or with results only in tables, have nothing to check here."));
  else {
    const n = d.inconsistent;
    out.push(el("p", {}, `${plural(d.tests.length, "test result")} found. `, n
      ? `${n} ${n === 1 ? "doesn’t" : "don’t"} match the p-value printed with ${n === 1 ? "it" : "them"}${d.decision ? `, and ${d.decision} of ${n === 1 ? "it" : "these"} would change whether the result is significant` : ""}.`
      : "Every p-value matches its test statistic."));
    const row = (t) => el("li", {}, el("div", {}, el("code", {}, t.printed), " ", pageChip(t.page, t.quote)),
      el("span", { class: t.verdict === "decision" ? "nof" : t.verdict === "ok" ? "small soft" : "small" },
        t.verdict === "ok" ? `Recomputed: ${t.computed}. ${t.note}` : `Printed ${t.reported}, recomputed ${t.computed}. ${t.note}`));
    const bad = d.tests.filter((t) => t.verdict !== "ok"), good = d.tests.filter((t) => t.verdict === "ok");
    if (bad.length) out.push(el("ul", { class: "points" }, bad.map(row)));
    if (good.length) out.push(el("details", {}, el("summary", {}, `${plural(good.length, "result")} that ${good.length === 1 ? "matches" : "match"}`), el("ul", { class: "points" }, good.map(row))));
  }
  const g = d.grim;
  if (g.checked) {
    out.push(el("h4", {}, "Means and sample sizes"), g.impossible.length
      ? [el("p", {}, `${g.impossible.length} of ${plural(g.checked, "mean")} can’t come from whole-number data with the sample size given next to ${g.impossible.length === 1 ? "it" : "them"}:`),
        el("ul", { class: "points" }, g.impossible.map((m) => el("li", {}, el("div", {}, el("code", {}, `M = ${m.mean}, n = ${m.n}`), " ", pageChip(m.page, "M = " + m.mean)), el("span", { class: "small soft" }, m.printed))))]
      : el("p", {}, `${plural(g.checked, "mean")} checked against the sample size given next to ${g.checked === 1 ? "it" : "them"}; all are possible.`),
      el("p", { class: "small soft" }, "This check (GRIM) only applies to whole-number data, such as answers to a single rating question, or counts. Averages over several questions, or of measurements such as times, can take any value, so a flag may be fine."));
  }
  out.push(el("p", { class: "small soft" }, "Each p-value is recomputed from its test statistic and degrees of freedom, allowing for rounding, as the statcheck tool does. Only results written out in the text are read, not tables. A mismatch is often a typo, but one that changes whether a result is significant deserves a closer look."));
  return out;
}

const LINK_STATUS = { ok: ["Works", "supports"], empty: ["Empty", "disputes"], gone: ["Not found", "disputes"], closed: ["Not public", "disputes"], unchecked: ["Not checked", ""] };
function availabilityView(d) {
  const out = [];
  if (d.statements.length) out.push(el("ul", { class: "points" }, d.statements.map((s) => el("li", {}, el("div", {}, s.text, " ", pageChip(s.page, s.text)),
    s.restricted ? el("span", { class: "small" }, "Says some material can’t be shared.")
      : s.on_request && el("span", { class: "small" }, "“Available on request” leaves no copy that anyone can check, and such requests often go unanswered.")))));
  else out.push(el("p", {}, "The paper says nothing clear about sharing its code or data."));
  if (d.links.length) out.push(el("h4", {}, "Links"), el("ul", { class: "works" }, d.links.map((l) => {
    const [label, tone] = LINK_STATUS[l.status] || LINK_STATUS.unchecked;
    return el("li", {}, el("div", { class: "head" }, ext(l.url, l.url.replace(/^https?:\/\//, ""))),
      el("span", { class: "small" }, el("span", { class: "tag " + tone }, label), " ", l.kind, l.detail && `. ${l.detail}`), el("span", {}, pageChip(l.page)));
  })));
  else out.push(el("p", { class: "soft" }, "No links to code or data sites, such as GitHub, Zenodo, OSF or Hugging Face, were found in the text."));
  out.push(el("p", { class: "small soft" }, "Links are read from the paper’s text, not from its reference list. A repository that exists can still lack what the paper describes, so open it to see."));
  return out;
}

const person = (a, extra) => el("li", {},
  a.id ? el("button", { class: "text t", onclick: () => showAuthor(a.id) }, a.name) : el("span", { class: "t" }, a.name),
  el("span", { class: "small" }, a.institutions?.map((i) => i.name).join(", ") || a.on_paper || ""),
  a.works != null && el("span", { class: "small soft" }, [plural(a.works, "paper"), plural(a.cited_by || 0, "citation"), a.h_index != null && `h-index ${a.h_index}`].filter(Boolean).join(", ")),
  a.topics?.length > 0 && el("span", { class: "small soft" }, "Works on " + a.topics.slice(0, 3).join("; ")),
  extra);

function people(box) {
  const mine = el("div"), others = el("div");
  box.append(el("h2", {}, "Authors"), mine, el("h2", {}, "Researchers on the same topic"), others);
  load(mine, "people", "people", (d) => mine.append(...[warnings(d), el("ul", { class: "who" }, d.items.map((a) => person(a)))].filter(Boolean)));
  load(others, "researchers", "researchers", (d) => {
    const why = (l) => [l.citing && `cited this paper in ${plural(l.citing, "paper")}`, l.cited && `wrote ${l.cited} of its references`, l.similar && `wrote ${plural(l.similar, "related paper")}`].filter(Boolean).join("; ");
    others.append(...[warnings(d), d.items.length ? el("ul", { class: "who" }, d.items.map((a) => person(a, el("span", { class: "small" }, why(a.links).replace(/^./, (c) => c.toUpperCase()))))) : el("p", { class: "soft" }, "Not enough connected papers to tell.")].filter(Boolean));
  }, "Looking at who cites it, who it cites, and who writes similar papers…");
}

export async function showAuthor(id) {
  const from = S.tab, at = S.id, box = $("panel");
  S.tab = "author:" + id;
  for (const b of $("rail").children) b.setAttribute("aria-current", b.dataset.tab === "people");
  $("desk").classList.remove("reading");
  box.scrollTop = 0;
  let sort = "publication_date:desc", page = 1, items = [];
  const back = el("button", { class: "text", onclick: () => go(from.startsWith("author") ? "people" : from) }, "Back");
  fill(box, back, el("p", { class: "soft" }, "Loading profile…"));
  const get = async () => {
    try {
      const d = await api(`/authors/${id}?sort=${sort}&page=${page}`);
      if (S.tab !== "author:" + id || S.id !== at) return;
      items = items.concat(d.items);
      const a = d.author;
      const sel = el("select", { "aria-label": "Sort", onchange: () => { sort = sel.value; page = 1; items = []; get(); } },
        [["publication_date:desc", "Newest"], ["cited_by_count:desc", "Most cited"]].map(([v, t]) => el("option", { value: v, selected: v === sort }, t)));
      fill(box, back, el("h1", {}, a.name), el("p", {}, a.institutions.map((i) => i.name).join(", ")),
        el("p", { class: "soft" }, [plural(a.works, "paper"), plural(a.cited_by, "citation"), a.h_index != null && `h-index ${a.h_index}`].filter(Boolean).join(", ")),
        el("div", { class: "row" }, followButton("author", a.id, a.name, d.watch), safeUrl(a.orcid) && el("a", { href: a.orcid, target: "_blank", rel: "noopener noreferrer" }, "ORCID profile"),
          el("a", { href: "https://scholar.google.com/scholar?q=" + encodeURIComponent(`author:"${a.name}"`), target: "_blank", rel: "noopener noreferrer" }, "Search Google Scholar"),
          el("a", { href: "https://openalex.org/" + a.id, target: "_blank", rel: "noopener noreferrer" }, "OpenAlex profile")),
        a.topics.length > 0 && el("p", {}, "Works on " + a.topics.join("; ")),
        a.affiliations.length > 0 && el("section", { class: "sec" }, el("h3", {}, "Affiliations"), el("dl", { class: "facts small" }, a.affiliations.flatMap((x) => [el("dt", {}, x.from === x.to ? x.from : `${x.from}–${x.to}`), el("dd", {}, x.name)]))),
        bars(a.by_year, "Papers per year"),
        el("section", { class: "sec" }, el("div", { class: "row" }, el("h3", {}, "Published papers"), sel), list(items)),
        items.length < d.total && el("button", { class: "btn", onclick: () => { page++; get(); } }, ic("down", "Show more")),
        el("p", { class: "small soft" }, "Profiles are put together automatically by OpenAlex and can mix up people who share a name."));
    } catch (e) { if (S.tab === "author:" + id) fill(box, back, el("p", { class: "warn" }, e.message)); }
  };
  get();
}

function timeline(box) {
  const fig = el("div");
  box.append(el("h2", {}, "Timeline"), fig);
  if (S.paper.matched) drawLineage(fig);
  load(box, "timeline", "timeline", (d) => box.append(...[warnings(d),
    el("ol", { class: "ev" }, d.events.map((e) => el("li", { class: e.kind }, el("time", {}, e.date), e.label,
      e.work && el("div", {}, el("button", { class: "text", onclick: () => openPaper(openKey(e.work)) }, e.work.title))))),
    bars(d.by_year.map((y) => ({ ...y, part: y.year === d.this_year })), "Citations per year", "var(--future)")].filter(Boolean)));
}

function topicForm(q, view) {
  const i = el("input", { value: q || S.paper.topic_query, "aria-label": "Topic" });
  return el("form", { class: "row", onsubmit: (e) => {
    e.preventDefault();
    if (!i.value.trim()) return;
    S.paper.topic_query = i.value.trim();
    delete S.data.news; delete S.data.activity;
    go(view);
  } }, i, el("button", { class: "btn" }, ic("search", "Search topic")));
}
const topicPath = (k) => `${k}?q=${encodeURIComponent(S.paper.topic_query)}`;
const ext = (u, t) => safeUrl(u) ? el("a", { class: "t", href: u, target: "_blank", rel: "noopener noreferrer" }, t) : el("span", { class: "t" }, t);

function news(box) {
  box.append(el("h2", {}, "Related news"), topicForm("", "news"));
  load(box, "news", topicPath("news"), (d) => box.append(...[warnings(d),
    d.news.length ? el("ul", { class: "works" }, d.news.map((n) => el("li", {}, ext(n.url, n.title), el("span", { class: "small soft" }, [n.source, n.date].filter(Boolean).join(", ")))))
      : el("p", {}, "No news for this topic. Try fewer or broader words."),
    d.talk.length > 0 && el("section", {}, el("h3", { style: "margin-top:1.2rem" }, "Discussed on Hacker News"),
      el("ul", { class: "works" }, d.talk.map((n) => el("li", {}, ext(n.url, n.title), el("span", { class: "small soft" }, `${n.date}, ${plural(n.points || 0, "point")}, `, el("a", { href: n.discussion, target: "_blank", rel: "noopener noreferrer" }, plural(n.comments || 0, "comment"))))))),
  ].filter(Boolean)), "Looking for news…");
}

function activity(box) {
  box.append(el("h2", {}, "Current work on this topic"), topicForm("", "activity"),
    S.paper.topic_query && el("div", { class: "row" }, followButton("topic", S.paper.topic_query, S.paper.topic_query, null, "Follow this topic")) || "");
  load(box, "activity", topicPath("activity"), (d) => box.append(...[warnings(d),
    bars(d.by_year.filter((y) => y.year > new Date().getFullYear() - 16 && y.year <= new Date().getFullYear()).map((y) => ({ ...y, part: y.year === new Date().getFullYear() })), "Papers per year on this topic"),
    el("section", { class: "sec" }, el("h3", {}, "Recent papers"), d.papers.length ? list(d.papers) : el("p", { class: "soft" }, "None in the last 18 months.")),
    el("section", { class: "sec" }, el("h3", {}, "Code on GitHub"), d.repos.length ? el("ul", { class: "works" }, d.repos.map((r) => el("li", {}, ext(r.url, r.name), r.about && el("span", { class: "small" }, r.about),
      el("span", { class: "small soft" }, [plural(r.stars, "star"), r.language, r.pushed && "last updated " + r.pushed].filter(Boolean).join(", "))))) : el("p", { class: "soft" }, "No repositories match.")),
  ].filter(Boolean)), "Looking for recent papers and code…");
}

// ---- PDF ----
const reader = await createReader(pdfjs, $, { cite: citePop, text: sendText, select: offerHighlight, mark: openMark, page: (div, n) => pen.draw(div, n), paint: (g, n, w, h) => pen.paint(g, n, w, h), place: tabs.setPlace, section: sectionIs,
  figures: async () => (S.paper.text_chars < 500 ? [] : (await fetchOnce(S.id, "figures", "figures")).items) });
const pen = createPen($, reader);
wireSections(reader);
wirePaper();

async function sendText(pages) {
  // The built-in extractor found nothing; use the text the browser can see.
  const id = S.id;
  if (pages.join("").trim().length < 500) return;
  const r = await api(`/papers/${id}/text`, { pages });
  if (S.id === id) { S.paper = r.paper; S.data = {}; go(S.tab.startsWith("author") ? "overview" : S.tab); }
}

async function loadPdf() {
  hidePop();
  const p = S.paper, no = $("noPdf");
  no.hidden = p.has_pdf;
  if (!p.has_pdf) {
    reader.close();
    return fill(no, el("h2", {}, "No PDF yet"), el("p", {}, S.notes[0] || "Citations, people and news work without it. Reading, chat and method need the file."),
      el("div", { class: "row" }, pdfButton("Add the PDF", "solid"),
        el("button", { class: "btn", onclick: async () => { say("Looking for a free copy…"); try { await reload(api(`/papers/${p.id}/fetch-pdf`, {})); say(""); } catch (e) { say(e.message, true); } } }, "Try to download it"),
        safeUrl(p.work.landing) && el("a", { href: p.work.landing, target: "_blank", rel: "noopener noreferrer" }, "Publisher’s page")));
  }
  const words = S.scan.read.length ? await api(`/papers/${p.id}/ocr`).catch(() => ({})) : {};
  if (S.paper !== p) return;
  try { await reader.open(`/api/papers/${p.id}/pdf?t=${p.text_chars}`, p.text_chars < 500, { max: p.printed_refs, round: p.cite_style === "(" }, words, p.id, S.jumpTo?.id === p.id ? null : tabs.place(p.id)?.page ? tabs.place(p.id) : null); } catch (e) { say("The PDF could not be displayed: " + e.message, true); }
  const j = S.jumpTo;
  if (j?.id === p.id) { S.jumpTo = null; toPage(j.page, j.quote); }
}

// ---- reference pop-up ----
export function hidePop() { $("pop").hidden = true; }
export const markPages = (notes) => reader.setMarks(notes);
export const drawn = () => pen.drawn();
/** Save a copy of the PDF that shows the highlights, notes and drawings in any reader. */
export async function savePdf() {
  const { bytes, lost } = await reader.annotated(pen.lines(), pen.inks);
  download(new Blob([bytes], { type: "application/pdf" }), fileName(S.paper.work.title || "paper", 80) + "-with-notes.pdf");
  return lost;
}
export const picture = () => reader.picture();
export const pageNow = () => reader.pageNow();
export const itemsOf = (page) => reader.items(page);
/** A small panel next to a point on the screen. */
export function popAt(x, y, label, cls, ...kids) {
  const pop = $("pop");
  pop.className = cls;
  pop.setAttribute("aria-label", label);
  fill(pop, ...kids);
  placePop(x, y);
}
function placePop(x, y) {
  const pop = $("pop");
  pop.hidden = false;
  pop.style.left = Math.max(8, Math.min(x, innerWidth - pop.offsetWidth - 8)) + "px";
  pop.style.top = (y + pop.offsetHeight + 16 > innerHeight ? Math.max(8, y - pop.offsetHeight - 14) : y + 14) + "px";
}
/** `find` is a reference number, or a function that picks one from the list. Resolves false when there is no match. */
async function citePop(find, x, y, jump) {
  const pop = $("pop"), id = S.id;
  const place = () => { pop.className = ""; pop.setAttribute("aria-label", "Reference"); placePop(x, y); };
  if (typeof find === "number") { fill(pop, el("span", { class: "soft" }, "Loading reference…")); place(); }
  let d;
  try { d = await fetchOnce(id, "references", "references"); } catch (e) { fill(pop, e.message); place(); return true; }
  if (S.id !== id) return true;
  const all = [...d.items.map((w) => ({ w, no: w.ref_no })), ...d.unmatched.map((r) => ({ r, no: r.no }))];
  const hit = typeof find === "number" ? all.find((a) => a.no === find) : find(all);
  if (!hit && typeof find !== "number") return false;
  if (!hit) { fill(pop, `Reference [${find}] was not found in the list.`); place(); return true; }
  const { w, r } = hit;
  const close = (f) => () => { hidePop(); f(); };
  fill(pop, el("strong", {}, w ? w.title : r.text), w && el("span", { class: "small soft" }, [names(w.authors), w.venue, year(w), w.cited_by != null && plural(w.cited_by, "citation")].filter(Boolean).join(", ")),
    el("div", { class: "row" }, el("button", { class: "solid", onclick: close(() => openPaper(w ? openKey(w) : refTitle(r.text))) }, w ? "Open paper" : "Search for it"),
      el("button", { class: "btn", onclick: close(() => { if (jump) return jump(); showPanel(); go("references", hit.no); }) }, jump ? "Go to entry" : "Show in list"),
      safeUrl(w?.landing) && el("a", { href: w.landing, target: "_blank", rel: "noopener noreferrer" }, "Website")));
  place();
  pop.querySelector("button").focus({ preventScroll: true });
  return true;
}

// ---- wiring ----
$("home").onclick = () => { location.hash ? (location.hash = "") : library(); };
$("open").onsubmit = (e) => { e.preventDefault(); const v = $("q").value.trim(); v ? openPaper(v) : say("Type a DOI, arXiv ID, link or title first", true); };
$("file").onchange = (e) => { uploadPdf(e.target.files[0]); e.target.value = ""; };
$("upLabel").onkeydown = (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); $("file").click(); } };
$("settings").onclick = () => openSettings($("dlg"), () => { flash("Settings saved"); if (S.id) { S.data = {}; go(S.tab.startsWith("author") ? "people" : S.tab); } else library(); });
addEventListener("popstate", route);
$("focus").onclick = () => readingMode(!document.body.classList.contains("focus"));
addEventListener("keydown", (e) => {
  if (e.key === "F11" && !$("desk").hidden && !$("dlg").open) { e.preventDefault(); if (!e.repeat) $("focus").click(); }
  if (e.key !== "Escape" || $("dlg").open) return;
  // One thing at a time: the pop-up first, then the search words, then reading mode.
  if (!$("pop").hidden) hidePop();
  else if (!(e.target === $("find") && $("find").value)) SIDE ? parent.papercow.key(e) : readingMode(false);
});
if (SIDE) addEventListener("keydown", (e) => { if (e.key === "F11" || tabs.isShortcut(e)) { e.preventDefault(); e.stopImmediatePropagation(); parent.papercow.key(e); } }, true);
$("unpeek").onclick = () => document.body.classList.remove("peek");

// ---- the same paper may be open twice: side by side, or in another browser tab ----
const others = new BroadcastChannel("papercow");
export const tell = (id, what) => others.postMessage({ id, what });
others.onmessage = ({ data }) => { if (data.id === S.id) data.what === "ink" ? pen.load() : notesChanged(); };
/** What the two sides ask of each other. */
window.papercow = {
  open: openPaper, upload: uploadPdf, flush: reader.flush, beside: (p) => tabs.seen(p, true),
  key: (e) => { window.focus(); dispatchEvent(new KeyboardEvent("keydown", { key: e.key, code: e.code, ctrlKey: e.ctrlKey, metaKey: e.metaKey, shiftKey: e.shiftKey, altKey: e.altKey, cancelable: true })); },
};
// In a browser, Escape leaves full screen without telling the page which key it was.
addEventListener("fullscreenchange", () => { if (!document.fullscreenElement) readingMode(false); });
$("print").onclick = () => printDialog(reader, pen.drawn());
// The browser would print the window; what is wanted is the paper.
addEventListener("keydown", (e) => {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey || e.key.toLowerCase() !== "p" || $("desk").hidden || !reader.count()) return;
  e.preventDefault();
  printDialog(reader, pen.drawn());
});
addEventListener("pointerdown", (e) => { if (!$("pop").contains(e.target)) hidePop(); });
let depth = 0;
const hasFile = (e) => e.dataTransfer?.types.includes("Files");
addEventListener("dragenter", (e) => { if (hasFile(e)) { depth++; $("drop").hidden = false; } });
addEventListener("dragleave", (e) => { if (hasFile(e) && --depth <= 0) { depth = 0; $("drop").hidden = true; } });
addEventListener("dragover", (e) => { if (hasFile(e)) e.preventDefault(); });
addEventListener("drop", (e) => { if (hasFile(e)) { e.preventDefault(); depth = 0; $("drop").hidden = true; uploadPdf(e.dataTransfer.files[0]); } });

const setWidth = (px) => { const w = Math.max(300, Math.min(px, innerWidth - 480)); $("desk").style.setProperty("--pw", w + "px"); try { localStorage.pw = w; } catch { /* private mode */ } };
try { if (localStorage.pw) setWidth(+localStorage.pw); } catch { /* private mode */ }
$("grip").onpointerdown = (e) => { $("grip").setPointerCapture(e.pointerId); $("grip").onpointermove = (m) => setWidth(m.clientX - $("panel").getBoundingClientRect().left); };
$("grip").onpointerup = $("grip").onpointercancel = () => { $("grip").onpointermove = null; };
$("grip").onkeydown = (e) => { const d = { ArrowLeft: -30, ArrowRight: 30 }[e.key]; if (d) setWidth($("panel").offsetWidth + d); };

rail();
tabs.wire();
route();
