// Highlights and notes: the pop-ups over the PDF and the Notes panel.
import { ic } from "./icons.js";
import { S, say, flash, savePdf, drawn, go, counts, popAt, hidePop, markPages, picture, tell } from "./app.js";
import { api, el, fill, pageChip, plural } from "./ui.js";
import { citeDialog } from "./cite.js";
import { explain } from "./explain.js";

const COLORS = { yellow: "Yellow", green: "Green", blue: "Blue", pink: "Pink" };
let lastColor = "yellow";

/** Every change comes back with the full list, which redraws the marks in the PDF and the panel. */
function took(id, d) {
  if (S.id !== id) return;
  S.data.notes = d;
  counts();
  markPages(d.notes);
  // While only the paper is showing, stay there and draw the list later.
  if (S.tab === "notes") document.getElementById("panel").offsetParent ? go("notes") : (S.stale = true);
}
const change = async (path, body, method) => {
  const id = S.id;
  try { const d = await api(`/papers/${id}/notes${path}`, body, method); took(id, d); tell(id, "notes"); return d; } catch (e) { say(e.message, true); return null; }
};

/** Add a highlight with a note. Resolves to null when it could not be saved. */
export const addNote = (n) => change("", n);

/** The notes were changed beside this, in the same paper. */
export async function notesChanged() {
  await loadNotes();
  const p = document.getElementById("panel");
  if (S.tab === "notes") p.offsetParent && !p.contains(document.activeElement) ? go("notes") : (S.stale = true);
}
export async function loadNotes() {
  const id = S.id;
  try { const d = await api(`/papers/${id}/notes`); if (S.id === id) { S.data.notes = d; counts(); markPages(d.notes); } } catch (e) { say(e.message, true); }
}

const swatches = (current, pick) => el("span", { class: "swatches", role: "group", "aria-label": "Highlight color" }, Object.entries(COLORS).map(([c, name]) =>
  el("button", { type: "button", class: "swatch hl-" + c, title: name, "aria-label": name, "aria-pressed": String(c === current), onpointerdown: (e) => e.preventDefault(), onclick: () => pick(c) })));

/** Save a highlight for each part, all in one color. Resolves to the saved notes, or null when one could not be saved. */
export async function highlight(parts, color = lastColor) {
  lastColor = color;
  const out = [];
  for (const p of parts) {
    const d = await change("", { ...p, color });
    if (!d) return null;
    out.push(d.notes.find((n) => n.id === d.id));
  }
  return out;
}
export const unhighlight = (n) => change("/" + n.id, null, "DELETE");
/** Color buttons for the pen, which shares the last color used. */
export const penColors = (picked) => swatches(lastColor, (c) => { lastColor = c; picked(); });

/** Text was selected in the PDF. `parts` has one entry per page it touches. */
export function offerHighlight(parts, x, y) {
  const save = async (color) => {
    getSelection().removeAllRanges();
    hidePop();
    return (await highlight(parts, color))?.[0];
  };
  const copy = async () => { try { await navigator.clipboard.writeText(parts.map((p) => p.quote).join(" ")); hidePop(); } catch { say("Copying was blocked", true); } };
  const ask = (mode) => () => { const image = mode === "explain" ? picture() : ""; getSelection().removeAllRanges(); hidePop(); explain(parts, image, mode); };
  const button = (icon, label, onclick) => el("button", { class: "btn", onpointerdown: (e) => e.preventDefault(), onclick }, ic(icon, label));
  popAt(x, y, "Highlight", "slim", swatches(null, save),
    button("noteAdd", "Add a note", async () => { const n = await save(lastColor); if (n) openMark(n, x, y, true); }), button("copy", "Copy", copy),
    button("bulb", "Explain", ask("explain")), button("globe", "Translate", ask("translate")));
}

/** A highlight was clicked. `write` puts the cursor in the note, which on a touch screen also brings up the keyboard. */
export function openMark(n, x, y, write) {
  const t = el("textarea", { rows: 4, value: n.note, placeholder: "Your note", "aria-label": "Your note" });
  popAt(x, y, "Highlight", "", swatches(n.color, async (color) => { lastColor = color; hidePop(); await change("/" + n.id, { color, note: t.value }); }), t,
    el("div", { class: "row" }, el("button", { class: "solid", onclick: async () => { hidePop(); await change("/" + n.id, { note: t.value }); } }, "Save"),
      removeButton(n)));
  if (write) t.focus({ preventScroll: true });
}

/** The first press asks, the second deletes. */
function removeButton(n) {
  const b = el("button", { type: "button", class: "btn", onclick: async () => {
    if (n.note && !b.dataset.sure) { b.dataset.sure = 1; b.textContent = "Delete the note too?"; return; }
    hidePop();
    await change("/" + n.id, null, "DELETE");
  } }, ic("trash", "Delete"));
  return b;
}

export function notesView(box) {
  const id = S.id, d = S.data.notes;
  if (!d) {
    box.append(el("h2", {}, "Notes"), el("p", { class: "soft", role: "status" }, "Loading…"));
    loadNotes().then(() => { if (S.id === id && S.tab === "notes" && S.data.notes) go("notes"); });
    return;
  }
  const t = el("textarea", { rows: 3, placeholder: "A note about the whole paper", "aria-label": "A note about the whole paper" });
  const add = el("form", { class: "stack", onsubmit: async (e) => { e.preventDefault(); if (t.value.trim()) await change("", { note: t.value }); } }, t, el("div", { class: "row" }, el("button", { class: "btn" }, ic("plus", "Add note"))));
  const list = d.notes, whole = list.filter((n) => !n.page).length;
  const pdf = S.paper.has_pdf && (list.length > whole || drawn()) && el("button", { class: "btn", "data-tip": "Save a copy of the PDF with your highlights, notes and drawings in it", onclick: async () => {
    pdf.disabled = true;
    say("Writing the PDF…");
    try {
      const lost = await savePdf(), not = [lost && `${plural(lost, "highlight")} whose words were not found on the page`, whole && `${plural(whole, "note")} about the whole paper`].filter(Boolean);
      not.length ? say(`Saved a copy of the PDF, without ${not.join(" and ")}.`) : flash("Saved a copy of the PDF");
    } catch (e) { say("The PDF could not be written: " + e.message, true); }
    pdf.disabled = false;
  } }, ic("paper", "Save PDF with highlights"), " PDF");
  box.append(el("h2", {}, "Notes"),
    el("p", { class: "small soft" }, "Select text in the PDF to highlight it or attach a note. Everything is saved on this computer."),
    (list.length > 0 || pdf) && el("div", { class: "row" }, pdf, list.length > 0 && el("a", { class: "btn", href: `/api/papers/${id}/notes.md`, download: "" }, ic("download", "Save as Markdown")),
      list.length > 0 && el("button", { class: "text", onclick: () => citeDialog("Cite this paper", "ids=" + id) }, ic("quote", "Cite this paper"))) || "", add,
    list.length ? el("ul", { class: "notes" }, list.map(row)) : el("p", { class: "soft" }, "No highlights or notes yet."));
}

function row(n) {
  const li = el("li", { class: n.quote ? "hl-" + n.color : "" });
  const show = () => fill(li, n.quote && el("blockquote", {}, n.quote), n.note && el("p", { class: "noteText" }, n.note),
    el("div", { class: "row small" }, n.page > 0 && pageChip(n.page, n.quote), el("button", { class: "text", onclick: edit }, ic(n.note ? "pencil" : "noteAdd", n.note ? "Edit" : "Add a note")), removeButton(n)));
  const edit = () => {
    const t = el("textarea", { rows: 4, value: n.note, "aria-label": "Your note" });
    fill(li, n.quote && el("blockquote", {}, n.quote), t, el("div", { class: "row" }, n.quote && swatches(n.color, (color) => change("/" + n.id, { color, note: t.value })),
      el("button", { class: "solid", onclick: () => change("/" + n.id, { note: t.value }) }, "Save"), el("button", { class: "btn", onclick: show }, "Cancel")));
    t.focus();
  };
  show();
  return li;
}
