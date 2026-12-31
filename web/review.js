// Systematic reviews: import records, screen them, and draw the PRISMA flow diagram.
import { ic } from "./icons.js";
import { say, openPaper } from "./app.js";
import { api, el, fill, plural, openKey, safeUrl } from "./ui.js";
import { citeDialog } from "./cite.js";
import { metaView } from "./meta.js";

const VIEWS = [["screen", "Title and abstract", "list"], ["full", "Full text", "paper"], ["included", "Included", "check"], ["excluded", "Excluded", "close"], ["duplicates", "Duplicates", "copy"], ["second", "Second screener", "people"], ["flow", "Flow diagram", "flow"], ["meta", "Meta-analysis", "forest"]];
const KINDS = { database: "A database, such as PubMed or Scopus", register: "A study register, such as ClinicalTrials.gov", other: "Another way, such as citation searching or experts" };
const link = (hash, t) => el("button", { class: "text", onclick: () => { location.hash = hash; } }, t);
const up = (hash, t) => link(hash, ic("back", t));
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
  const top = [up("", "Back to your library"), el("h1", {}, "Systematic reviews")];
  fill(box, top, el("p", { class: "soft", role: "status" }, "Loading…"));
  let d;
  try { d = await api("/reviews"); } catch (e) { return fill(box, top, el("p", { class: "warn" }, e.message)); }
  fill(box, top, el("p", { class: "soft" }, "Bring in the results of your searches, include or exclude each record with a reason, and get the numbers for a PRISMA flow diagram."),
    el("button", { class: "solid", onclick: () => headingForm("New review", { title: "", question: "" }, async (h) => { const r = await api("/reviews", h); location.hash = "#review=" + r.id; }) }, "New review"),
    sharedButton("Open a review shared with you", (n) => { location.hash = "#review=" + n.id; }),
    d.reviews.length > 0 && el("ul", { class: "works" }, d.reviews.map((r) => el("li", {}, el("a", { class: "t", href: "#review=" + r.id }, r.title), el("span", { class: "small soft" }, plural(r.records, "record"))))));
}

/** Open the file a colleague sent. */
function sharedButton(label, done) {
  const pick = el("input", { type: "file", accept: ".json", hidden: true, onchange: async () => {
    if (!pick.files[0]) return;
    const f = new FormData();
    f.append("file", pick.files[0]);
    pick.value = "";
    try {
      const n = await api("/reviews/shared", f);
      say([n.created ? `Added the review with ${plural(n.added, "record")} to screen.` : n.added ? `Added ${plural(n.added, "new record")}.` : "", n.decisions && "Your colleague’s decisions are in.",
        n.held_back && "The file also has your colleague’s decisions. They are left out so that you decide independently. Import the file again when you have finished.", !n.created && !n.added && !n.decisions && "Nothing in this file is new."].filter(Boolean).join(" "), n.held_back);
      done(n);
    } catch (e) { say(e.message, true); }
  } });
  return el("p", {}, el("button", { class: "text", onclick: () => pick.click() }, label), pick);
}

const strength = (k) => k < 0 ? "worse than chance" : k <= 0.2 ? "slight" : k <= 0.4 ? "fair" : k <= 0.6 ? "moderate" : k <= 0.8 ? "substantial" : "almost perfect";

let keys = null; // the screening shortcuts, while a record is shown
addEventListener("keydown", (e) => {
  if (!keys || !keys.card.isConnected || e.ctrlKey || e.metaKey || e.altKey || e.repeat || dlg().open || /^(input|textarea|select)$/i.test(e.target.tagName)) return;
  const f = keys[e.key.toLowerCase()];
  if (f) { e.preventDefault(); f(); }
});

export async function reviewView(box, arg) {
  const [id, want, sub] = arg.split(",");
  const hash = location.hash;
  const here = () => location.hash === hash;
  const base = "/reviews/" + id;
  fill(box, up("#reviews", "All reviews"), el("p", { class: "soft", role: "status" }, "Loading…"));
  let r;
  try { r = await api(base); } catch (e) { return fill(box, up("#reviews", "All reviews"), el("p", { class: "warn" }, e.message)); }
  if (!here()) return;
  const empty = !r.main.identified && !r.other.identified;
  const view = VIEWS.some((v) => v[0] === want) ? want : "screen";
  const nav = el("nav", { class: "views", "aria-label": "Stages of the review" }), body = el("div", { class: "stage-body" });
  const drawNav = () => fill(nav, VIEWS.map(([k, t, icon]) => el("a", { href: `#review=${id},${k}`, "aria-current": k === view ? "page" : null }, ic(icon, t), k === view && el("span", { "aria-hidden": "true" }, t), k in r.views ? el("span", { class: "n" }, r.views[k].toLocaleString()) : k === "second" && r.second?.conflicts ? el("span", { class: "n" }, String(r.second.conflicts)) : null)));
  const again = () => reviewView(box, arg);
  const decide = async (item, d) => { r = await api(`${base}/items/${item}`, d); if (here()) drawNav(); };
  fill(box, up("#reviews", "All reviews"), el("h1", {}, r.title), r.question && el("p", { class: "question" }, r.question),
    el("div", { class: "row" },
      el("button", { class: empty ? "solid" : "btn", onclick: importDialog }, empty ? "Import search results" : ic("upload", "Import search results")), el("button", { class: "btn", onclick: libraryDialog }, empty ? "Add from your library" : ic("folderAdd", "Add from your library")),
      !empty && el("a", { class: "btn", href: `/api${base}/decisions.csv`, download: "" }, ic("download", "Save decisions (CSV)")),
      r.views.included > 0 && el("button", { class: "btn", onclick: () => citeDialog("Cite the included studies", "review=" + id) }, ic("quote", "Cite included studies")),
      el("button", { class: "text", onclick: () => headingForm("Edit review", r, async (h) => { await api(base, h); again(); }) }, ic("pencil", "Edit")), el("button", { class: "text", onclick: removeDialog }, ic("trash", "Delete"))),
    (!empty || view === "meta") && nav, body);
  if (empty && view !== "meta") return fill(body, el("p", {}, "Start by exporting your search results from each database as RIS, PubMed or BibTeX, then import the files here one database at a time. Repeats between them are spotted for you."),
    el("p", {}, "Already have the numbers of your studies? ", el("a", { href: `#review=${id},meta` }, "Go straight to a meta-analysis"), "."));
  drawNav();
  ({ screen, full, flow, second, meta: () => { keys = null; metaView(body, id, sub, here); } }[view] || decided)();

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
        el("div", { class: "row" }, el("button", { class: "btn", onclick: () => openPaper(openKey(it.work)) }, ic("go", "Open the paper")), el("button", { class: "solid", onclick: () => settle(li, it, { stage: "full", decision: "include" }) }, "Include"),
          el("button", { class: "btn", onclick: () => { why.hidden = !why.hidden; if (!why.hidden) reason.focus(); } }, "Exclude…"), el("button", { class: "btn", onclick: () => settle(li, it, { stage: "full", decision: "missing" }) }, "Couldn’t get it")), why, note);
    }, "No full texts are waiting for a decision.").then(() => { if (here()) body.append(el("datalist", { id: "reasons" }, known.map((x) => el("option", { value: x })))); });
  }

  function decided() {
    pages((li, it) => {
      const early = it.screen === "exclude";
      const how = view === "excluded" ? (early ? "Excluded on title and abstract" : it.full === "missing" ? "Full text not retrieved" : `Excluded at full text: ${it.reason}`) : "";
      fill(li, about(it), how && el("span", { class: "small" }, how), it.note && el("span", { class: "small" }, `Note: ${it.note}`),
        el("div", { class: "row small" }, view !== "duplicates" && el("button", { class: "text", onclick: () => openPaper(openKey(it.work)) }, ic("go", "Open the paper")),
          el("button", { class: "text", onclick: () => settle(li, it, { stage: view === "duplicates" ? "duplicate" : early ? "screen" : "full" }) }, view === "duplicates" ? "Not a duplicate" : "Undo this decision")));
    }, { included: "Nothing is included yet.", excluded: "Nothing is excluded yet.", duplicates: "No duplicates were found." }[view]);
  }

  // ---- the second screener ----
  async function second() {
    keys = null;
    const s = r.second, name = el("input", { value: "", placeholder: "Your name", "aria-label": "Your name", autocomplete: "name" });
    try { name.value = localStorage.reviewer || ""; } catch { /* private mode */ }
    const mine = el("a", { class: "btn", download: "", onclick: (e) => {
      const n = name.value.trim();
      if (!n) { e.preventDefault(); say("Type your name first, so your colleague can tell whose decisions these are", true); return name.focus(); }
      try { localStorage.reviewer = n; } catch { /* private mode */ }
      mine.href = `/api${base}/share.json?name=${encodeURIComponent(n)}`;
    }, href: "#" }, "Save my decisions");
    const left = r.main.to_screen + r.main.to_read + r.other.to_read;
    const steps = el("details", { open: !s }, el("summary", {}, "Working with a colleague"), el("ol", { class: "steps" },
      el("li", {}, "Send your colleague the records. They open the file in their PaperCow, under Systematic reviews, and screen on their own.", el("div", { class: "row" }, el("a", { class: "btn", href: `/api${base}/share.json`, download: "" }, ic("download", "Save the records")))),
      el("li", {}, "When you have both finished, swap decisions. Either of you can do the comparing.", left > 0 && ` You still have ${plural(left, "record")} to decide.`, el("div", { class: "row" }, name, mine)),
      el("li", {}, "Import the file you got from your colleague.", sharedButton("Import their file", again))));
    if (!s) return fill(body, el("p", {}, "Many journals ask for two people to screen independently. Compare your decisions with a colleague’s, see how far you agree, and settle the rest together."), steps);
    const rate = (t, x) => el("tr", {}, el("th", { scope: "row" }, t), el("td", {}, x.n), el("td", {}, x.n ? `${x.agree} (${Math.round((100 * x.agree) / x.n)}%)` : "–"), el("td", {}, x.only_first), el("td", {}, x.only_second),
      el("td", {}, x.kappa == null ? "–" : `${x.kappa.toFixed(2)} (${strength(x.kappa)})`));
    const list = el("ul", { class: "works" });
    fill(body, el("p", {}, `Compared with ${s.name}, whose decisions came in on ${new Date(s.at * 1000).toLocaleDateString([], { dateStyle: "medium" })}.`),
      el("div", { class: "tbl" }, el("table", {}, el("thead", {}, el("tr", {}, ["", "Decided by both", "Same decision", "Only you included", `Only ${s.name} included`, "Cohen’s kappa"].map((h) => el("th", { scope: "col" }, h)))), el("tbody", {}, rate("Title and abstract", s.screen), rate("Full text", s.full)))),
      el("p", { class: "small soft" }, "Counted from your first answers, so settling differences doesn’t change these figures. Kappa is agreement beyond chance, with the usual words of Landis and Koch. It shows “–” when chance alone would explain full agreement. Records either of you marked as a duplicate, or couldn’t get, are left out."),
      el("h3", {}, s.conflicts ? `To settle (${s.conflicts})` : "Nothing to settle"), list, steps,
      el("button", { class: "text small", onclick: () => confirm("Remove their decisions?", `The decisions of ${s.name} and the agreement figures will be removed. Your own decisions stay, including those you settled together.`, "Remove", async () => { await api(`${base}/second`, null, "DELETE"); again(); }) }, ic("trash", "Remove their decisions")));
    if (!s.conflicts) return;
    let items;
    try { items = (await api(`${base}/conflicts`)).items; } catch (e) { return say(e.message, true); }
    const said = { include: "include", exclude: "exclude", missing: "couldn’t get it", duplicate: "a duplicate" };
    const why = (d, reason) => said[d] + (reason ? ` (${reason})` : "");
    fill(list, items.map((x) => {
      const early = x.stage === "screen", li = el("li"), reason = el("input", { value: x.their_why || x.mine_why, placeholder: "Reason for excluding it", "aria-label": "Reason for excluding it" });
      const go = (decision) => async () => { try { r = await api(`${base}/settle/${x.id}`, { stage: x.stage, decision, reason: decision === "exclude" && !early ? reason.value : "" }); if (here()) again(); } catch (e) { say(e.message, true); } };
      fill(li, el("strong", {}, x.work.title), el("span", { class: "small soft" }, `${early ? "Title and abstract" : "Full text"}, from ${x.source}`),
        el("span", {}, "You: ", el("strong", {}, why(x.mine, x.mine_why)), `. ${s.name}: `, el("strong", {}, why(x.theirs, x.their_why)), "."), x.their_note && el("span", { class: "small" }, `${s.name} noted: ${x.their_note}`),
        x.work.abstract && el("details", {}, el("summary", {}, "Abstract"), el("p", {}, x.work.abstract)),
        el("div", { class: "row" }, el("button", { class: "btn", onclick: go("include") }, "Include"), el("button", { class: "btn", onclick: go("exclude") }, "Exclude"), !early && reason,
          !early && el("button", { class: "btn", onclick: go("missing") }, "Couldn’t get it"), early && el("button", { class: "btn", onclick: go("duplicate") }, "Duplicate")));
      return li;
    }));
  }

  // ---- the numbers ----
  function flow() {
    keys = null;
    const src = [...r.main.sources, ...r.other.sources];
    const open = r.main.to_screen + r.main.to_read + r.other.to_read;
    const rows = [["Records identified", "identified"], ["Duplicates removed", "duplicates"], ["Records screened", "screened"], ["Records excluded", "screened_out"], ["Reports sought", "sought"], ["Reports not retrieved", "missing"], ["Reports assessed", "assessed"], ["Studies included", "included"]];
    const other = r.other.identified > 0;
    fill(body, open > 0 && el("p", { class: "warn" }, `${plural(open, "record")} still ${open === 1 ? "needs" : "need"} a decision, so these numbers aren’t final.`),
      r.second?.conflicts > 0 && el("p", { class: "warn" }, `You and ${r.second.name} still differ on ${plural(r.second.conflicts, "record")}. `, link(`#review=${id},second`, "Settle them")),
      el("img", { class: "prisma", src: `/api${base}/prisma.svg?t=${Date.now()}`, alt: "PRISMA 2020 flow diagram. The same numbers are in the table below." }),
      el("div", { class: "row" }, el("a", { class: "btn", href: `/api${base}/prisma.svg?save=1`, download: "" }, ic("download", "Save as SVG"))),
      el("p", { class: "small soft" }, "Laid out after the PRISMA 2020 statement. Each record counts as one report and one study, so correct the last box if several reports describe the same study."),
      el("div", { class: "tbl" }, el("table", {}, el("thead", {}, el("tr", {}, el("th", {}, ""), el("th", {}, "Databases and registers"), other && el("th", {}, "Other methods"))),
        el("tbody", {}, rows.map(([t, k]) => el("tr", {}, el("th", { scope: "row" }, t), el("td", {}, r.main[k].toLocaleString()), other && el("td", {}, k.startsWith("screened") ? "Not screened by title" : r.other[k].toLocaleString())))))),
      el("h3", {}, "Where records came from"),
      el("ul", { class: "works" }, src.map(([name, kind, n]) => el("li", {}, el("strong", {}, name), el("span", { class: "small soft" }, `${plural(n, "record")}. ${KINDS[kind]}`),
        el("button", { class: "text small", onclick: () => removeSource(name, kind, n) }, ic("trash", "Remove these records"))))));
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
