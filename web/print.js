// Printing the paper that is open: some or all of its pages, with or without the user's highlights.
import { say } from "./app.js";
import { el, fill, plural } from "./ui.js";

/** "1-3, 7" as [1, 2, 3, 7], in order and each once. Null when it makes no sense for this many pages. */
export function pagesOf(text, max) {
  const out = new Set();
  for (const part of text.split(/[,;]/).map((x) => x.trim()).filter(Boolean)) {
    const m = part.match(/^(\d{1,6})(?:\s*[-–]\s*(\d{1,6}))?$/), a = m && +m[1], b = m && +(m[2] || m[1]);
    if (!m || a < 1 || b < a || b > max) return null;
    for (let n = a; n <= b; n++) out.add(n);
  }
  return out.size ? [...out].sort((a, b) => a - b) : null;
}

export function printDialog(reader, drawn) {
  const d = document.getElementById("dlg"), max = reader.count(), now = reader.pageNow();
  if (d.open) return;
  if (!max) return say("There is no PDF to print yet", true);
  const which = el("select", {}, el("option", { value: "all" }, `All ${plural(max, "page")}`), el("option", { value: "now" }, `This page (${now})`), el("option", { value: "some" }, "Some pages…"));
  const some = el("input", { placeholder: "Such as 1-3, 7", autocomplete: "off" }), someRow = el("label", { class: "f" }, "Pages", some);
  const marks = el("input", { type: "checkbox", checked: true });
  const note = el("p", { class: "small soft", role: "status" }), err = el("p", { class: "nof", role: "alert" }), go = el("button", { class: "solid" }, "Print");
  which.onchange = () => { someRow.hidden = which.value !== "some"; if (!someRow.hidden) some.focus(); };
  someRow.hidden = true;
  let stop = false;
  d.addEventListener("close", () => { stop = true; }, { once: true });
  fill(d, el("h2", {}, "Print this paper"), el("form", { onsubmit: async (e) => {
    e.preventDefault();
    const pages = which.value === "some" ? pagesOf(some.value, max) : which.value === "now" ? [now] : Array.from({ length: max }, (_, i) => i + 1);
    err.textContent = pages ? "" : `Type page numbers from 1 to ${max}, such as 1-3, 7.`;
    if (!pages) return;
    go.disabled = true;
    clear();
    const sheets = [];
    try {
      for (const [i, n] of pages.entries()) {
        note.textContent = `Preparing page ${i + 1} of ${pages.length}…`;
        const s = await reader.sheet(n, marks.checked);
        const img = el("img", { src: URL.createObjectURL(s.blob), alt: "Page " + n });
        sheets.push({ ...s, img });
        await img.decode();
        if (stop) break;
      }
    } catch (x) { err.textContent = "The pages could not be prepared: " + x.message; note.textContent = ""; go.disabled = false; stop ||= !d.open; sheets.forEach(drop); return; }
    if (stop) return sheets.forEach(drop);
    d.close();
    lay(sheets);
    addEventListener("afterprint", clear, { once: true });
    print();
  } }, el("label", { class: "f" }, "What to print", which), someRow,
  (reader.marked() || drawn) && el("label", { class: "check" }, marks, drawn ? "With my highlights and drawings" : "With my highlights"), note, err,
  el("div", { class: "end" }, el("button", { type: "button", class: "btn", onclick: () => d.close() }, "Cancel"), go)));
  d.showModal();
}

const drop = (s) => URL.revokeObjectURL(s.img.src);

/** Put the pages where only the printer sees them, each on paper of its own size. */
function lay(sheets) {
  const sizes = [...new Set(sheets.map((s) => `${s.width.toFixed(1)}pt ${s.height.toFixed(1)}pt`))];
  const css = sizes.map((z, i) => { const [w, h] = z.split(" "); return `@page s${i}{size:${z};margin:0}#printed .s${i}{page:s${i};width:${w};height:calc(${h} - 1px)}`; }).join("");
  document.body.append(el("div", { id: "printed" }, el("style", {}, css), sheets.map((s) => el("div", { class: "s" + sizes.indexOf(`${s.width.toFixed(1)}pt ${s.height.toFixed(1)}pt`) }, s.img))));
  document.body.classList.add("printing");
}
function clear() {
  const p = document.getElementById("printed");
  p?.querySelectorAll("img").forEach((i) => URL.revokeObjectURL(i.src));
  p?.remove();
  document.body.classList.remove("printing");
}
