import * as pdfjs from "./vendor/pdfjs/pdf.min.mjs";
import { el, fill, svg, api, work, openKey, year, tip, norm, plural, pageChip, safeUrl } from "./ui.js";
import { createReader } from "./reader.js";
import { lineage, bars } from "./charts.js";
import { renderChat, events } from "./chat.js";
import { openSettings } from "./settings.js";

const $ = (id) => document.getElementById(id);
export const S = { id: 0, paper: null, bibtex: "", notes: [], tab: "overview", data: {} };

const TABS = [
  ["paper", "Paper"], ["overview", "Overview"], ["chat", "Chat"], ["method", "Method"], ["score", "Score"],
  ["references", "References"], ["citations", "Cited by"], ["similar", "Similar"], ["people", "People"],
  ["timeline", "Timeline"], ["news", "News"], ["activity", "Current work"],
];

// ---- status line ----
let statusTimer;
export function say(text, bad = false) {
  clearTimeout(statusTimer);
  const s = $("status");
  s.className = bad ? "bad" : "";
  if (!text) return fill(s);
  fill(s, text, bad && el("button", { class: "btn", onclick: () => say("") }, "Dismiss"));
}
const flash = (t) => { say(t); statusTimer = setTimeout(() => say(""), 3500); };

// ---- opening papers ----
let opening = 0;
async function run(label, job) {
  const me = ++opening;
  say(label);
  try {
    const r = await job();
    if (me !== opening) return;
    say("");
    if (r.choices) return choose(r.choices, (w) => openPaper(openKey(w)));
    show(r);
  } catch (e) { if (me === opening) say(e.message, true); }
}
export const openPaper = (input) => run("Looking up the paper and fetching its PDF…", () => api("/open", { input }));

function uploadPdf(file) {
  if (!file) return;
  const f = new FormData();
  f.append("file", file);
  run(`Reading ${file.name}…`, () => api("/upload", f));
}

function choose(list, then) {
  const d = $("dlg");
  fill(d, el("h2", {}, "Which paper did you mean?"),
    el("ul", { class: "works" }, list.map((w) => work(w, { open: () => { d.close(); then(w); } }))),
    el("div", { class: "end" }, el("button", { class: "btn", onclick: () => d.close() }, "Cancel")));
  d.showModal();
}

function show(r) {
  const same = S.id === r.paper.id;
  Object.assign(S, { id: r.paper.id, paper: r.paper, bibtex: r.bibtex, notes: r.notes || [], data: {} });
  if (!same) S.tab = "overview";
  $("library").hidden = true;
  $("desk").hidden = false;
  document.title = r.paper.work.title + " | PaperDesk";
  const want = "#paper=" + S.id;
  if (location.hash !== want) history.pushState(null, "", want);
  $("q").value = "";
  loadPdf();
  go(S.tab);
}
const reload = async (r) => show(await r);

async function route() {
  const [k, v] = location.hash.slice(1).split("=");
  if (k === "open" && v) { history.replaceState(null, "", "#"); await library(); return openPaper(decodeURIComponent(v)); }
  if (k === "paper" && v) return run("Opening…", () => api("/papers/" + encodeURIComponent(v)));
  library();
}

// ---- library ----
async function library() {
  reader.close();
  hidePop();
  S.id = 0;
  document.title = "PaperDesk";
  $("desk").hidden = true;
  const box = $("library");
  box.hidden = false;
  if (location.hash) history.pushState(null, "", "#");
  let papers;
  try { papers = (await api("/library")).papers; } catch (e) { return say(e.message, true); }
  if (!papers.length) {
    return fill(box, el("h1", {}, "Open your first paper"),
      el("p", { class: "sub" }, "Paste a DOI, arXiv ID, link or title above, or drop a PDF anywhere on this page."), zoteroBar(),
      el("div", { class: "start" }, el("span", { class: "soft" }, "Or try one of these:"),
        [["10.1109/tse.2025.3641486", "C2SaferRust (DOI)"], ["1706.03762", "Attention Is All You Need (arXiv)"]]
          .map(([k, t]) => el("button", { class: "text", onclick: () => openPaper(k) }, t))));
  }
  fill(box, el("h1", {}, "Your library"), el("p", { class: "sub soft" }, `${plural(papers.length, "paper")}, newest first`), zoteroBar(),
    el("ul", { class: "shelf" }, papers.map((p) => el("li", {},
      el("span", { class: "yr" }, p.work.year || "n.d."),
      el("div", {}, el("a", { class: "t", href: "#paper=" + p.id }, p.work.title || "Untitled"),
        el("div", { class: "small soft" }, [names(p.work.authors), p.work.venue, !p.has_pdf && "no PDF yet", !p.matched && "not matched to a record"].filter(Boolean).join(", "))),
      el("button", { class: "btn", "aria-label": "Remove " + p.work.title, onclick: () => confirmRemove(p) }, "Remove")))));
}
const names = (a) => a.length > 3 ? `${a[0].name} and ${a.length - 1} others` : a.map((x) => x.name).join(", ");

// ---- Zotero ----
function zoteroBar() {
  const bar = el("p", { class: "zbar small soft" });
  api("/settings").then(({ zotero: z }) => {
    const pick = el("button", { class: "text", onclick: pickCollection }, z.collection ? "Change" : "Link a Zotero collection");
    if (!z.mode) return fill(bar, el("button", { class: "text", onclick: () => $("settings").click() }, "Connect Zotero"), " to bring in the papers of one of your collections.");
    if (!z.collection) return fill(bar, pick);
    fill(bar, "Linked to the Zotero collection ", el("strong", {}, z.collection_name), z.group_name && [" in ", el("strong", {}, z.group_name)], ". ",
      el("button", { class: "text", onclick: zoteroSync }, "Sync now"), " · ", pick);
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
    el("p", { class: "small soft" }, "Its papers come into your library now, and new ones each time you press Sync now. Nothing is changed in Zotero."),
    el("label", { class: "f" }, "Library", lib, groups === null && el("span", { class: "small soft" }, "Your groups could not be listed. You can still type a group’s ID.")),
    gidRow, note, list,
    el("div", { class: "end" }, el("button", { class: "btn", onclick: () => d.close() }, "Cancel")));
  d.showModal();
  show();
}

let syncing = false;
async function zoteroSync() {
  if (syncing) return;
  syncing = true;
  say("Reading the Zotero collection…");
  let done = null;
  try {
    const r = await fetch("/api/zotero/sync", { method: "POST", headers: { "x-paperdesk": "1" } });
    if (!r.headers.get("content-type")?.startsWith("text/event-stream")) throw new Error((await r.json().catch(() => ({}))).error || `Something went wrong (${r.status})`);
    for await (const [k, v] of events(r.body)) {
      if (k === "item") say(`Bringing in ${v.n} of ${v.total} from Zotero: ${v.title}`);
      if (k === "done") done = v;
    }
    if (!done) throw new Error("The connection dropped during the sync. Press Sync now to carry on.");
  } catch (e) { syncing = false; return say(e.message, true); }
  syncing = false;
  if (!S.id) await library();
  const out = [done.added ? `Added ${plural(done.added, "paper")} from Zotero.` : "No new papers from Zotero."];
  const miss = done.missing;
  if (miss.length) out.push(`${plural(miss.length, "item")} could not be found: ${miss.slice(0, 3).map((m) => `“${m.title}” (${m.why})`).join("; ")}${miss.length > 3 ? `; and ${miss.length - 3} more` : ""}. Open them by DOI or upload their PDFs.`);
  if (done.problem) out.push(`Stopped early: ${done.problem}`);
  miss.length || done.problem ? say(out.join(" "), true) : flash(out.join(" "));
}

function confirmRemove(p) {
  const d = $("dlg");
  fill(d, el("h2", {}, "Remove this paper?"),
    el("p", {}, `“${p.work.title}”, its saved PDF, and its chat will be deleted from this computer.`),
    el("form", { method: "dialog", onsubmit: async (e) => {
      e.preventDefault();
      try { await api("/papers/" + p.id, null, "DELETE"); d.close(); library(); } catch (x) { d.close(); say(x.message, true); }
    } }, el("div", { class: "end" }, el("button", { type: "button", class: "btn", onclick: () => d.close() }, "Keep it"), el("button", { class: "solid" }, "Remove"))));
  d.showModal();
}

// ---- tabs ----
function rail() {
  fill($("rail"), TABS.map(([k, t]) => el("button", { class: k === "paper" ? "paperTab" : "", "data-tab": k, onclick: () => go(k) }, t)));
}

export function go(tab, then) {
  $("desk").classList.toggle("reading", tab === "paper");
  for (const b of $("rail").children) b.setAttribute("aria-current", b.dataset.tab === tab);
  if (tab === "paper") return;
  S.tab = tab;
  const box = $("panel");
  box.scrollTop = 0;
  fill(box);
  VIEWS[tab](box, then);
}
export function toPage(page, quote) {
  if (matchMedia("(max-width:900px)").matches) go("paper");
  reader.jump(page, quote);
}

/** Load a panel's data once, then draw it. Ignores answers that arrive after the user moved on. */
async function load(box, key, path, draw, label = "Loading…") {
  const id = S.id, tab = S.tab;
  const here = () => S.id === id && S.tab === tab;
  if (S.data[key]) return draw(S.data[key]);
  const wait = el("p", { class: "soft", role: "status" }, label);
  box.append(wait);
  try {
    const d = await fetchOnce(id, key, path);
    if (here()) { wait.remove(); draw(d); }
  } catch (e) {
    if (here()) wait.replaceWith(el("div", { class: "warn" }, el("p", {}, e.message), el("button", { class: "text", onclick: () => go(tab) }, "Try again")));
  }
}
const flight = {};
function fetchOnce(id, key, path) {
  const store = S.data, k = id + "/" + key + path;
  if (store[key]) return Promise.resolve(store[key]);
  return flight[k] ||= api(`/papers/${id}/${path}`).then((d) => (store[key] = d)).finally(() => delete flight[k]);
}
const warnings = (d) => (d.warnings || []).length ? el("div", { class: "warn small" }, d.warnings.map((w) => el("p", {}, w))) : null;
const list = (items, opt) => el("ul", { class: "works" }, items.map((w) => work(w, { open: () => openPaper(openKey(w)), author: showAuthor, ...opt })));

const VIEWS = { overview, chat: (b) => renderChat(b), method, score, references, citations, similar, people, timeline, news, activity };

function overview(box) {
  const p = S.paper, w = p.work;
  const link = (u, t) => safeUrl(u) && el("a", { href: u, target: "_blank", rel: "noopener noreferrer" }, t);
  box.append(...[
    w.retracted && el("p", { class: "alarm" }, "This paper has been retracted."),
    el("h1", {}, w.title || "Untitled"),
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
      el("button", { class: "btn", onclick: async () => { try { await navigator.clipboard.writeText(S.bibtex); flash("BibTeX copied"); } catch { showText("BibTeX", S.bibtex); } } }, "Copy BibTeX"),
      link(w.landing, "Publisher’s page"),
      p.matched && el("button", { class: "text", onclick: matchDialog }, "Wrong paper?")),
  ].filter(Boolean));
}

function showText(title, text) {
  const d = $("dlg");
  fill(d, el("h2", {}, title), el("pre", { style: "white-space:pre-wrap" }, text), el("div", { class: "end" }, el("button", { class: "btn", onclick: () => d.close() }, "Close")));
  d.showModal();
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

const LABEL = {
  research_questions: "Research questions", methodology: "Methodology", datasets: "Data and benchmarks", test_setup: "How it was tested",
  validation: "How results were validated", results: "Main results", limitations: "Limitations", future_work: "Future work", contributions: "Contributions",
};
function method(box) {
  box.append(el("h2", {}, "How the study was done"));
  if (S.paper.text_chars < 500) return box.append(el("p", { class: "warn" }, S.paper.has_pdf ? "This PDF has no readable text (it may be a scan), so its method can’t be read." : "Add the PDF to see the method."));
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
        if (S.id === id && S.tab === "score") draw(n, false);
      } catch (e) { say(e.message, true); }
    };
    box.append(el("div", { class: "row" }, edit
      ? [el("button", { class: "solid", onclick: () => save(Object.fromEntries(Object.entries(inputs).map(([k, i]) => [k, +i.value || 0]))) }, "Save weights"),
        el("button", { class: "btn", onclick: () => save({}) }, "Use defaults"), el("button", { class: "btn", onclick: () => draw(d, false) }, "Cancel")]
      : el("button", { class: "btn", onclick: () => draw(d, true) }, "Change weights")));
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
          el("div", { class: "row small" }, pageChip(r.page), el("button", { class: "text", onclick: () => openPaper(refTitle(r.text)) }, "Search for it")))))));
    };
    q.oninput = draw;
    fill(box, el("h2", {}, "Papers it cites"), el("p", { class: "soft" }, plural(d.items.length + d.unmatched.length, "reference")), warnings(d), el("div", {}, q), out);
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
  const more = el("button", { class: "btn", onclick: () => { page++; next(); } }, "Show more");
  const out = el("div"), info = el("p", { class: "soft" });
  const sel = el("select", { "aria-label": "Sort", onchange: () => { sort = sel.value; page = 1; items = []; fill(out); next(); } }, Object.entries(sorts).map(([v, t]) => el("option", { value: v }, t)));
  box.append(el("h2", {}, "Papers that cite it"), el("div", { class: "row" }, info, sel), out, more);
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

function similar(box) {
  box.append(el("h2", {}, "Closely related papers"));
  load(box, "similar", "similar", (d) => box.append(...[warnings(d), d.items.length
    ? el("p", { class: "small soft" }, "Ranked by shared references and by what Semantic Scholar and OpenAlex suggest.") : el("p", {}, "No close relatives found."), list(d.items)].filter(Boolean)), "Comparing reference lists…");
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
        el("div", { class: "row" }, safeUrl(a.orcid) && el("a", { href: a.orcid, target: "_blank", rel: "noopener noreferrer" }, "ORCID profile"),
          el("a", { href: "https://scholar.google.com/scholar?q=" + encodeURIComponent(`author:"${a.name}"`), target: "_blank", rel: "noopener noreferrer" }, "Search Google Scholar"),
          el("a", { href: "https://openalex.org/" + a.id, target: "_blank", rel: "noopener noreferrer" }, "OpenAlex profile")),
        a.topics.length > 0 && el("p", {}, "Works on " + a.topics.join("; ")),
        a.affiliations.length > 0 && el("section", { class: "sec" }, el("h3", {}, "Affiliations"), el("dl", { class: "facts small" }, a.affiliations.flatMap((x) => [el("dt", {}, x.from === x.to ? x.from : `${x.from}–${x.to}`), el("dd", {}, x.name)]))),
        bars(a.by_year, "Papers per year"),
        el("section", { class: "sec" }, el("div", { class: "row" }, el("h3", {}, "Published papers"), sel), list(items)),
        items.length < d.total && el("button", { class: "btn", onclick: () => { page++; get(); } }, "Show more"),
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
  } }, i, el("button", { class: "btn" }, "Search topic"));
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
  box.append(el("h2", {}, "Current work on this topic"), topicForm("", "activity"));
  load(box, "activity", topicPath("activity"), (d) => box.append(...[warnings(d),
    bars(d.by_year.filter((y) => y.year > new Date().getFullYear() - 16 && y.year <= new Date().getFullYear()).map((y) => ({ ...y, part: y.year === new Date().getFullYear() })), "Papers per year on this topic"),
    el("section", { class: "sec" }, el("h3", {}, "Recent papers"), d.papers.length ? list(d.papers) : el("p", { class: "soft" }, "None in the last 18 months.")),
    el("section", { class: "sec" }, el("h3", {}, "Code on GitHub"), d.repos.length ? el("ul", { class: "works" }, d.repos.map((r) => el("li", {}, ext(r.url, r.name), r.about && el("span", { class: "small" }, r.about),
      el("span", { class: "small soft" }, [plural(r.stars, "star"), r.language, r.pushed && "last updated " + r.pushed].filter(Boolean).join(", "))))) : el("p", { class: "soft" }, "No repositories match.")),
  ].filter(Boolean)), "Looking for recent papers and code…");
}

// ---- PDF ----
const reader = await createReader(pdfjs, $, { cite: citePop, text: sendText });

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
    const pick = el("input", { type: "file", accept: "application/pdf,.pdf", hidden: true, onchange: async () => {
      if (!pick.files[0]) return;
      const f = new FormData();
      f.append("file", pick.files[0]);
      try { say("Reading the PDF…"); await reload(api(`/papers/${p.id}/pdf`, f)); say(""); } catch (e) { say(e.message, true); }
    } });
    return fill(no, el("h2", {}, "No PDF yet"), el("p", {}, S.notes[0] || "Citations, people and news work without it. Reading, chat and method need the file."),
      el("div", { class: "row" }, el("button", { class: "solid", onclick: () => pick.click() }, "Add the PDF"), pick,
        el("button", { class: "btn", onclick: async () => { say("Looking for a free copy…"); try { await reload(api(`/papers/${p.id}/fetch-pdf`, {})); say(""); } catch (e) { say(e.message, true); } } }, "Try to download it"),
        safeUrl(p.work.landing) && el("a", { href: p.work.landing, target: "_blank", rel: "noopener noreferrer" }, "Publisher’s page")));
  }
  try { await reader.open(`/api/papers/${p.id}/pdf?t=${p.text_chars}`, p.text_chars < 500, { max: p.printed_refs, round: p.cite_style === "(" }); } catch (e) { say("The PDF could not be displayed: " + e.message, true); }
}

// ---- reference pop-up ----
function hidePop() { $("pop").hidden = true; }
/** `find` is a reference number, or a function that picks one from the list. Resolves false when there is no match. */
async function citePop(find, x, y, jump) {
  const pop = $("pop"), id = S.id;
  const place = () => {
    pop.hidden = false;
    pop.style.left = Math.max(8, Math.min(x, innerWidth - pop.offsetWidth - 8)) + "px";
    pop.style.top = (y + pop.offsetHeight + 16 > innerHeight ? Math.max(8, y - pop.offsetHeight - 14) : y + 14) + "px";
  };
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
      el("button", { class: "btn", onclick: close(() => jump ? jump() : go("references", hit.no)) }, jump ? "Go to entry" : "Show in list"),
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
addEventListener("keydown", (e) => { if (e.key === "Escape") hidePop(); });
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
$("grip").onpointerup = () => { $("grip").onpointermove = null; };
$("grip").onkeydown = (e) => { const d = { ArrowLeft: -30, ArrowRight: 30 }[e.key]; if (d) setWidth($("panel").offsetWidth + d); };

rail();
route();
