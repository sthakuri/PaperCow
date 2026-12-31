// Sorting the library: collections, tags and reading status.
import { ic } from "./icons.js";
import { say } from "./app.js";
import { api, el, fill, plural } from "./ui.js";
import { citeDialog } from "./cite.js";

export const STATUS = { unread: "Unread", reading: "Reading", done: "Done" };
export const NONE = { collections: [], tags: [], status: "unread" };
/** What the library page is narrowed to. Kept while the page is open. */
export const view = { collection: "", tag: "", status: "" };
let names = {}; // collection names, for headings on other pages

/** The narrowing as part of an address: "collection=3&tag=x", or "". */
export const scope = () => Object.entries(view).filter((x) => x[1]).map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join("&");
export function scopeWords(s) {
  const p = new URLSearchParams(s), out = [];
  if (p.get("collection")) out.push(names[p.get("collection")] || "one collection");
  if (p.get("tag")) out.push(`tag “${p.get("tag")}”`);
  if (p.get("status")) out.push((STATUS[p.get("status")] || "").toLowerCase());
  return out.join(", ");
}

const dlg = () => document.getElementById("dlg");
const cancel = () => el("button", { type: "button", class: "btn", onclick: () => dlg().close() }, "Cancel");

/** Buttons for the collections and lists for tags and status. `redraw` shows the library again. */
export function filterBar(d, redraw) {
  names = Object.fromEntries(d.collections.map((c) => [c.id, c.name]));
  const tags = [...new Set(Object.values(d.labels).flatMap((l) => l.tags))].sort((a, b) => a.localeCompare(b));
  if (view.collection && !names[view.collection]) view.collection = "";
  if (view.tag && !tags.includes(view.tag)) view.tag = "";
  const set = (k, v) => { view[k] = v; redraw(); };
  const chip = (id, text) => el("button", { class: "chip", "aria-pressed": String(view.collection === id), onclick: () => set("collection", id) }, text);
  const pick = (k, label, options) => el("select", { "aria-label": label, onchange: (e) => set(k, e.target.value) }, el("option", { value: "" }, label), options.map(([v, t]) => el("option", { value: v, selected: view[k] === v }, t)));
  const open = d.collections.find((c) => String(c.id) === view.collection);
  return el("div", { class: "filters" },
    el("div", { class: "row", role: "group", "aria-label": "Collections" }, chip("", `All (${d.papers.length})`), d.collections.map((c) => chip(String(c.id), `${c.name} (${c.count})`)),
      el("button", { class: "text small", onclick: () => nameDialog("New collection", "", async (name) => { const r = await api("/collections", { name }); view.collection = String(r.id); redraw(); }) }, ic("folderAdd", "New collection")),
      el("span", { class: "gap" }), tags.length > 0 && pick("tag", "Any tag", tags.map((t) => [t, t])), pick("status", "Any status", Object.entries(STATUS))),
    open && el("div", { class: "row small" }, el("button", { class: "text", onclick: () => nameDialog("Rename collection", open.name, async (name) => { await api("/collections/" + open.id, { name }); redraw(); }) }, ic("pencil", "Rename")),
      el("button", { class: "text", onclick: () => bibDialog(open, redraw) }, open.bib_file ? "Change its .bib file" : "Keep a .bib file"),
      el("button", { class: "text", onclick: () => removeDialog(open, redraw) }, ic("trash", "Delete collection")), open.bib_file && el("span", { class: "soft" }, `Kept in ${open.bib_file}`)));
}

function nameDialog(title, value, save) {
  const d = dlg(), i = el("input", { value, required: true, maxlength: 100 }), err = el("p", { class: "nof", role: "alert" });
  fill(d, el("h2", {}, title), el("form", { onsubmit: async (e) => { e.preventDefault(); try { await save(i.value); d.close(); } catch (x) { err.textContent = x.message; } } },
    el("label", { class: "f" }, "Name", i), err, el("div", { class: "end" }, cancel(), el("button", { class: "solid" }, "Save"))));
  d.showModal();
  i.select();
}

function bibDialog(c, redraw) {
  const d = dlg(), i = el("input", { value: c.bib_file, spellcheck: "false", placeholder: "Full path, ending in .bib" }), err = el("p", { class: "nof", role: "alert" });
  fill(d, el("h2", {}, `A .bib file for “${c.name}”`), el("form", { onsubmit: async (e) => { e.preventDefault(); try { await api("/collections/" + c.id, { bib_file: i.value }); d.close(); redraw(); } catch (x) { err.textContent = x.message; } } },
    el("label", { class: "f" }, "File", i, el("span", { class: "small soft" }, "PaperCow keeps this file up to date with the papers in this collection. Leave empty to stop.")), err,
    el("div", { class: "end" }, cancel(), el("button", { type: "button", class: "btn", onclick: () => { d.close(); citeDialog(`Cite “${c.name}”`, "collection=" + c.id); } }, "Copy citations instead"), el("button", { class: "solid" }, "Save"))));
  d.showModal();
}

function removeDialog(c, redraw) {
  const d = dlg();
  fill(d, el("h2", {}, "Delete this collection?"), el("p", {}, `“${c.name}” will be deleted. Its ${plural(c.count, "paper")} stay in your library.`),
    el("div", { class: "end" }, cancel(), el("button", { class: "solid", onclick: async () => { d.close(); try { await api("/collections/" + c.id, null, "DELETE"); view.collection = ""; redraw(); } catch (e) { say(e.message, true); } } }, "Delete collection")));
  d.showModal();
}

/** Change the labels of one or more papers. `done` gets the new labels. */
export async function organize(ids, done) {
  let lib;
  try { lib = await api("/library"); } catch (e) { return say(e.message, true); }
  const d = dlg(), of = (id) => lib.labels[id] || NONE, n = ids.length;
  const all = [...new Set(Object.values(lib.labels).flatMap((l) => l.tags))].sort((a, b) => a.localeCompare(b));
  const same = new Set(ids.map((id) => of(id).status));
  const status = el("select", {}, same.size > 1 && el("option", { value: "" }, "Leave as they are"), Object.entries(STATUS).map(([v, t]) => el("option", { value: v, selected: same.size === 1 && same.has(v) }, t)));
  // A box is half ticked when only some of the papers are in the collection, and is left alone unless pressed.
  const box = (label, has) => { const i = el("input", { type: "checkbox", checked: has === n }); i.indeterminate = has > 0 && has < n; i.dataset.was = i.indeterminate ? "some" : String(i.checked); return { i, row: el("label", { class: "check" }, i, label) }; };
  const colls = lib.collections.map((c) => ({ id: c.id, ...box(c.name, ids.filter((id) => of(id).collections.includes(c.id)).length) }));
  const tags = all.filter((t) => ids.some((id) => of(id).tags.includes(t))).map((t) => ({ t, ...box(t, ids.filter((id) => of(id).tags.includes(t)).length) }));
  const changed = (x) => !x.i.indeterminate && x.i.dataset.was !== String(x.i.checked);
  const fresh = el("input", { placeholder: "New collection", "aria-label": "New collection", maxlength: 100 }), add = el("input", { list: "alltags", placeholder: "Add tags, with commas between them", "aria-label": "Add tags" });
  const err = el("p", { class: "nof", role: "alert" });
  fill(d, el("h2", {}, n === 1 ? "Organize this paper" : `Organize ${n} papers`), el("form", { onsubmit: async (e) => {
    e.preventDefault();
    try {
      const plus = colls.filter((c) => changed(c) && c.i.checked).map((c) => c.id);
      if (fresh.value.trim()) { plus.push((await api("/collections", { name: fresh.value })).id); fresh.value = ""; }
      const r = await api("/labels", { ids, add: plus, remove: colls.filter((c) => changed(c) && !c.i.checked).map((c) => c.id),
        tag: [...tags.filter((t) => changed(t) && t.i.checked).map((t) => t.t), ...add.value.split(",").filter((t) => t.trim())], untag: tags.filter((t) => changed(t) && !t.i.checked).map((t) => t.t), status: status.value || null });
      d.close();
      done(r);
    } catch (x) { err.textContent = x.message; }
  } }, el("label", { class: "f" }, "Reading status", status),
    el("fieldset", {}, el("legend", {}, "Collections"), colls.map((c) => c.row), fresh),
    el("fieldset", {}, el("legend", {}, "Tags"), tags.map((t) => t.row), add, el("datalist", { id: "alltags" }, all.map((t) => el("option", { value: t })))), err,
    el("div", { class: "end" }, cancel(), el("button", { class: "solid" }, "Save"))));
  d.showModal();
}

/** Put papers in one collection and, unless unticked, take them out of where they were. */
export async function moveDialog(ids, done) {
  let lib;
  try { lib = await api("/library"); } catch (e) { return say(e.message, true); }
  const d = dlg(), n = ids.length, here = lib.collections.find((c) => String(c.id) === view.collection);
  // Seen inside a collection, papers move out of that one. Otherwise, out of all they are in.
  const from = here ? [here] : lib.collections.filter((c) => ids.some((id) => (lib.labels[id] || NONE).collections.includes(c.id)));
  const to = el("select", {}, lib.collections.filter((c) => c !== here).map((c) => el("option", { value: c.id }, c.name)), el("option", { value: "" }, "New collection…"));
  const fresh = el("input", { maxlength: 100 }), name = el("label", { class: "f" }, "Name of the new collection", fresh);
  const out = el("input", { type: "checkbox", checked: true }), words = el("span"), outRow = el("label", { class: "check" }, out, words);
  const leaving = () => from.filter((c) => String(c.id) !== to.value);
  const err = el("p", { class: "nof", role: "alert" }), go = el("button", { class: "solid" }, "Move");
  const draw = () => {
    name.hidden = to.value !== "";
    fresh.required = !name.hidden;
    outRow.hidden = !leaving().length;
    fill(words, `Take ${n === 1 ? "it" : "them"} out of ${leaving().map((c) => `“${c.name}”`).join(", ")}`);
  };
  to.onchange = draw;
  fill(d, el("h2", {}, `Move ${plural(n, "paper")} to a collection`), el("form", { onsubmit: async (e) => {
    e.preventDefault();
    go.disabled = true;
    try {
      if (!to.value) {
        const made = (await api("/collections", { name: fresh.value })).id;
        // Chosen from now on, so that trying again doesn't make it twice.
        to.prepend(el("option", { value: made }, fresh.value));
        to.value = String(made);
        draw();
      }
      const r = await api("/labels", { ids, add: [+to.value], remove: out.checked ? leaving().map((c) => c.id) : [] });
      d.close();
      done(r);
    } catch (x) { err.textContent = x.message; go.disabled = false; }
  } }, el("label", { class: "f" }, "Collection", to), name, outRow, err, el("div", { class: "end" }, cancel(), go)));
  draw();
  d.showModal();
}

/** Status, collections and tags as small labels. */
export const chips = (l, collections) => l && (l.status !== "unread" || l.tags.length > 0 || l.collections.length > 0) && el("span", { class: "tags" },
  l.status !== "unread" && el("span", { class: "tag " + (l.status === "done" ? "supports" : "") }, STATUS[l.status]),
  collections && l.collections.map((id) => names[id] && el("span", { class: "tag" }, names[id])), l.tags.map((t) => el("span", { class: "tag" }, "#" + t)));
