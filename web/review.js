// Systematic reviews: import records, screen them, and draw the PRISMA flow diagram.
import { say, openPaper } from "./app.js";
import { api, el, fill, plural, openKey, safeUrl } from "./ui.js";
import { citeDialog } from "./cite.js";

const VIEWS = [["screen", "Title and abstract"], ["full", "Full text"], ["included", "Included"], ["excluded", "Excluded"], ["duplicates", "Duplicates"], ["flow", "Flow diagram"]];
const KINDS = { database: "A database, such as PubMed or Scopus", register: "A study register, such as ClinicalTrials.gov", other: "Another way, such as citation searching or experts" };
const link = (hash, t) => el("button", { class: "text", onclick: () => { location.hash = hash; } }, t);
const dlg = () => document.getElementById("dlg");
const byline = (w) => [w.authors.length > 4 ? `${w.authors[0].name} and ${w.authors.length - 1} others` : w.authors.map((a) => a.name).join(", "), w.venue, w.year].filter(Boolean).join(", ");
const cancel = () => el("button", { type: "button", class: "btn", onclick: () => dlg().close() }, "Cancel");

function headingForm(title, r, save) {
  const d = dlg(), t = el("input", { value: r.title, required: true }), q = el("textarea", { rows: 3, value: r.question }), err = el("p", { class: "nof", role: "alert" });
  fill(d, el("h2", {}, title), el("form", { onsubmit: async (e) => { e.preventDefault(); try { await save({ title: t.value, question: q.value }); d.close(); } catch (x) { err.textContent = x.message; } } },
    el("label", { class: "f" }, "Title", t), el("label", { class: "f" }, "Question, and what makes a study fit", q, el("span", { class: "small soft" }, "Shown while you screen, so decisions stay consistent.")), err,
    el("div", { class: "end" }, cancel(), el("button", { class: "solid" }, "Save"))));
  d.showModal();
}

export async function reviewsView(box) {
  const top = [link("", "Back to your library"), el("h1", {}, "Systematic reviews")];
  fill(box, top, el("p", { class: "soft", role: "status" }, "Loading…"));
  let d;
  try { d = await api("/reviews"); } catch (e) { return fill(box, top, el("p", { class: "warn" }, e.message)); }
  fill(box, top, el("p", { class: "soft" }, "Bring in the results of your searches, include or exclude each record with a reason, and get the numbers for a PRISMA flow diagram."),
    el("button", { class: "solid", onclick: () => headingForm("New review", { title: "", question: "" }, async (h) => { const r = await api("/reviews", h); location.hash = "#review=" + r.id; }) }, "New review"),
    d.reviews.length > 0 && el("ul", { class: "works" }, d.reviews.map((r) => el("li", {}, el("a", { class: "t", href: "#review=" + r.id }, r.title), el("span", { class: "small soft" }, plural(r.records, "record"))))));
}

let keys = null; // the screening shortcuts, while a record is shown
addEventListener("keydown", (e) => {
  if (!keys || !keys.card.isConnected || e.ctrlKey || e.metaKey || e.altKey || e.repeat || dlg().open || /^(input|textarea|select)$/i.test(e.target.tagName)) return;
  const f = keys[e.key.toLowerCase()];
  if (f) { e.preventDefault(); f(); }
});

export async function reviewView(box, arg) {
  const [id, want] = arg.split(",");
  const hash = location.hash;
  const here = () => location.hash === hash;
  const base = "/reviews/" + id;
  fill(box, link("#reviews", "All reviews"), el("p", { class: "soft", role: "status" }, "Loading…"));
  let r;
  try { r = await api(base); } catch (e) { return fill(box, link("#reviews", "All reviews"), el("p", { class: "warn" }, e.message)); }
  if (!here()) return;
  const empty = !r.main.identified && !r.other.identified;
  const view = VIEWS.some((v) => v[0] === want) ? want : "screen";
  const nav = el("nav", { class: "views", "aria-label": "Stages of the review" }), body = el("div", { class: "stage-body" });
  const drawNav = () => fill(nav, VIEWS.map(([k, t]) => el("a", { href: `#review=${id},${k}`, "aria-current": k === view ? "page" : null }, k in r.views ? `${t} (${r.views[k].toLocaleString()})` : t)));
  const again = () => reviewView(box, arg);
  const decide = async (item, d) => { r = await api(`${base}/items/${item}`, d); if (here()) drawNav(); };
  fill(box, link("#reviews", "All reviews"), el("h1", {}, r.title), r.question && el("p", { class: "question" }, r.question),
    el("div", { class: "row" },
      el("button", { class: empty ? "solid" : "btn", onclick: importDialog }, "Import search results"), el("button", { class: "btn", onclick: libraryDialog }, "Add from your library"),
      !empty && el("a", { class: "btn", href: `/api${base}/decisions.csv`, download: "" }, "Save decisions (CSV)"),
      r.views.included > 0 && el("button", { class: "btn", onclick: () => citeDialog("Cite the included studies", "review=" + id) }, "Cite included studies"),
      el("button", { class: "text", onclick: () => headingForm("Edit review", r, async (h) => { await api(base, h); again(); }) }, "Edit"), el("button", { class: "text", onclick: removeDialog }, "Delete")),
    !empty && nav, body);
  if (empty) return fill(body, el("p", {}, "Start by exporting your search results from each database as RIS, PubMed or BibTeX, then import the files here one database at a time. Repeats between them are spotted for you."));
  drawNav();
  ({ screen, full, flow }[view] || decided)();

  // ---- first stage: one record at a time ----
  async function screen() {
    let queue = [], skipped = 0;
    const done = [];
    const act = async (job) => { if (body.dataset.busy) return; body.dataset.busy = 1; try { await job(); } catch (e) { say(e.message, true); } delete body.dataset.busy; };
    const next = async () => {
      if (!queue.length) queue = (await api(`${base}/items?view=screen&offset=${skipped}`)).items;
      if (here()) show();
    };
    const answer = (decision) => act(async () => { const it = queue[0]; await decide(it.id, { stage: "screen", decision }); queue.shift(); done.push(it); await next(); });
    const same = () => act(async () => { const it = queue[0]; await decide(it.id, { stage: "duplicate", decision: "duplicate" }); queue.shift(); done.push({ ...it, dup: true }); await next(); });
    const skip = () => act(async () => { queue.shift(); skipped++; await next(); });
    const undo = () => act(async () => { const it = done.pop(); if (!it) return; await decide(it.id, it.dup ? { stage: "duplicate" } : { stage: "screen" }); queue.unshift(it); show(); });
    function show() {
      const it = queue[0], back = done.length > 0 && el("button", { class: "text", onclick: undo }, "Undo last (U)");
      if (!it) {
        keys = null;
        const card = el("div", {}, el("p", {}, skipped ? `Only the ${plural(skipped, "record")} you skipped ${skipped === 1 ? "is" : "are"} left.` : "Every record has been screened."),
          el("div", { class: "row" }, skipped > 0 && el("button", { class: "solid", onclick: () => { skipped = 0; act(next); } }, "Go through them"),
            r.views.full > 0 && el("button", { class: "solid", onclick: () => { location.hash = `#review=${id},full`; } }, "Go on to full text"), back));
        keys = { card, u: undo };
        return fill(body, card);
      }
      const w = it.work;
      const card = el("article", { class: "card" }, el("h2", {}, w.title), el("p", { class: "small soft" }, byline(w)), el("p", { class: "small soft" }, `From ${it.source}`),
        el("p", { class: "lead" }, w.abstract || "No abstract in the imported record."), safeUrl(w.landing) && el("p", { class: "small" }, el("a", { href: w.landing, target: "_blank", rel: "noopener noreferrer" }, "Open the record’s page")));
      keys = { card, i: () => answer("include"), e: () => answer("exclude"), s: skip, d: same, u: undo };
      fill(body, el("p", { class: "small soft", role: "status" }, `${plural(r.views.screen, "record")} to go. Could this study fit? When in doubt, include it and decide on the full text.`), card,
        el("div", { class: "row decide" }, el("button", { class: "solid", onclick: keys.i }, "Include (I)"), el("button", { class: "solid", onclick: keys.e }, "Exclude (E)"), el("button", { class: "btn", onclick: skip }, "Skip (S)"),
          el("button", { class: "btn", onclick: same }, "Duplicate (D)"), back));
    }
    act(next);
  }

  // ---- lists ----
  async function pages(row, none) {
    keys = null;
    const ul = el("ul", { class: "works" }), more = el("button", { class: "btn", hidden: true }, "Show more");
    fill(body, ul, more);
    // Rows leave the list as they are decided, so the next page starts after the ones still here.
    const load = async () => {
      more.disabled = true;
      try {
        const { items } = await api(`${base}/items?view=${view}&offset=${ul.children.length}`);
        ul.append(...items.map((it) => { const li = el("li"); row(li, it); return li; }));
        if (!ul.children.length) ul.replaceWith(el("p", { class: "soft" }, none));
        more.hidden = items.length < 50;
      } catch (e) { say(e.message, true); }
      more.disabled = false;
    };
    more.onclick = load;
    await load();
  }
  const about = (it) => [el("strong", {}, it.work.title), el("span", { class: "small soft" }, [byline(it.work), `from ${it.source}`].filter(Boolean).join(", "))];
  const settle = async (li, it, d) => { try { await decide(it.id, d); li.remove(); if (!body.querySelector("li")) again(); } catch (e) { say(e.message, true); } };

  function full() {
    const known = [...new Set([...r.reasons, "Wrong population", "Wrong topic or intervention", "Wrong comparison", "Wrong outcome", "Wrong study design", "Not original research", "Results reported elsewhere"])];
    pages((li, it) => {
      const reason = el("input", { list: "reasons", placeholder: "Reason for excluding it", "aria-label": "Reason for excluding it" });
      const why = el("form", { class: "row", hidden: true, onsubmit: (e) => { e.preventDefault(); settle(li, it, { stage: "full", decision: "exclude", reason: reason.value }); } }, reason, el("button", { class: "solid" }, "Exclude"));
      const note = el("input", { value: it.note, placeholder: "Note", "aria-label": "Note", onchange: () => decide(it.id, { stage: "note", note: note.value }).catch((e) => say(e.message, true)) });
      fill(li, about(it), it.work.abstract && el("details", {}, el("summary", {}, "Abstract"), el("p", {}, it.work.abstract)),
        el("div", { class: "row" }, el("button", { class: "btn", onclick: () => openPaper(openKey(it.work)) }, "Open the paper"), el("button", { class: "solid", onclick: () => settle(li, it, { stage: "full", decision: "include" }) }, "Include"),
          el("button", { class: "btn", onclick: () => { why.hidden = !why.hidden; if (!why.hidden) reason.focus(); } }, "Exclude…"), el("button", { class: "btn", onclick: () => settle(li, it, { stage: "full", decision: "missing" }) }, "Couldn’t get it")), why, note);
    }, "No full texts are waiting for a decision.").then(() => { if (here()) body.append(el("datalist", { id: "reasons" }, known.map((x) => el("option", { value: x })))); });
  }

  function decided() {
    pages((li, it) => {
      const early = it.screen === "exclude";
      const how = view === "excluded" ? (early ? "Excluded on title and abstract" : it.full === "missing" ? "Full text not retrieved" : `Excluded at full text: ${it.reason}`) : "";
      fill(li, about(it), how && el("span", { class: "small" }, how), it.note && el("span", { class: "small" }, `Note: ${it.note}`),
        el("div", { class: "row small" }, view !== "duplicates" && el("button", { class: "text", onclick: () => openPaper(openKey(it.work)) }, "Open the paper"),
          el("button", { class: "text", onclick: () => settle(li, it, { stage: view === "duplicates" ? "duplicate" : early ? "screen" : "full" }) }, view === "duplicates" ? "Not a duplicate" : "Undo this decision")));
    }, { included: "Nothing is included yet.", excluded: "Nothing is excluded yet.", duplicates: "No duplicates were found." }[view]);
  }

  // ---- the numbers ----
  function flow() {
    keys = null;
    const src = [...r.main.sources, ...r.other.sources];
    const open = r.main.to_screen + r.main.to_read + r.other.to_read;
    const rows = [["Records identified", "identified"], ["Duplicates removed", "duplicates"], ["Records screened", "screened"], ["Records excluded", "screened_out"], ["Reports sought", "sought"], ["Reports not retrieved", "missing"], ["Reports assessed", "assessed"], ["Studies included", "included"]];
    const other = r.other.identified > 0;
    fill(body, open > 0 && el("p", { class: "warn" }, `${plural(open, "record")} still ${open === 1 ? "needs" : "need"} a decision, so these numbers aren’t final.`),
      el("img", { class: "prisma", src: `/api${base}/prisma.svg?t=${Date.now()}`, alt: "PRISMA 2020 flow diagram. The same numbers are in the table below." }),
      el("div", { class: "row" }, el("a", { class: "btn", href: `/api${base}/prisma.svg?save=1`, download: "" }, "Save as SVG")),
      el("p", { class: "small soft" }, "Laid out after the PRISMA 2020 statement. Each record counts as one report and one study, so correct the last box if several reports describe the same study."),
      el("div", { class: "tbl" }, el("table", {}, el("thead", {}, el("tr", {}, el("th", {}, ""), el("th", {}, "Databases and registers"), other && el("th", {}, "Other methods"))),
        el("tbody", {}, rows.map(([t, k]) => el("tr", {}, el("th", { scope: "row" }, t), el("td", {}, r.main[k].toLocaleString()), other && el("td", {}, k.startsWith("screened") ? "Not screened by title" : r.other[k].toLocaleString())))))),
      el("h3", {}, "Where records came from"),
      el("ul", { class: "works" }, src.map(([name, kind, n]) => el("li", {}, el("strong", {}, name), el("span", { class: "small soft" }, `${plural(n, "record")}. ${KINDS[kind]}`),
        el("button", { class: "text small", onclick: () => removeSource(name, kind, n) }, "Remove these records")))));
  }

  // ---- dialogs ----
  function confirm(title, text, verb, job) {
    const d = dlg();
    fill(d, el("h2", {}, title), el("p", {}, text), el("div", { class: "end" }, cancel(), el("button", { class: "solid", onclick: async () => { d.close(); try { await job(); } catch (e) { say(e.message, true); } } }, verb)));
    d.showModal();
  }
  function removeDialog() { confirm("Delete this review?", `“${r.title}”, its records and every decision will be deleted. Papers in your library stay.`, "Delete review", async () => { await api(base, null, "DELETE"); location.hash = "#reviews"; }); }
  function removeSource(name, kind, n) {
    confirm("Remove these records?", `${plural(n, "record")} from ${name}, and the decisions made on them, will be deleted.`, "Remove", async () => { await api(`${base}/source?source=${encodeURIComponent(name)}&kind=${kind}`, null, "DELETE"); again(); });
  }
  function sourceFields(name, kind) {
    const s = el("input", { value: name, required: true, placeholder: "PubMed" }), k = el("select", {}, Object.entries(KINDS).map(([v, t]) => el("option", { value: v, selected: v === kind }, t)));
    return { rows: [el("label", { class: "f" }, "Name of the source", s), el("label", { class: "f" }, "How were they found?", k, el("span", { class: "small soft" }, "Records found another way skip title screening and go straight to full text, as in the PRISMA diagram."))],
      query: () => `?source=${encodeURIComponent(s.value)}&kind=${k.value}` };
  }
  const report = (n) => { say(`Added ${plural(n.added, "record")}${n.duplicates ? `, ${n.duplicates} of them duplicates` : ""}.`); setTimeout(() => say(""), 5000); again(); };
  function importDialog() {
    const d = dlg(), src = sourceFields("", "database"), file = el("input", { type: "file", required: true, accept: ".ris,.nbib,.bib,.txt,.ciw" }), err = el("p", { class: "nof", role: "alert" }), go = el("button", { class: "solid" }, "Import");
    fill(d, el("h2", {}, "Import search results"), el("form", { onsubmit: async (e) => {
      e.preventDefault();
      go.disabled = true;
      const f = new FormData();
      f.append("file", file.files[0]);
      try { const n = await api(base + "/import" + src.query(), f); d.close(); report(n); } catch (x) { err.textContent = x.message; go.disabled = false; }
    } }, el("label", { class: "f" }, "File", file, el("span", { class: "small soft" }, "RIS (.ris), PubMed (.nbib) or BibTeX (.bib)")), src.rows, err, el("div", { class: "end" }, cancel(), go)));
    d.showModal();
  }
  async function libraryDialog() {
    let papers;
    try { papers = (await api("/library")).papers; } catch (e) { return say(e.message, true); }
    if (!papers.length) return say("Your library is empty", true);
    const d = dlg(), src = sourceFields("My library", "other"), err = el("p", { class: "nof", role: "alert" });
    const boxes = papers.map((p) => el("input", { type: "checkbox", value: p.id }));
    const all = el("input", { type: "checkbox", onchange: () => boxes.forEach((b) => { b.checked = all.checked; }) });
    fill(d, el("h2", {}, "Add from your library"), el("form", { onsubmit: async (e) => {
      e.preventDefault();
      const ids = boxes.filter((b) => b.checked).map((b) => +b.value);
      if (!ids.length) { err.textContent = "Tick at least one paper"; return; }
      try { const n = await api(base + "/add" + src.query(), { ids }); d.close(); report(n); } catch (x) { err.textContent = x.message; }
    } }, el("label", { class: "check" }, all, "All papers"), el("div", { class: "picks" }, papers.map((p, i) => el("label", { class: "check" }, boxes[i], p.work.title || "Untitled"))), src.rows, err, el("div", { class: "end" }, cancel(), el("button", { class: "solid" }, "Add"))));
    d.showModal();
  }
}
