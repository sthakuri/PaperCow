// Citations to copy or save: BibTeX, RIS and formatted references.
import { api, el, fill, plural } from "./ui.js";

const FORMATS = { bib: "BibTeX (LaTeX)", ris: "RIS (Zotero, EndNote, Mendeley)", apa: "APA, 7th edition", mla: "MLA, 9th edition", ieee: "IEEE", vancouver: "Vancouver" };

/** `query` says which papers: "" for the whole library, "ids=1,2" or "review=3". */
export function citeDialog(title, query) {
  const d = document.getElementById("dlg");
  let format = "bib";
  try { if (FORMATS[localStorage.cite]) format = localStorage.cite; } catch { /* private mode */ }
  const sel = el("select", { onchange: () => { format = sel.value; try { localStorage.cite = format; } catch { /* private mode */ } draw(); } },
    Object.entries(FORMATS).map(([v, t]) => el("option", { value: v, selected: v === format }, t)));
  const out = el("pre", { class: "cites", tabindex: 0 }), note = el("p", { class: "small soft", role: "status" });
  const copy = el("button", { type: "button", class: "solid", onclick: async () => {
    try { await navigator.clipboard.writeText(out.textContent); note.textContent = "Copied"; } catch { note.textContent = "Copying was blocked. Select the text and copy it by hand."; }
  } }, "Copy");
  const save = el("a", { class: "btn", download: "" }, "Save as a file");
  const path = () => "/export?" + [query, "format=" + format].filter(Boolean).join("&");
  async function draw() {
    const want = format;
    copy.disabled = true;
    save.href = "/api" + path() + "&save=1";
    try {
      const r = await api(path());
      if (want !== format) return;
      out.textContent = r.text;
      note.textContent = `${plural(r.count, "paper")}. ` + (format === "bib" || format === "ris" ? "" : "Plain text, so add italics and check capitals as your style asks. ") + "Details come from public records, so look them over before you submit.";
      copy.disabled = false;
    } catch (e) { out.textContent = ""; note.textContent = e.message; }
  }
  fill(d, el("h2", {}, title), el("label", { class: "f" }, "Format", sel), out, note,
    !query && el("p", { class: "small soft" }, "Writing in LaTeX? In Settings you can name a .bib file that PaperCow keeps up to date with your library."),
    el("div", { class: "end" }, el("button", { type: "button", class: "btn", onclick: () => d.close() }, "Close"), save, copy));
  d.showModal();
  draw();
}
