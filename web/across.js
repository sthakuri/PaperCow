// Working across the library: search, compare, ask several papers, and the map.
import { ic } from "./icons.js";
import { say, openPaper, openAt, LABEL } from "./app.js";
import { api, el, fill, plural, openKey, safeUrl, work } from "./ui.js";
import { groupColor } from "./charts.js";
import { libraryMap } from "./map.js";
import { markdown, events } from "./chat.js";
import { scopeWords } from "./organize.js";

const back = () => el("button", { class: "text", onclick: () => { location.hash = ""; } }, ic("back", "Back to your library"));
const paperLink = (id, title) => el("a", { class: "t", href: "#paper=" + id }, title || "Untitled");
const byline = (w) => [w.authors.length > 3 ? `${w.authors[0]} and ${w.authors.length - 1} others` : w.authors.join(", "), w.venue, w.year].filter(Boolean).join(", ");
const goChip = (id, page, quote, label) => el("button", { class: "pg", title: "Open the paper at this page", onclick: () => openAt(id, page, quote) }, label || `p. ${page}`);

/** Text from the search index, with the matched words marked. */
function marked(s) {
  const out = [];
  let on = false;
  for (const part of s.split(/(\u0002|\u0003)/)) {
    if (part === "\u0002") on = true;
    else if (part === "\u0003") on = false;
    else if (part) out.push(on ? el("mark", {}, part) : part);
  }
  return out;
}

// ---- search ----
/** `scope` narrows it to a collection, tag or status, as in "collection=3". */
export async function searchView(box, q, scope) {
  const more = scope && "&" + scope;
  const input = el("input", { type: "search", value: q, placeholder: "Words, or a \"phrase in quotes\"", "aria-label": "Search your papers" });
  const out = el("div");
  fill(box, back(), el("h1", {}, "Search your library"), scope && el("p", { class: "soft" }, `Only in ${scopeWords(scope)}. `, el("button", { class: "text", onclick: () => { location.hash = "#search=" + encodeURIComponent(input.value.trim() || q); } }, "Search everything")),
    el("form", { class: "row find", onsubmit: (e) => { e.preventDefault(); const v = input.value.trim(); if (v) location.hash = "#search=" + encodeURIComponent(v) + more; } },
      input, el("button", { class: "solid" }, ic("search", "Search"))), out);
  input.focus();
  if (!q) return fill(out, el("p", { class: "soft" }, "Searches the full text of every paper with a PDF, the titles, authors and abstracts of all of them, and your notes."));
  fill(out, el("p", { class: "soft", role: "status" }, "Searching…"));
  let d;
  try { d = await api("/search?q=" + encodeURIComponent(q) + more); } catch (e) { return fill(out, el("p", { class: "warn" }, e.message)); }
  if (!box.contains(out)) return;
  const head = d.items.length
    ? `${plural(d.items.length, "paper")} ${d.mode === "any" ? (d.items.length === 1 ? "matches" : "match") + " some of the words. None has all of them" : d.items.length === 1 ? "matches" : "match"}.`
    : "Nothing matches. Try fewer or different words.";
  fill(out, el("p", { class: "soft" }, head, ` ${plural(d.searched, "paper")} with text searched.`),
    el("ul", { class: "works" }, d.items.map((it) => el("li", {},
      paperLink(it.id, it.work.title),
      el("span", { class: "small soft" }, byline(it.work)),
      it.in_details && el("span", { class: "small" }, "The title, authors or abstract match."),
      it.notes.slice(0, 5).map((n) => el("div", { class: "notes" }, el("div", { class: "hit mine hl-" + n.color }, el("span", { class: "tag" }, "Your note"), " ", n.page > 0 && goChip(it.id, n.page, n.quote), " ",
        n.quote && el("span", {}, "“", marked(n.marked_quote), "” "), n.marked_note && el("strong", {}, marked(n.marked_note))))),
      it.notes.length > 5 && el("span", { class: "small soft" }, `And ${plural(it.notes.length - 5, "more note")}.`),
      it.hits.map((h) => el("div", { class: "hit" }, goChip(it.id, h.page, (h.snippet.match(/\u0002([^\u0003]+)\u0003/) || [])[1]), " ", el("span", {}, marked(h.snippet)))),
      it.count > it.hits.length && el("span", { class: "small soft" }, `And ${plural(it.count - it.hits.length, "more passage")}.`)))));
}

// ---- compare ----
export async function compareView(box, ids) {
  fill(box, back(), el("h1", {}, "Compare papers"), el("p", { class: "soft", role: "status" }, "Reading the papers…"));
  let d, s;
  try { [d, s] = await Promise.all([api("/compare?ids=" + ids), api("/settings")]); } catch (e) { return fill(box, back(), el("p", { class: "warn" }, e.message)); }
  const rules = d.papers.filter((p) => p.mode !== "ai" && p.has_text);
  const status = el("p", { class: "small soft" });
  const readAll = s.ai_ready && rules.length > 0 && el("button", { class: "solid", onclick: async () => {
    readAll.disabled = true;
    for (const [i, p] of rules.entries()) {
      fill(status, `Reading ${i + 1} of ${rules.length} with ${s.model}: ${p.work.title}`);
      try { await api(`/papers/${p.id}/method`, {}); } catch (e) { say(`${p.work.title}: ${e.message}`, true); }
    }
    if (location.hash === "#compare=" + ids) compareView(box, ids);
  } }, `Read ${rules.length === d.papers.length ? "them" : `the other ${rules.length}`} with AI`);
  const rows = [
    ["Summary", (p) => p.summary ? el("p", {}, p.summary) : el("span", { class: "soft" }, p.mode === "ai" ? "None given." : "Read with AI for a summary.")],
    ["Cited by", (p) => p.work.cited_by != null ? p.work.cited_by.toLocaleString() : el("span", { class: "soft" }, "Unknown")],
    ["Statistics check", (p) => !p.has_text ? el("span", { class: "soft" }, "No text") : !p.facts.tests ? el("span", { class: "soft" }, "No test results written out")
      : p.facts.inconsistent ? el("span", { class: "nof" }, `${p.facts.inconsistent} of ${plural(p.facts.tests, "result")} don’t match their p-value`) : `${plural(p.facts.tests, "result")}, all match`],
    ["Code and data links", (p) => p.facts.links.length ? el("ul", { class: "plain" }, p.facts.links.slice(0, 4).map((l) => el("li", {}, safeUrl(l.url) ? el("a", { href: l.url, target: "_blank", rel: "noopener noreferrer" }, l.kind) : l.kind)))
      : el("span", { class: "soft" }, p.facts.on_request ? "Only “on request”" : "None found")],
    ...Object.entries(LABEL).map(([k, t]) => [t, (p) => {
      const items = p.sections?.[k] || [];
      if (!p.has_text) return el("span", { class: "soft" }, "No text");
      if (!items.length) return el("span", { class: "soft" }, p.mode === "ai" ? "Not stated" : "Nothing found");
      return el("ul", { class: "plain" }, items.map((i) => el("li", {}, i.text, " ", i.page && goChip(p.id, i.page, i.quote), i.inferred && el("span", { class: "small soft" }, " (worked out)"))));
    }]),
  ];
  const table = el("table", { class: "cmp" },
    el("thead", {}, el("tr", {}, el("th", {}, ""), d.papers.map((p) => el("th", { scope: "col" }, paperLink(p.id, p.work.title),
      el("div", { class: "small soft" }, byline(p.work)), el("div", { class: "small soft" }, p.mode === "ai" ? `Read by ${p.model || "AI"}` : "Picked by rules"))))),
    el("tbody", {}, rows.map(([t, f]) => el("tr", {}, el("th", { scope: "row" }, t), d.papers.map((p) => el("td", {}, f(p)))))));
  const copy = el("button", { class: "btn", onclick: async () => {
    const md = asMarkdown(d);
    try { await navigator.clipboard.writeText(md); say("Table copied as Markdown"); setTimeout(() => say(""), 3000); } catch { say("Copying was blocked by the browser", true); }
  } }, ic("copy", "Copy as Markdown"));
  fill(box, back(), el("h1", {}, "Compare papers"),
    el("p", { class: "soft" }, rules.length && !s.ai_ready
      ? "Points marked “Picked by rules” are sentences chosen by simple patterns, so some are off. An AI model in Settings reads each paper properly."
      : "Each point links to the page it comes from."),
    el("div", { class: "row" }, readAll, el("button", { class: "btn", onclick: () => { location.hash = "#ask=" + ids; } }, ic("chat", "Ask these papers a question")), copy),
    status, el("div", { class: "tbl" }, table));
}

function asMarkdown(d) {
  const esc = (t) => String(t ?? "").replace(/\|/g, "\\|").replace(/\s+/g, " ").trim();
  const lines = [`| | ${d.papers.map((p) => esc(`${p.work.title} (${p.work.year || "n.d."})`)).join(" | ")} |`, `|---|${d.papers.map(() => "---").join("|")}|`];
  if (d.papers.some((p) => p.summary)) lines.push(`| Summary | ${d.papers.map((p) => esc(p.summary)).join(" | ")} |`);
  for (const [k, t] of Object.entries(LABEL)) {
    lines.push(`| ${t} | ${d.papers.map((p) => (p.sections?.[k] || []).map((i) => esc(i.text) + (i.page ? ` (p. ${i.page})` : "")).join("<br>")).join(" | ")} |`);
  }
  return lines.join("\n") + "\n";
}

// ---- one question, several papers ----
export async function askView(box, ids) {
  fill(box, back(), el("h1", {}, "Ask these papers"), el("p", { class: "soft", role: "status" }, "Loading…"));
  let lib, s;
  try { [lib, s] = await Promise.all([api("/library"), api("/settings")]); } catch (e) { return fill(box, back(), el("p", { class: "warn" }, e.message)); }
  const want = ids.split(",").map(Number);
  const chosen = want.map((id) => lib.papers.find((p) => p.id === id)).filter(Boolean);
  // The same order and tags as the server: papers without text are left out.
  const papers = chosen.filter((p) => p.text_chars >= 500).map((p, i) => ({ ...p, tag: "P" + (i + 1) }));
  const left = chosen.filter((p) => p.text_chars < 500);
  const byTag = Object.fromEntries(papers.map((p) => [p.tag, p]));
  const cite = (tag, page) => {
    const p = byTag[tag];
    if (!p) return el("span", { class: "small soft" }, `[${tag}]`);
    return el("button", { class: "pg", title: p.work.title, onclick: () => openAt(p.id, page || 1) }, page ? `${tag}, p. ${page}` : tag);
  };
  const log = el("div", { class: "log" });
  const input = el("textarea", { rows: 2, placeholder: "Ask a question of all of them", "aria-label": "Your question" });
  const send = el("button", { class: "solid" }, ic("send", "Ask"));
  const form = el("form", { class: "ask" }, input, send);
  const ideas = ["How do their methods differ?", "Which datasets or benchmarks does each use?", "Where do their results agree, and where do they disagree?", "What limitations do they share?"];
  fill(box, back(), el("h1", {}, "Ask these papers"),
    el("ul", { class: "plain tagged" }, papers.map((p) => el("li", {}, el("span", { class: "tag" }, p.tag), " ", paperLink(p.id, p.work.title), el("span", { class: "small soft" }, ` ${p.work.year || ""}`)))),
    left.length > 0 && el("p", { class: "warn small" }, `Left out because ${left.length === 1 ? "it has" : "they have"} no readable text: ${left.map((p) => p.work.title).join("; ")}.`),
    el("p", { class: "small soft" }, s.ai_ready ? `Answers come from ${s.model}, which is given the parts of each paper that match the question best. Quotes are checked against the PDFs. Nothing here is saved.` : "No AI model is set up, so you’ll get the best-matching passages from these papers. Add a model in Settings for real answers."),
    el("div", { class: "chat" }, log, form));
  if (!papers.length) { input.disabled = send.disabled = true; return; }
  log.append(...ideas.map((q) => el("button", { class: "text", onclick: () => ask(q) }, q)));
  const history = [];
  form.onsubmit = (e) => { e.preventDefault(); ask(input.value); };
  input.onkeydown = (e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); ask(input.value); } };
  input.focus();

  async function ask(q) {
    q = q.trim();
    if (!q || send.disabled) return;
    if (!log.querySelector(".msg")) fill(log);
    input.value = "";
    send.disabled = true;
    log.append(el("div", { class: "msg user" }, q));
    const n = el("div", { class: "msg assistant" }, el("p", { class: "soft" }, "Reading…"));
    log.append(n);
    n.scrollIntoView({ block: "nearest" });
    let text = "", meta = null;
    try {
      const r = await fetch("/api/ask", { method: "POST", headers: { "x-papercow": "1", "content-type": "application/json" },
        body: JSON.stringify({ ids: papers.map((p) => p.id), input: q, history }) });
      if (!r.headers.get("content-type")?.startsWith("text/event-stream")) {
        const j = await r.json();
        if (!r.ok) throw new Error(j.error);
        ({ text, meta } = j);
      } else {
        for await (const [kind, data] of events(r.body)) {
          if (kind === "fail") throw new Error(data);
          if (kind === "done") { meta = data; continue; }
          text += data;
          fill(n, markdown(text, cite));
        }
        if (!meta) throw new Error("The connection dropped before the answer was finished.");
      }
      draw(n, text, meta);
      if (meta.mode === "ai") history.push(["user", q], ["assistant", text]);
    } catch (e) {
      n.append(el("p", { class: "nof", role: "alert" }, e.message));
      if (!text) n.firstChild.remove();
      input.value ||= q;
    }
    send.disabled = false;
    input.focus();
  }

  function draw(n, text, meta) {
    fill(n, markdown(text, cite));
    if (meta.passages) n.append(...meta.passages.map((p) => el("div", {}, cite(p.tag, p.page), el("blockquote", {}, p.text))));
    if (meta.problem) n.append(el("p", { class: "nof" }, meta.problem));
    const q = meta.quotes || [], bad = q.filter((x) => !x.page);
    if (bad.length) n.append(el("div", { class: "warn small" }, el("p", {}, `${bad.length === 1 ? "This quote is" : "These quotes are"} not in any of the papers word for word. Check before using:`), bad.map((b) => el("p", {}, `“${b.quote}”`))));
    else if (q.length) n.append(el("p", { class: "small soft" }, `${plural(q.length, "quote")} checked against the PDFs: ${q.length === 1 ? "it matches" : "all match"}.`));
    const cut = (meta.papers || []).filter((p) => p.whole === false);
    if (cut.length) n.append(el("p", { class: "small soft" }, `${cut.map((p) => p.tag).join(", ")} ${cut.length === 1 ? "is" : "are"} too long to send whole, so the answer used the best-matching parts.`));
  }
}

// ---- the map ----
export async function mapView(box, scope) {
  const hash = location.hash, title = scope ? "Map of these papers" : "Map of your library";
  fill(box, back(), el("h1", {}, title), el("p", { class: "soft", role: "status" }, "Working out how your papers connect…"));
  let d;
  try { d = await api("/map?" + scope); } catch (e) { return fill(box, back(), el("h1", {}, title), el("p", { class: "warn" }, e.message)); }
  if (location.hash !== hash) return;
  const head = [back(), el("h1", {}, title), scope && el("p", { class: "soft" }, `Only ${scopeWords(scope)}.`)];
  if (d.nodes.length < 2) {
    return fill(box, head, el("p", {}, "The map needs at least two papers that are matched to published records."),
      d.unmapped > 0 && el("p", { class: "soft" }, `${plural(d.unmapped, "paper")} ${scope ? "here" : "in your library"} ${d.unmapped === 1 ? "isn’t" : "aren’t"} matched to a record, so ${d.unmapped === 1 ? "its" : "their"} citations are unknown.`));
  }
  const cites = d.edges.filter((e) => e.cites).length;
  const loose = d.nodes.filter((n) => n.group == null);
  const missing = d.missing;
  fill(box, head,
    el("p", { class: "soft" }, `${plural(d.nodes.length, "paper")}, ${plural(cites, "direct citation")} between them, in ${plural(d.groups.length, "group")} of papers that build on the same work.`,
      d.unmapped > 0 ? ` ${plural(d.unmapped, "paper")} not matched to a record ${d.unmapped === 1 ? "is" : "are"} left out.` : ""),
    (warnings(d)),
    libraryMap(d, { open: (id) => { location.hash = "#paper=" + id; }, openMissing: (w) => openPaper(openKey(w)) }),
    el("p", { class: "small soft" }, "Groups come from citations and shared references, and are named after the topic most of their papers share. Drag to turn the map; hold Shift, or use two fingers, to move it. Point at a dot for its title, or click to open it."),
    missing.length > 0 && el("section", { class: "sec" }, el("h2", {}, scope ? "Often cited by these papers, but not among them" : "Often cited by your papers, but not in your library"),
      el("p", { class: "small soft" }, "Papers that several of yours build on. They may be worth reading, or adding."),
      el("ul", { class: "works" }, missing.map((m) => {
        const li = work(m.work, { open: () => openPaper(openKey(m.work)) });
        li.append(el("span", { class: "why" }, `Cited by ${m.by.length} of your papers: `, m.by.map((i, k) => [k > 0 && "; ", el("a", { href: "#paper=" + d.nodes[i].id }, d.nodes[i].work.title)])));
        return li;
      }))),
    el("section", { class: "sec" }, el("h2", {}, "The groups"),
      d.groups.map((g) => el("section", { class: "grp" }, el("h3", {}, el("i", { class: "sw", style: `background:${groupColor(g.n)}` }), `${g.name} (${g.size})`),
        el("ul", { class: "plain" }, d.nodes.filter((n) => n.group === g.n).map((n) => el("li", {}, paperLink(n.id, n.work.title), el("span", { class: "small soft" }, ` ${n.work.year || ""}${n.cited_in ? `, cited by ${n.cited_in} of your papers` : ""}`)))))),
      loose.length > 0 && el("section", { class: "grp" }, el("h3", {}, el("i", { class: "sw", style: "background:var(--gother)" }), `Not linked to the others (${loose.length})`),
        el("ul", { class: "plain" }, loose.map((n) => el("li", {}, paperLink(n.id, n.work.title), el("span", { class: "small soft" }, ` ${n.work.year || ""}`)))))));
}
const warnings = (d) => (d.warnings || []).length ? el("div", { class: "warn small" }, d.warnings.map((w) => el("p", {}, w))) : null;
