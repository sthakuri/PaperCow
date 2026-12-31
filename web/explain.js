// Explaining or translating a passage selected in the PDF.
import { ic } from "./icons.js";
import { S, say, flash, go, readingMode } from "./app.js";
import { api, el, fill, pageChip } from "./ui.js";
import { drawAnswer, events } from "./chat.js";
import { addNote } from "./notes.js";

const LANGS = ["English", "Arabic", "Chinese", "Dutch", "French", "German", "Hindi", "Italian", "Japanese", "Korean", "Nepali", "Polish", "Portuguese", "Russian", "Spanish", "Swedish", "Turkish", "Ukrainian"];
const saved = () => { try { return localStorage.lang || ""; } catch { return ""; } };
/** The language to translate into: the last one used, or the browser's. */
const language = () => saved() || (() => { try { return new Intl.DisplayNames(["en"], { type: "language" }).of(navigator.language.split("-")[0]); } catch { return "English"; } })();

let now = null, turn = 0;

/** `parts` is the selection, one entry per page; `image` a picture of it, or "". */
export function explain(parts, image, mode) {
  now = { id: S.id, parts, image, mode, text: "", meta: null, error: "", busy: false };
  readingMode(false);
  go("explain");
  ask();
}

export function explainView(box) {
  if (now?.id !== S.id) return go("overview");
  const n = now, quote = n.parts.map((p) => p.quote).join(" ");
  const lang = el("input", { list: "langs", value: language(), "aria-label": "Language to translate into", onchange: () => { try { localStorage.lang = lang.value.trim(); } catch { /* private mode */ } } });
  const run = (mode) => () => { if (lang.value.trim()) try { localStorage.lang = lang.value.trim(); } catch { /* private mode */ } n.mode = mode; n.lang = lang.value.trim(); ask(); };
  box.append(el("h2", {}, "The passage you selected"), el("blockquote", {}, quote.length > 700 ? quote.slice(0, 700) + "…" : quote),
    el("div", { class: "row small" }, pageChip(n.parts[0].page, n.parts[0].quote)),
    el("div", { class: "row" }, el("button", { class: "btn", onclick: run("explain") }, ic("bulb", "Explain")), el("button", { class: "btn", onclick: run("translate") }, ic("globe", "Translate into")),
      lang, el("datalist", { id: "langs" }, LANGS.map((l) => el("option", { value: l })))),
    el("div", { class: "msg assistant", id: "answer", role: "status" }));
  draw();
}

function draw() {
  const n = now, out = document.getElementById("answer");
  if (!out) return;
  const m = n.meta;
  if (m?.mode === "passages") {
    return fill(out, el("p", { class: "warn" }, "Explaining and translating need an AI model. Add one in Settings."),
      m.terms.length > 0 && [el("h3", {}, "Abbreviations in this passage"), el("dl", { class: "facts" }, m.terms.flatMap((t) => [el("dt", {}, el("strong", {}, t.short)), el("dd", {}, t.long, " ", pageChip(t.page, t.quote))]))],
      m.passages.length > 0 && [el("h3", {}, "Elsewhere in the paper"), m.passages.map((p) => el("div", {}, pageChip(p.page, p.text), el("blockquote", {}, p.text)))]);
  }
  drawAnswer(out, { role: "assistant", text: n.text, meta: m });
  if (n.busy && !n.text) out.append(el("p", { class: "soft" }, n.mode === "translate" ? "Translating…" : "Reading…"));
  if (n.error) out.append(el("p", { class: "nof" }, n.error));
  if (m && n.text) out.append(el("div", { class: "row" }, el("button", { class: "btn", onclick: (e) => keep(e.currentTarget) }, ic("noteAdd", "Save as a note")),
    el("button", { class: "btn", onclick: async () => { try { await navigator.clipboard.writeText(n.text); flash("Copied"); } catch { say("Copying was blocked", true); } } }, ic("copy", "Copy"))));
}

async function keep(b) {
  b.disabled = true;
  if (await addNote({ ...now.parts[0], color: "blue", note: now.text })) b.textContent = "Saved in Notes"; else b.disabled = false;
}

async function ask() {
  const n = now, me = ++turn, here = () => me === turn;
  Object.assign(n, { text: "", meta: null, error: "", busy: true });
  draw();
  try {
    const body = { passage: n.parts.map((p) => p.quote).join("\n"), page: n.parts[0].page, mode: n.mode, language: n.mode === "translate" ? n.lang || language() : "", image: n.mode === "explain" ? n.image : "" };
    const r = await fetch(`/api/papers/${n.id}/explain`, { method: "POST", headers: { "x-papercow": "1", "content-type": "application/json" }, body: JSON.stringify(body) });
    if (!r.headers.get("content-type")?.startsWith("text/event-stream")) {
      const j = await r.json().catch(() => ({}));
      if (!r.ok) throw new Error(j.error || `Something went wrong (${r.status})`);
      if (here()) Object.assign(n, j);
    } else {
      for await (const [kind, data] of events(r.body)) {
        if (!here()) return; // another passage was selected
        if (kind === "fail") throw new Error(data);
        if (kind === "done") n.meta = data; else n.text += data;
        draw();
      }
      if (!n.meta) throw new Error("The connection dropped before the answer was finished.");
    }
  } catch (e) { n.error = e.message; }
  if (!here()) return;
  n.busy = false;
  draw();
}
