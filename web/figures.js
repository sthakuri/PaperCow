// The Figures panel: every figure and table with its caption, and tables as CSV.
import { ic } from "./icons.js";
import { S, say, flash, load, itemsOf } from "./app.js";
import { el, fill, pageChip, plural } from "./ui.js";
import { readTable, csv } from "./tables.js";
import { noText } from "./ocr.js";

const GROUPS = { figure: "Figures", table: "Tables", other: "Algorithms, listings and schemes" };

export function figuresView(box) {
  box.append(el("h2", {}, "Figures and tables"));
  if (S.paper.text_chars < 500) return box.append(noText("Add the PDF to list its figures and tables."));
  load(box, "figures", "figures", ({ items }) => {
    if (!items.length) return box.append(el("p", { class: "soft" }, "No captions were found. PaperCow looks for lines that start like “Figure 1:” or “Table 2.”"));
    for (const [k, t] of Object.entries(GROUPS)) {
      const mine = items.filter((i) => i.kind === k);
      if (mine.length) box.append(el("section", { class: "sec" }, el("h3", {}, `${t} (${mine.length})`), el("ul", { class: "points" }, mine.map((i) => el("li", {},
        el("div", {}, el("strong", {}, i.label), " ", pageChip(i.page, i.quote)), i.caption && el("div", { class: "small" }, i.caption),
        k === "table" && el("div", {}, el("button", { class: "text small", onclick: () => tableDialog(i) }, ic("table", "Get as CSV"))))))));
    }
  });
}

async function tableDialog(t) {
  const d = document.getElementById("dlg"), id = S.id;
  let items;
  try { items = await itemsOf(t.page); } catch { return say("The PDF is still opening. Try again in a moment.", true); }
  if (S.id !== id) return;
  let wide = false;
  const draw = () => {
    const got = readTable(items, t.label, t.quote, wide), rows = got?.rows;
    const both = (got?.split || wide) && el("label", { class: "check small" }, el("input", { type: "checkbox", checked: wide, onchange: (e) => { wide = e.target.checked; draw(); } }), "The table goes across both columns of the page");
    const close = el("button", { type: "button", class: "btn", onclick: () => d.close() }, "Close");
    fill(d, el("h2", {}, t.label), t.caption && el("p", { class: "small soft" }, t.caption),
      rows ? [el("p", { class: "small" }, `${plural(rows.length, "row")}, ${plural(rows[0].length, "column")}. Compare it with page ${t.page} before you use it: merged cells and cells with several lines can end up in the wrong place.`),
        both, el("div", { class: "tbl grab" }, el("table", {}, rows.map((r) => el("tr", {}, r.map((c) => el("td", {}, c))))))]
        : [el("p", { class: "warn" }, "The rows and columns of this table could not be made out. It may be a picture, or laid out in an unusual way."), both],
      el("div", { class: "end" }, close, rows && el("button", { class: "btn", onclick: () => save(csv(rows), t.label) }, "Save as CSV"),
        rows && el("button", { class: "solid", onclick: async () => { try { await navigator.clipboard.writeText(csv(rows)); d.close(); flash("Copied as CSV"); } catch { say("Copying was blocked", true); d.close(); } } }, "Copy as CSV")));
  };
  draw();
  d.showModal();
}

function save(text, name) {
  // The mark at the start tells Excel that the file is UTF-8.
  const url = URL.createObjectURL(new Blob(["\ufeff" + text], { type: "text/csv" }));
  el("a", { href: url, download: name.replace(/[^\w.-]+/g, "-").toLowerCase().replace(/^-+|[-.]+$/g, "") + ".csv" }).click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
